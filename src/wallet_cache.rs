use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use aes_gcm_siv::{Aes256GcmSiv, KeyInit, Tag, aead::AeadInOut};
use ml_dsa::Seed;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{Network, RunResult, ledger::Block, now, wallet::Recovery, wallet_file};

pub(crate) const HEADER_CACHE_LIMIT: usize = 64 * 1024 * 1024;
pub(crate) const SCAN_CACHE_LIMIT: usize = 64 * 1024 * 1024;
const BALANCE_CACHE_LIMIT: usize = 2048;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;

pub(crate) struct WalletCache {
    root: PathBuf,
    wallet_id: String,
    key: Zeroizing<Seed>,
    context: Vec<u8>,
    balance: Option<Value>,
}

impl WalletCache {
    pub(crate) fn new(
        root: &Path,
        wallet_id: &str,
        network: Network,
        recovery: &Recovery,
    ) -> RunResult<Self> {
        let mut context = b"CAIRN/1/local-wallet-cache/".to_vec();
        context.extend_from_slice(&Block::genesis(network).header.id());
        context.extend_from_slice(wallet_id.as_bytes());
        let mut cache = Self {
            root: root.to_owned(),
            wallet_id: wallet_id.to_owned(),
            key: recovery.cache_key()?,
            context,
            balance: None,
        };
        cache.balance = cache
            .read("balance", BALANCE_CACHE_LIMIT)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Ok(cache)
    }

    pub(crate) fn balance(&self) -> Option<&Value> {
        self.balance.as_ref()
    }

    pub(crate) fn remember_balance(&mut self, view: &Value) {
        let balance = &view["balance"];
        let summary = json!({"spendable":balance["spendable"],"confirmed":balance["confirmed"],
            "immature":balance["immature"],"reserved":balance["reserved"],"unconfirmed":null});
        if self.balance.as_ref().is_some_and(|last| {
            last["height"] == view["height"]
                && last["tip"] == view["tip"]
                && last["balance"] == summary
        }) {
            return;
        }
        let snapshot =
            json!({"cachedAt":now(),"height":view["height"],"tip":view["tip"],"balance":summary});
        if let Ok(bytes) = serde_json::to_vec(&snapshot)
            && self
                .write("balance", Zeroizing::new(bytes), BALANCE_CACHE_LIMIT)
                .is_ok()
        {
            self.balance = Some(snapshot);
        }
    }

    pub(crate) fn headers(&self) -> RunResult<Zeroizing<Vec<u8>>> {
        self.read("headers", HEADER_CACHE_LIMIT)
    }

    pub(crate) fn save_headers(&self, bytes: Vec<u8>) -> RunResult<()> {
        self.write("headers", Zeroizing::new(bytes), HEADER_CACHE_LIMIT)
    }

    pub(crate) fn scan(&self) -> RunResult<Zeroizing<Vec<u8>>> {
        self.read("scan", SCAN_CACHE_LIMIT)
    }

    pub(crate) fn save_scan(&self, bytes: Vec<u8>) -> RunResult<()> {
        self.write("scan", Zeroizing::new(bytes), SCAN_CACHE_LIMIT)
    }

    pub(crate) fn remove(root: &Path, wallet_id: &str) {
        for kind in ["balance", "headers", "scan"] {
            let _ = fs::remove_file(root.join(format!("{wallet_id}.{kind}.cache")));
        }
    }

    fn destination(&self, kind: &str) -> PathBuf {
        self.root.join(format!("{}.{kind}.cache", self.wallet_id))
    }

    fn aad(&self, kind: &str) -> Vec<u8> {
        let mut aad = self.context.clone();
        aad.push(0);
        aad.extend_from_slice(kind.as_bytes());
        aad
    }

    fn read(&self, kind: &str, limit: usize) -> RunResult<Zeroizing<Vec<u8>>> {
        read_sealed(
            &self.destination(kind),
            &self.key[..],
            &self.aad(kind),
            limit,
        )
    }

    fn write(&self, kind: &str, body: Zeroizing<Vec<u8>>, limit: usize) -> RunResult<()> {
        write_sealed(
            &self.destination(kind),
            &self.key[..],
            &self.aad(kind),
            body,
            limit,
        )
    }
}

pub(crate) fn read_sealed(
    path: &Path,
    key: &[u8],
    aad: &[u8],
    limit: usize,
) -> RunResult<Zeroizing<Vec<u8>>> {
    let metadata = fs::symlink_metadata(path)?;
    let maximum = limit + NONCE_BYTES + TAG_BYTES;
    if !metadata.is_file() || metadata.len() > maximum as u64 {
        return Err("wallet-cache-size".into());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    File::open(path)?
        .take(maximum as u64 + 1)
        .read_to_end(&mut bytes)?;
    if !(NONCE_BYTES + TAG_BYTES..=maximum).contains(&bytes.len()) {
        return Err("wallet-cache-size".into());
    }
    let (nonce, body) = bytes.split_at_mut(NONCE_BYTES);
    let (tag, payload) = body.split_at_mut(TAG_BYTES);
    let nonce: &[u8; NONCE_BYTES] = (&*nonce).try_into()?;
    let tag: [u8; TAG_BYTES] = (&*tag).try_into()?;
    let cipher = Aes256GcmSiv::new_from_slice(key).map_err(|_| "wallet-cache-key")?;
    cipher
        .decrypt_inout_detached(nonce.into(), aad, payload.into(), &Tag::from(tag))
        .map_err(|_| "wallet-cache-authentication")?;
    // Reuse the allocation, including for long header chains.
    let length = bytes.len() - NONCE_BYTES - TAG_BYTES;
    bytes.copy_within(NONCE_BYTES + TAG_BYTES.., 0);
    bytes.truncate(length);
    Ok(bytes)
}

pub(crate) fn write_sealed(
    path: &Path,
    key: &[u8],
    aad: &[u8],
    mut body: Zeroizing<Vec<u8>>,
    limit: usize,
) -> RunResult<()> {
    let parent = path.parent().ok_or("cache-directory")?;
    if body.len() > limit {
        return Err("wallet-cache-size".into());
    }
    let mut nonce = [0; NONCE_BYTES];
    getrandom::getrandom(&mut nonce).map_err(|_| io::Error::other("os-entropy"))?;
    let cipher = Aes256GcmSiv::new_from_slice(key).map_err(|_| "wallet-cache-key")?;
    let tag = cipher
        .encrypt_inout_detached((&nonce).into(), aad, body.as_mut_slice().into())
        .map_err(|_| "wallet-cache-encryption")?;
    let mut staged = wallet_file::stage(parent, |file| {
        file.write_all(&nonce)?;
        file.write_all(&tag)?;
        file.write_all(&body)
    })?;
    fs::rename(&staged.0, path)?;
    staged.0.clear();
    wallet_file::sync_directory(parent)?;
    Ok(())
}
