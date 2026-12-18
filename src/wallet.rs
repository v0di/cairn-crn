use std::sync::Mutex;

use aes_gcm_siv::{Aes256GcmSiv, KeyInit, Tag, aead::AeadInOut};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use hkdf::Hkdf;
use ml_dsa::Seed;
use sha2::Sha512;
use zeroize::Zeroizing;

use crate::{Network, Reader, Result, crypto::SpendingKey, require, transport::Identity};

const MAGIC: &[u8; 8] = b"CPQWLT01";
const IDENTITY_MAGIC: &[u8; 8] = b"CPQIDN01";
const PROFILE: [u32; 3] = [65_536, 3, 4];
const HEADER_BYTES: usize = 57;
pub const ENVELOPE_BYTES: usize = HEADER_BYTES + 32 + 16;

pub(crate) fn wallet_network(bytes: &[u8]) -> Result<Network> {
    require(
        bytes.len() == ENVELOPE_BYTES && bytes.starts_with(MAGIC),
        "wallet-format",
    )?;
    require(
        bytes[8..10] == 1u16.to_be_bytes() && bytes[14..17] == [1, 1, 1],
        "wallet-version",
    )?;
    Network::from_id(u32::from_be_bytes(
        bytes[10..14].try_into().map_err(|_| "wallet-format")?,
    ))
}
static KDF_SLOT: Mutex<()> = Mutex::new(());

pub struct Recovery {
    network: Network,
    entropy: Zeroizing<[u8; 32]>,
}

impl Recovery {
    pub fn generate(network: Network) -> Result<Self> {
        let mut entropy = Zeroizing::new([0; 32]);
        getrandom::getrandom(entropy.as_mut()).map_err(|_| "os-entropy")?;
        Ok(Self { network, entropy })
    }

    pub fn restore(network: Network, entropy: Zeroizing<[u8; 32]>) -> Self {
        Self { network, entropy }
    }

    pub fn backup_entropy(&self) -> Zeroizing<[u8; 32]> {
        self.entropy.clone()
    }

    pub fn spending_key(&self, index: u32) -> Result<SpendingKey> {
        Ok(SpendingKey::from_seed(&self.derive_seed(b"spend", index)?))
    }

    pub(crate) fn cache_key(&self) -> Result<Zeroizing<Seed>> {
        self.derive_seed(b"cache", 0)
    }

    pub(crate) fn identity_key(&self) -> Result<Identity> {
        Ok(Identity::from_seed(
            self.network,
            &self.derive_seed(b"ident", 0)?,
        ))
    }

    fn derive_seed(&self, domain: &[u8; 5], index: u32) -> Result<Zeroizing<Seed>> {
        let hkdf = Hkdf::<Sha512>::new(Some(b"CAIRN/PQ/1/recovery"), self.entropy.as_ref());
        let mut info = [0; 13];
        info[..5].copy_from_slice(domain);
        info[5..9].copy_from_slice(&self.network.id().to_be_bytes());
        info[9..].copy_from_slice(&index.to_be_bytes());
        let mut seed = Zeroizing::new(Seed::default());
        hkdf.expand(&info, seed.as_mut_slice())
            .map_err(|_| "recovery-derivation")?;
        Ok(seed)
    }

    pub fn seal(&self, password: &[u8]) -> Result<[u8; ENVELOPE_BYTES]> {
        self.seal_kind(password, MAGIC)
    }

    pub(crate) fn seal_identity(&self, password: &[u8]) -> Result<[u8; ENVELOPE_BYTES]> {
        self.seal_kind(password, IDENTITY_MAGIC)
    }

    fn seal_kind(&self, password: &[u8], magic: &[u8; 8]) -> Result<[u8; ENVELOPE_BYTES]> {
        check_password(password)?;
        let mut salt = [0; 16];
        let mut nonce = [0; 12];
        getrandom::getrandom(&mut salt).map_err(|_| "os-entropy")?;
        getrandom::getrandom(&mut nonce).map_err(|_| "os-entropy")?;
        let header = header(self.network, magic, salt, nonce);
        let cipher = cipher(password, &salt)?;
        let mut ciphertext = self.entropy.clone();
        let tag = cipher
            .encrypt_inout_detached((&nonce).into(), &header, ciphertext.as_mut_slice().into())
            .map_err(|_| "wallet-encryption")?;
        let mut envelope = [0; ENVELOPE_BYTES];
        envelope[..HEADER_BYTES].copy_from_slice(&header);
        envelope[HEADER_BYTES..HEADER_BYTES + 32].copy_from_slice(ciphertext.as_ref());
        envelope[HEADER_BYTES + 32..].copy_from_slice(&tag);
        Ok(envelope)
    }

