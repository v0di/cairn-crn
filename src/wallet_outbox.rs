//! Signed payments are durable before submission. The owner, rather than the
//! filename, scopes reservations so a restored copy cannot reuse the inputs.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::{bounded, digest, filename};
use crate::{
    Digest, Network, RunResult, now,
    transaction::{MAX_BYTES, Outpoint, Transaction},
    wallet_file,
};

const LIMIT: usize = 128;

pub(super) struct Payment {
    pub tx: Transaction,
    pub time: u64,
    path: PathBuf,
}

pub(super) type Pending = BTreeMap<Digest, Payment>;

pub(super) struct Outbox {
    folder: PathBuf,
    legacy: PathBuf,
    network: Network,
    owner: Digest,
}

impl Outbox {
    pub fn new(root: &Path, network: Network, wallet: &str, owner: Digest) -> RunResult<Self> {
        if !filename(wallet) {
            return Err("wallet-selection".into());
        }
        let root = root.join("outbox");
        let folder = root.join(hex::encode(owner));
        fs::create_dir_all(&folder)?;
        if !fs::symlink_metadata(&folder)?.is_dir() {
            return Err("payment-storage".into());
        }
        Ok(Self {
            folder,
            legacy: root.join(format!("{wallet}.pending")),
            network,
            owner,
        })
    }

    pub fn lock(&self) -> RunResult<File> {
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.folder.join("payments.lock"))?;
        lock.try_lock().map_err(|_| "payment-in-progress")?;
        Ok(lock)
    }

    pub fn load(&self) -> RunResult<Pending> {
        let mut pending = Pending::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".pending")) else {
                continue;
            };
            let id = digest(id)?;
            let payment = self.read(&entry.path())?;
            if payment.tx.id() != id || pending.len() >= LIMIT {
                return Err("payment-storage".into());
            }
            pending.insert(id, payment);
        }
        // A v0.9.16 wallet could have one signed transaction awaiting recovery.
        match fs::symlink_metadata(&self.legacy) {
            Ok(_) => {
                let payment = self.read(&self.legacy)?;
                let id = payment.tx.id();
                let path = self.folder.join(format!("{}.pending", hex::encode(id)));
                if let Some(saved) = pending.get(&id) {
                    if saved.tx.encode() != payment.tx.encode() {
                        return Err("payment-storage".into());
                    }
                } else {
                    // Publish first. A crash before unlinking the old name
                    // leaves two identical records that the next load merges.
                    wallet_file::publish(&path, &payment.tx.encode())?;
                    OpenOptions::new()
                        .write(true)
                        .open(&path)?
                        .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(payment.time))?;
                    pending.insert(id, Payment { path, ..payment });
                }
                fs::remove_file(&self.legacy)?;
                wallet_file::sync_directory(self.legacy.parent().ok_or("payment-storage")?)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(pending)
    }

    fn read(&self, path: &Path) -> RunResult<Payment> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() {
            return Err("payment-storage".into());
        }
        let tx = Transaction::decode(&bounded(path, MAX_BYTES as u64)?)?;
        if tx.body().network != self.network || tx.body().is_coinbase() {
            return Err("payment-storage".into());
        }
        tx.verify(&vec![self.owner; tx.body().inputs.len()])?;
        let time = meta
            .modified()?
            .duration_since(UNIX_EPOCH)?
            .as_secs()
            .min(now());
        Ok(Payment {
            tx,
            time,
            path: path.to_owned(),
        })
    }

    pub fn save(&self, pending: &Pending, tx: &Transaction) -> RunResult<()> {
        if pending.len() >= LIMIT {
            return Err("payment-limit".into());
        }
        let used = reserved(pending);
        if tx.body().inputs.iter().any(|point| used.contains(point)) {
            return Err("payment-inputs-changed".into());
        }
        let name = format!("{}.pending", hex::encode(tx.id()));
        wallet_file::publish(&self.folder.join(name), &tx.encode())?;
        Ok(())
    }

    pub fn finish(&self, payment: &Payment) -> RunResult<()> {
        // Keep the exact signed bytes for recovery. Remove only the confirmed
        // record, after the archive has been published without replacement.
        let id = hex::encode(payment.tx.id());
        let archive = self.legacy.with_extension(format!("{id}.sent"));
        let bytes = payment.tx.encode();
        if let Err(e) = wallet_file::publish(&archive, &bytes)
            && (e.kind() != io::ErrorKind::AlreadyExists
                || bounded(&archive, MAX_BYTES as u64)? != bytes)
        {
            return Err(e.into());
        }
        fs::remove_file(&payment.path)?;
        wallet_file::sync_directory(payment.path.parent().ok_or("payment-storage")?)?;
        Ok(())
    }
}

pub(super) fn reserved(pending: &Pending) -> BTreeSet<Outpoint> {
    pending
        .values()
        .flat_map(|payment| payment.tx.body().inputs.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crypto,
        transaction::{Body, Output},
        wallet::Recovery,
    };

    #[test]
    fn records_survive_restart_and_legacy_recovery_without_overwriting_each_other() -> RunResult<()>
    {
        let root =
            std::env::temp_dir().join(format!("cairn-outbox-{}", super::super::random_id()?));
        let network = Network::Regtest;
        let key = Recovery::generate(network)?.spending_key(0)?;
        let owner = crypto::owner(network, &key.public_key());
        let make = |n| {
            Transaction::authorize(
                Body {
                    network,
                    height: 0,
                    extra: 0,
                    inputs: vec![Outpoint {
                        txid: [n; 64],
                        index: 0,
                    }],
                    outputs: vec![Output {
                        owner: [3; 64],
                        amount: 1,
                    }],
                },
                &[&key],
            )
        };
        let first = make(1)?;
        let second = make(2)?;
        let box1 = Outbox::new(&root, network, "first.cpw", owner)?;
        let guard = box1.lock()?;
        wallet_file::publish(&box1.legacy, &first.encode())?;
        box1.save(&box1.load()?, &second)?;
        assert!(box1.save(&box1.load()?, &second).is_err());
        let copy = Outbox::new(&root, network, "copy.cpw", owner)?;
        assert!(copy.lock().is_err());
        drop(guard);
        let pending = box1.load()?;
        assert_eq!(reserved(&pending).len(), 2);
        assert_eq!(copy.load()?.len(), 2);
        assert!(!box1.legacy.exists());
        wallet_file::publish(&box1.legacy, &first.encode())?;
        assert_eq!(box1.load()?.len(), 2);
        assert!(!box1.legacy.exists());
        assert!(pending[&first.id()].time > 0);
        let row = super::super::unreported_payment(
            &pending[&first.id()],
            owner,
            &BTreeMap::from([(first.body().inputs[0], 10)]),
        )?
        .unwrap();
        assert_eq!(row["net"], "-10");
        assert_eq!(row["status"], "unknown");
        assert_eq!(row["time"], pending[&first.id()].time);
        assert!(
            super::super::unreported_payment(&pending[&first.id()], owner, &BTreeMap::new())?
                .is_none()
        );
        box1.finish(&pending[&first.id()])?;
        assert_eq!(box1.load()?.len(), 1);
        assert_eq!(box1.load()?[&second.id()].tx.encode(), second.encode());
        let path = &pending[&second.id()].path;
        fs::write(path, first.encode())?;
        assert!(box1.load().is_err());
        fs::write(path, b"truncated")?;
        assert!(box1.load().is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
