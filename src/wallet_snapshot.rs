use aes_gcm::{
    Aes256Gcm, Nonce, Tag,
    aead::{AeadInOut, KeyInit},
};
use serde_json::{Value, json};
use std::{io::Read, path::Path};
use zeroize::Zeroizing;

use crate::{RunResult, now, store, wallet};

const FORMAT: &[u8] = b"CAIRN-WALLET-VIEW-1";
const BOUND: u64 = 256 * 1024;

pub(crate) fn load(path: &Path, key: &[u8; 32]) -> RunResult<Value> {
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err("wallet-cache-format".into());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    std::fs::File::open(path)?
        .take(BOUND + 1)
        .read_to_end(&mut bytes)?;
    let overhead = FORMAT.len() + 12 + 16;
    if bytes.len() <= overhead || bytes.len() as u64 > BOUND || !bytes.starts_with(FORMAT) {
        return Err("wallet-cache-format".into());
    }
    let (prefix, encrypted) = bytes.split_at_mut(overhead);
    let nonce = Nonce::try_from(&prefix[FORMAT.len()..FORMAT.len() + 12])?;
    let tag = Tag::try_from(&prefix[FORMAT.len() + 12..])?;
    Aes256Gcm::new(key.into())
        .decrypt_inout_detached(&nonce, FORMAT, encrypted.into(), &tag)
        .map_err(|_| "wallet-cache-authentication")?;
    Ok(serde_json::from_slice(encrypted)?)
}

pub(crate) fn save(path: &Path, key: &[u8; 32], view: &Value) -> RunResult<()> {
    let nonce = wallet::random::<12>()?;
    let mut bytes = Zeroizing::new(serde_json::to_vec(&json!({
        "balance": view["balance"],
        "history": view["history"],
        "cachedAt": now(),
    }))?);
    if bytes.len() as u64 + FORMAT.len() as u64 + 28 > BOUND {
        return Err("wallet-cache-size".into());
    }
    let tag = Aes256Gcm::new(key.into())
        .encrypt_inout_detached(&nonce.into(), FORMAT, bytes.as_mut_slice().into())
        .map_err(|_| "wallet-cache-encryption")?;
    let mut sealed = Vec::with_capacity(FORMAT.len() + 28 + bytes.len());
    sealed.extend_from_slice(FORMAT);
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&tag);
    sealed.extend_from_slice(&bytes);
    store::replace_private(path, &sealed)
}