    pub fn open(network: Network, envelope: &[u8], password: &[u8]) -> Result<Self> {
        Self::open_kind(network, envelope, password, MAGIC)
    }

    pub(crate) fn open_identity(
        network: Network,
        envelope: &[u8],
        password: &[u8],
    ) -> Result<Self> {
        Self::open_kind(network, envelope, password, IDENTITY_MAGIC)
    }

    fn open_kind(
        network: Network,
        envelope: &[u8],
        password: &[u8],
        magic: &[u8; 8],
    ) -> Result<Self> {
        check_password(password)?;
        require(envelope.len() == ENVELOPE_BYTES, "wallet-length")?;
        let (header, body) = envelope.split_at(HEADER_BYTES);
        let mut fields = Reader(header);
        require(&fields.fixed()? == magic, "wallet-format")?;
        require(u16::from_be_bytes(fields.fixed()?) == 1, "wallet-version")?;
        require(
            u32::from_be_bytes(fields.fixed()?) == network.id(),
            "wallet-network",
        )?;
        require(fields.fixed::<3>()? == [1, 1, 1], "wallet-algorithms")?;
        for value in PROFILE {
            require(
                u32::from_be_bytes(fields.fixed()?) == value,
                "wallet-kdf-profile",
            )?;
        }
        let salt = fields.fixed::<16>()?;
        let nonce = fields.fixed::<12>()?;
        fields.end()?;
        let mut body = Reader(body);
        let mut plaintext = Zeroizing::new(body.fixed::<32>()?);
        let tag = Tag::from(body.fixed::<16>()?);
        body.end()?;
        cipher(password, &salt)?
            .decrypt_inout_detached(
                (&nonce).into(),
                header,
                plaintext.as_mut_slice().into(),
                &tag,
            )
            .map_err(|_| "wallet-authentication")?;
        Ok(Self {
            network,
            entropy: plaintext,
        })
    }
}

fn check_password(password: &[u8]) -> Result<()> {
    require(
        (1..=1024).contains(&password.len()),
        "wallet-password-length",
    )
}

fn header(
    network: Network,
    magic: &[u8; 8],
    salt: [u8; 16],
    nonce: [u8; 12],
) -> [u8; HEADER_BYTES] {
    let mut header = [0; HEADER_BYTES];
    header[..8].copy_from_slice(magic);
    header[8..10].copy_from_slice(&1u16.to_be_bytes());
    header[10..14].copy_from_slice(&network.id().to_be_bytes());
    header[14..17].copy_from_slice(&[1, 1, 1]);
    for (slot, value) in header[17..29]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(PROFILE)
    {
        *slot = value.to_be_bytes();
    }
    header[29..45].copy_from_slice(&salt);
    header[45..].copy_from_slice(&nonce);
    header
}

fn cipher(password: &[u8], salt: &[u8; 16]) -> Result<Aes256GcmSiv> {
    let _slot = KDF_SLOT.try_lock().map_err(|_| "wallet-kdf-busy")?;
    let [memory, passes, lanes] = PROFILE;
    let params = Params::new(memory, passes, lanes, Some(32)).map_err(|_| "wallet-kdf-profile")?;
    let count = params.block_count();
    let mut blocks = Zeroizing::new(Vec::new());
    blocks
        .try_reserve_exact(count)
        .map_err(|_| "wallet-kdf-memory")?;
    blocks.resize(count, Block::default());
    let mut key = Zeroizing::new([0; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(password, salt, key.as_mut(), blocks.as_mut_slice())
        .map_err(|_| "wallet-kdf")?;
    Ok(Aes256GcmSiv::new((&*key).into()))
}
