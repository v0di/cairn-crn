use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use aes_gcm::{
    Aes256Gcm, Nonce, Tag,
    aead::{AeadInOut, KeyInit},
};
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    RunResult,
    codec::{Id, Input, Outpoint, Output, Tx, encode_tx},
    consensus::{MAX_MONEY, Network, canonical_point, hash},
    hex_array,
    store::write_new,
};

pub const MIN_FEE: u64 = 1_000;
pub const DUST: u64 = 1_000;
const WALLET_MAX: u64 = 4096;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Kdf {
    #[serde(rename = "N")]
    n: u32,
    name: String,
    p: u32,
    r: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    ciphertext: String,
    format: u8,
    kdf: Kdf,
    network: u32,
    nonce: String,
    #[serde(rename = "pub")]
    public: String,
    salt: String,
    tag: String,
}

#[derive(Serialize)]
struct Associated<'a> {
    format: u8,
    kdf: &'a Kdf,
    network: u32,
    nonce: &'a str,
    #[serde(rename = "pub")]
    public: &'a str,
    salt: &'a str,
}

impl Envelope {
    fn aad(&self) -> RunResult<Vec<u8>> {
        Ok(serde_json::to_vec(&Associated {
            format: self.format,
            kdf: &self.kdf,
            network: self.network,
            nonce: &self.nonce,
            public: &self.public,
            salt: &self.salt,
        })?)
    }

    fn read(path: &Path, net: Network) -> RunResult<Self> {
        if !path.symlink_metadata()?.file_type().is_file() {
            return Err("wallet-file".into());
        }
        let file = fs::File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err("wallet-file".into());
        }
        let mut raw = Vec::new();
        file.take(WALLET_MAX + 1).read_to_end(&mut raw)?;
        Self::from_bytes(&raw, net)
    }

    fn from_bytes(raw: &[u8], net: Network) -> RunResult<Self> {
        if raw.len() as u64 > WALLET_MAX {
            return Err("wallet-size".into());
        }
        let envelope: Self = serde_json::from_slice(raw)?;
        if envelope.format != 1
            || envelope.network != net.id
            || envelope.kdf.name != "scrypt"
            || envelope.kdf.n != 32768
            || envelope.kdf.r != 8
            || envelope.kdf.p != 1
            || !canonical_point(&hex_array(&envelope.public)?)
        {
            return Err("wallet-format-network-kdf".into());
        }
        hex_array::<32>(&envelope.ciphertext)?;
        hex_array::<12>(&envelope.nonce)?;
        hex_array::<16>(&envelope.salt)?;
        hex_array::<16>(&envelope.tag)?;
        Ok(envelope)
    }

    fn write(&self, path: &Path) -> RunResult<()> {
        write_new(path, &serde_json::to_vec(self)?)
    }

    fn unlock(&self, password: &[u8]) -> RunResult<SigningKey> {
        let key = derive(password, &hex_array(&self.salt)?)?;
        let mut seed = Zeroizing::new(hex_array::<32>(&self.ciphertext)?);
        let nonce = Nonce::from(hex_array::<12>(&self.nonce)?);
        let tag = Tag::from(hex_array::<16>(&self.tag)?);
        Aes256Gcm::new((&*key).into())
            .decrypt_inout_detached(&nonce, &self.aad()?, seed.as_mut_slice().into(), &tag)
            .map_err(|_| "wallet-authentication-failed")?;
        let signing = SigningKey::from_bytes(&seed);
        if signing.verifying_key().to_bytes() != hex_array::<32>(&self.public)? {
            return Err("wallet-authentication-failed".into());
        }
        Ok(signing)
    }
}

fn derive(password: &[u8], salt: &[u8; 16]) -> RunResult<Zeroizing<[u8; 32]>> {
    if !(12..=1024).contains(&password.len()) {
        return Err("password-length-12-to-1024".into());
    }
    let mut key = Zeroizing::new([0; 32]);
    let params = scrypt::Params::new(15, 8, 1).map_err(|_| "wallet-kdf")?;
    scrypt::scrypt(password, salt, &params, &mut *key).map_err(|_| "wallet-kdf")?;
    Ok(key)
}

