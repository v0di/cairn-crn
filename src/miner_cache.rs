use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use zeroize::Zeroizing;

use crate::{
    Network, RunResult,
    ledger::Block,
    wallet_cache::{HEADER_CACHE_LIMIT, read_sealed, write_sealed},
    wallet_file,
};

pub(crate) struct HeaderCache {
    path: PathBuf,
    key: Zeroizing<[u8; 32]>,
    context: Vec<u8>,
    _lock: File,
}

impl HeaderCache {
    pub(crate) fn open(root: &Path, network: Network) -> RunResult<Self> {
        let directory = root.join(network.name());
        fs::create_dir_all(&directory)?;
        let path = directory.join("verified-headers.cache");
        let lock = wallet_file::mutation_lock(&path)?;
        let key_path = directory.join("header-cache.key");
        let mut key = Zeroizing::new([0; 32]);
        match fs::symlink_metadata(&key_path) {
            Ok(metadata) => {
                if !metadata.is_file() || metadata.len() != 32 {
                    return Err("miner-cache-key-format".into());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if metadata.permissions().mode() & 0o077 != 0 {
                        return Err("miner-cache-key-permissions".into());
                    }
                }
                let mut file = File::open(&key_path)?;
                file.read_exact(&mut *key)?;
                if file.read(&mut [0])? != 0 {
                    return Err("miner-cache-key-format".into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                getrandom::getrandom(&mut *key).map_err(|_| io::Error::other("os-entropy"))?;
                wallet_file::publish(&key_path, &*key)?;
            }
            Err(error) => return Err(error.into()),
        }
        let mut context = b"CAIRN/1/local-miner-header-cache/".to_vec();
        context.extend_from_slice(&Block::genesis(network).header.id());
        Ok(Self {
            path,
            key,
            context,
            _lock: lock,
        })
    }

    pub(crate) fn read(&self) -> RunResult<Zeroizing<Vec<u8>>> {
        read_sealed(&self.path, &self.key[..], &self.context, HEADER_CACHE_LIMIT)
    }

    pub(crate) fn write(&self, bytes: Vec<u8>) -> RunResult<()> {
        write_sealed(
            &self.path,
            &self.key[..],
            &self.context,
            Zeroizing::new(bytes),
            HEADER_CACHE_LIMIT,
        )
    }
}
