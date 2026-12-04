use ml_dsa::{
    EncodedSignature, EncodedVerifyingKey, Keypair, MlDsa87, Seed, Signature, SigningKey,
    VerifyingKey,
};
use sha3::{Digest as _, Sha3_512};
use zeroize::Zeroizing;

use crate::{Digest, Network, Result, require};

pub type PublicKey = [u8; 2592];
pub type SignatureBytes = [u8; 4627];
const SPEND_CONTEXT: &[u8] = b"CAIRN/PQ/1/spend";

pub(crate) fn hash(domain: u8, fields: &[&[u8]]) -> Digest {
    let mut hash = Sha3_512::new();
    hash.update(b"CAIRN/PQ/1");
    hash.update([domain]);
    for field in fields {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field);
    }
    hash.finalize().into()
}

pub struct SpendingKey(SigningKey<MlDsa87>);

impl SpendingKey {
    pub(crate) fn from_seed(seed: &Zeroizing<Seed>) -> Self {
        Self(SigningKey::from_seed(seed))
    }

    pub fn public_key(&self) -> PublicKey {
        self.0.verifying_key().encode().into()
    }

    pub(crate) fn sign(&self, message: &[u8]) -> Result<SignatureBytes> {
        sign(&self.0, SPEND_CONTEXT, message)
    }
}

pub(crate) fn verify(key: &PublicKey, message: &[u8], signature: &SignatureBytes) -> bool {
    verify_in_context(SPEND_CONTEXT, key, message, signature)
}

pub(crate) fn sign(
    key: &SigningKey<MlDsa87>,
    context: &[u8],
    message: &[u8],
) -> Result<SignatureBytes> {
    key.expanded_key()
        .sign_deterministic(message, context)
        .map(|signature| signature.encode().into())
        .map_err(|_| "signing-failed")
}

pub(crate) fn verify_in_context(
    context: &[u8],
    key: &PublicKey,
    message: &[u8],
    signature: &SignatureBytes,
) -> bool {
    let key = EncodedVerifyingKey::<MlDsa87>::from(*key);
    let signature = EncodedSignature::<MlDsa87>::from(*signature);
    let Some(signature) = Signature::<MlDsa87>::decode(&signature) else {
        return false;
    };
    VerifyingKey::decode(&key).verify_with_context(message, context, &signature)
}

pub fn owner(network: Network, key: &PublicKey) -> Digest {
    hash(1, &[&network.id().to_be_bytes(), key])
}

pub fn address(network: Network, owner: &Digest) -> String {
    let checksum = hash(11, &[&network.id().to_be_bytes(), owner]);
    format!(
        "{}{}{}",
        network.address_prefix(),
        hex::encode(owner),
        hex::encode(&checksum[..4])
    )
}

pub fn decode_address(network: Network, value: &str) -> Result<Digest> {
    let data = value
        .strip_prefix(network.address_prefix())
        .ok_or("address-network-or-version")?;
    require(
        data.len() == 136
            && data
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "address-format",
    )?;
    let mut owner = [0; 64];
    hex::decode_to_slice(&data[..128], &mut owner).map_err(|_| "address-format")?;
    require(address(network, &owner) == value, "address-checksum")?;
    Ok(owner)
}