pub fn random<const N: usize>() -> RunResult<[u8; N]> {
    let mut result = [0; N];
    getrandom::getrandom(&mut result).map_err(|_| "os-randomness")?;
    Ok(result)
}

pub fn address(net: Network, public: Id) -> crate::Result<String> {
    if !canonical_point(&public) {
        return Err("address-public-key");
    }
    let body = format!("{}1{}", net.address_prefix(), hex::encode(public));
    Ok(format!(
        "{body}{}",
        hex::encode(&hash(b"address", &[body.as_bytes()])[..4])
    ))
}

pub fn decode_address(net: Network, encoded: &str) -> crate::Result<Id> {
    let prefix = net.address_prefix();
    let body = encoded
        .strip_prefix(prefix)
        .and_then(|text| text.strip_prefix('1'))
        .ok_or("address-network")?;
    if body.len() != 72 || !body.is_ascii() {
        return Err("address-size");
    }
    let public = hex_array(&body[..64])?;
    if address(net, public)? != encoded {
        return Err("address-checksum");
    }
    Ok(public)
}

pub fn create(path: &Path, net: Network, password: &[u8]) -> RunResult<String> {
    let seed = Zeroizing::new(random::<32>()?);
    let salt = random::<16>()?;
    let nonce = random::<12>()?;
    let signing = SigningKey::from_bytes(&seed);
    let public = signing.verifying_key().to_bytes();
    let mut envelope = Envelope {
        format: 1,
        network: net.id,
        kdf: Kdf {
            n: 32768,
            name: "scrypt".into(),
            p: 1,
            r: 8,
        },
        salt: hex::encode(salt),
        nonce: hex::encode(nonce),
        public: hex::encode(public),
        ciphertext: String::new(),
        tag: String::new(),
    };
    let key = derive(password, &salt)?;
    let mut ciphertext = Zeroizing::new(*seed);
    let tag = Aes256Gcm::new((&*key).into())
        .encrypt_inout_detached(
            &Nonce::from(nonce),
            &envelope.aad()?,
            ciphertext.as_mut_slice().into(),
        )
        .map_err(|_| "wallet-encryption")?;
    envelope.ciphertext = hex::encode(*ciphertext);
    envelope.tag = hex::encode(tag);
    envelope.write(path)?;
    Ok(address(net, public)?)
}

pub fn public(path: &Path, net: Network) -> RunResult<Id> {
    Ok(hex_array(&Envelope::read(path, net)?.public)?)
}

pub fn unlock(path: &Path, net: Network, password: &[u8]) -> RunResult<SigningKey> {
    Envelope::read(path, net)?.unlock(password)
}

pub fn backup(source: &Path, destination: &Path, net: Network) -> RunResult<()> {
    Envelope::read(source, net)?.write(destination)
}

pub fn encrypted_backup(source: &Path, net: Network) -> RunResult<Vec<u8>> {
    Ok(serde_json::to_vec(&Envelope::read(source, net)?)?)
}

pub(crate) fn authenticated_envelope(
    source: &Path,
    net: Network,
    password: &[u8],
) -> RunResult<Vec<u8>> {
    let envelope = Envelope::read(source, net)?;
    drop(envelope.unlock(password)?);
    Ok(serde_json::to_vec(&envelope)?)
}

pub(crate) fn envelope_public(encoded: &[u8], net: Network) -> RunResult<Id> {
    Ok(hex_array(&Envelope::from_bytes(encoded, net)?.public)?)
}

pub fn restore_bytes(
    encoded: &[u8],
    destination: &Path,
    net: Network,
    password: &[u8],
) -> RunResult<String> {
    let envelope = Envelope::from_bytes(encoded, net)?;
    let key = envelope.unlock(password)?;
    envelope.write(destination)?;
    Ok(address(net, key.verifying_key().to_bytes())?)
}

pub fn restore(
    source: &Path,
    destination: &Path,
    net: Network,
    password: &[u8],
) -> RunResult<String> {
    let envelope = Envelope::read(source, net)?;
    let signing = envelope.unlock(password)?;
    envelope.write(destination)?;
    Ok(address(net, signing.verifying_key().to_bytes())?)
}

