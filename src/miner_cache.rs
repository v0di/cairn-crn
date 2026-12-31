use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use zeroize::Zeroizing;

use crate::{
    Network, RunResult,
    ledger::Block,
    node::Peer,
    wallet_cache::{HEADER_CACHE_LIMIT, read_sealed, write_sealed},
    wallet_file,
};

pub(crate) struct HeaderCache {
    network: Network,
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
            network,
            path,
            key,
            context,
            _lock: lock,
        })
    }

    pub(crate) fn discoveries(&self) -> RunResult<BTreeSet<Peer>> {
        let path = self.path.with_file_name("mining-discoveries.cache");
        let bytes = match read_sealed(&path, &self.key[..], &self.discovery_context(), 8192) {
            Ok(bytes) => bytes,
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
            {
                return Ok(BTreeSet::new());
            }
            Err(error) => return Err(error),
        };
        let rows: Vec<(std::net::SocketAddr, String)> = serde_json::from_slice(&bytes)?;
        if rows.len() > usize::from(crate::service_discovery::MAX_RECORDS) {
            return Err("mining-discovery-limit".into());
        }
        let mut peers = BTreeSet::new();
        for (endpoint, id) in rows {
            let peer = Peer {
                network: self.network,
                endpoint,
                id: hex::decode(id)?
                    .try_into()
                    .map_err(|_| "mining-discovery-id")?,
            };
            if peer.id == [0; 64]
                || crate::discovery::scope(self.network, endpoint).is_none()
                || peers
                    .iter()
                    .any(|p: &Peer| p.endpoint == endpoint || p.id == peer.id)
            {
                return Err("mining-discovery-entry".into());
            }
            peers.insert(peer);
        }
        Ok(peers)
    }

    fn discovery_context(&self) -> Vec<u8> {
        let mut context = self.context.clone();
        context.extend_from_slice(b"/authenticated-mining-endpoints");
        context
    }

    pub(crate) fn save_discoveries(&self, peers: &BTreeSet<Peer>) -> RunResult<()> {
        let rows: Vec<_> = peers
            .iter()
            .map(|p| (p.endpoint, hex::encode(p.id)))
            .collect();
        write_sealed(
            &self.path.with_file_name("mining-discoveries.cache"),
            &self.key[..],
            &self.discovery_context(),
            Zeroizing::new(serde_json::to_vec(&rows)?),
            8192,
        )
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