pub fn sign(unsigned: &[u8], net: Network, signing: &SigningKey) -> RunResult<Vec<u8>> {
    let tx = Tx::decode(unsigned)?;
    let owner = signing.verifying_key().to_bytes();
    if tx.network != net.id
        || tx.kind != 0
        || tx.inputs.is_empty()
        || tx.inputs.iter().any(|input| input.owner != owner)
    {
        return Err("wallet-input-owner".into());
    }
    let mut inputs = tx.inputs;
    let mut result = unsigned.to_vec();
    for (index, input) in inputs.iter_mut().enumerate() {
        let message = hash(b"signature", &[unsigned, &(index as u32).to_be_bytes()]);
        if input.signature != [0; 64] {
            return Err("wallet-not-unsigned".into());
        }
        let start = 21 + index * 132 + 68;
        result[start..start + 64].copy_from_slice(&signing.sign(&message).to_bytes());
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug)]
pub struct FundingError {
    pub required: u64,
    pub available: u64,
    pub input_limit: Option<u64>,
}

impl std::fmt::Display for FundingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.input_limit.is_some() {
            "transaction-input-limit"
        } else {
            "insufficient-funds"
        })
    }
}

impl std::error::Error for FundingError {}

pub(crate) fn payment_total(amount: u64, fee: u64) -> crate::Result<u64> {
    let required = amount
        .checked_add(fee)
        .filter(|total| *total <= MAX_MONEY)
        .ok_or("amount-range")?;
    if amount < DUST || fee < MIN_FEE {
        return Err("dust-or-fee");
    }
    Ok(required)
}

pub fn construct(
    net: Network,
    public: Id,
    recipient: Id,
    amount: u64,
    fee: u64,
    available: impl IntoIterator<Item = (Outpoint, u64)>,
) -> RunResult<(Vec<u8>, u64)> {
    construct_with_fee(
        net,
        public,
        recipient,
        amount,
        PaymentFee::Fixed(fee),
        available,
    )
}

#[derive(Clone, Copy)]
pub(crate) enum PaymentFee {
    Fixed(u64),
    Rate(crate::fees::FeeRate),
}

impl PaymentFee {
    fn for_shape(self, inputs: usize, outputs: usize) -> crate::Result<u64> {
        match self {
            Self::Fixed(fee) => Ok(fee),
            Self::Rate(rate) => rate.payment_fee(crate::codec::transaction_size(inputs, outputs)),
        }
    }

    pub(crate) fn required(self, amount: u64, inputs: usize) -> crate::Result<u64> {
        payment_total(amount, self.for_shape(inputs, 1)?)
    }

    pub(crate) fn maximum(self, largest_first: impl IntoIterator<Item = u64>) -> RunResult<u64> {
        let mut total = 0u64;
        let mut best = 0u64;
        for (index, value) in largest_first
            .into_iter()
            .take(usize::from(crate::codec::MAX_TX_INPUTS))
            .enumerate()
        {
            total = total
                .checked_add(value)
                .filter(|sum| *sum <= MAX_MONEY)
                .ok_or("input-overflow")?;
            best = best.max(total.saturating_sub(self.for_shape(index + 1, 1)?));
        }
        if best < DUST {
            return Err(FundingError {
                required: self.required(DUST, 1)?,
                available: total,
                input_limit: None,
            }
            .into());
        }
        Ok(best)
    }
}

pub(crate) fn construct_with_fee(
    net: Network,
    public: Id,
    recipient: Id,
    amount: u64,
    fee: PaymentFee,
    available: impl IntoIterator<Item = (Outpoint, u64)>,
) -> RunResult<(Vec<u8>, u64)> {
    fee.required(amount, 1)?;
    let mut inputs = Vec::with_capacity(8);
    let mut total = 0u64;
    for (point, value) in available
        .into_iter()
        .take(usize::from(crate::codec::MAX_TX_INPUTS))
    {
        inputs.push(Input {
            point,
            owner: public,
            signature: [0; 64],
        });
        total = total
            .checked_add(value)
            .filter(|sum| *sum <= MAX_MONEY)
            .ok_or("input-overflow")?;
        if total >= fee.required(amount, inputs.len())? {
            break;
        }
    }
    let residual = total.checked_sub(amount).ok_or("insufficient-funds")?;
    let without_change = fee.for_shape(inputs.len(), 1)?;
    if residual < without_change {
        return Err("insufficient-funds".into());
    }
    let with_change = fee.for_shape(inputs.len(), 2)?;
    let mut outputs = vec![Output {
        owner: recipient,
        amount,
    }];
    let actual = if let Some(change) = residual
        .checked_sub(with_change)
        .filter(|&change| change >= DUST)
    {
        outputs.push(Output {
            owner: public,
            amount: change,
        });
        with_change
    } else {
        residual
    };
    Ok((encode_tx(net.id, 0, 0, 0, &inputs, &outputs)?, actual))
}

pub struct Intents {
    directory: PathBuf,
    _lease: fs::File,
}

impl Intents {
    pub fn open(wallet: &Path) -> RunResult<Self> {
        let mut state = OsString::from(wallet.as_os_str());
        state.push(".rust-intents");
        let directory = PathBuf::from(state);
        crate::store::private_directory(&directory)?;
        let lock = crate::store::private_options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join("lock"))?;
        lock.try_lock().map_err(|_| "wallet-in-use")?;
        Ok(Self {
            directory,
            _lease: lock,
        })
    }

    fn path(&self, id: Id) -> PathBuf {
        self.directory.join(format!("{}.tx", hex::encode(id)))
    }

    pub fn get(&self, id: Id) -> RunResult<Vec<u8>> {
        let raw = crate::rpc::bounded(&self.path(id), crate::codec::MAX_TX)?;
        if crate::consensus::tx_id(&raw) != id {
            return Err("corrupt-wallet-intent".into());
        }
        Ok(raw)
    }

    pub fn ids(&self) -> RunResult<Vec<Id>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "tx") {
                if ids.len() >= 2048 {
                    return Err("wallet-intent-capacity".into());
                }
                let id = hex_array(
                    path.file_stem()
                        .and_then(|name| name.to_str())
                        .ok_or("wallet-intent-name")?,
                )?;
                ids.push(id);
            }
        }
        ids.sort_unstable();
        Ok(ids)
    }

    pub(crate) fn recent(&self, limit: usize) -> RunResult<Vec<(Id, u64)>> {
        let mut intents = Vec::new();
        for id in self.ids()? {
            let time = fs::metadata(self.path(id))?
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            intents.push((time, id));
        }
        intents.sort_unstable_by(|a, b| b.cmp(a));
        Ok(intents
            .into_iter()
            .take(limit)
            .map(|(time, id)| (id, time.as_secs()))
            .collect())
    }

    pub fn reserved(&self, ids: &[Id]) -> RunResult<BTreeSet<Outpoint>> {
        let mut reserved = BTreeSet::new();
        for id in ids {
            let raw = self.get(*id)?;
            reserved.extend(
                Tx::decode(&raw)?
                    .inputs
                    .into_iter()
                    .map(|input| input.point),
            );
        }
        Ok(reserved)
    }

    pub fn record(&self, raw: &[u8]) -> RunResult<Id> {
        if self.ids()?.len() >= 2048 {
            return Err("wallet-intent-capacity".into());
        }
        let id = crate::consensus::tx_id(raw);
        crate::store::write_new(&self.path(id), raw)?;
        Ok(id)
    }

    pub(crate) fn pending_broadcast(&self) -> RunResult<Option<Id>> {
        let marker = self.directory.join("broadcast-v1");
        if !marker.try_exists()? {
            return Ok(None);
        }
        let id = crate::rpc::bounded(&marker, 32)?
            .try_into()
            .map_err(|_| "corrupt-wallet-broadcast")?;
        self.get(id)?;
        Ok(Some(id))
    }

    pub(crate) fn mark_broadcast(&self, id: Id) -> RunResult<()> {
        crate::store::write_new(&self.directory.join("broadcast-v1"), &id)
    }

    pub(crate) fn acknowledge_broadcast(&self, id: Id) -> RunResult<()> {
        if self.pending_broadcast()? == Some(id) {
            fs::remove_file(self.directory.join("broadcast-v1"))?;
        }
        Ok(())
    }
}
