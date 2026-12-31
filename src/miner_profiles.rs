//! Saved desktop mining endpoints and their explicit identity pins.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    Network, RunResult, address_connection,
    node::Peer,
    service_discovery::{DEFAULT_DISCOVERY, MAX_CONNECTIONS},
    wallet_file,
};

const NETWORKS: [Network; 3] = [Network::Mainnet, Network::Testnet, Network::Regtest];
const MAX_BYTES: u64 = 8 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    network: String,
    address: SocketAddr,
    identity: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    network: String,
    nodes: Vec<Entry>,
    #[serde(default = "default_discovery")]
    discover: bool,
}

fn default_discovery() -> bool {
    DEFAULT_DISCOVERY
}

pub struct Profiles(PathBuf);

/// Desktop session limits are separate from endpoint pins. Zero disables
/// a numeric limit. A missing file retains the previous unlimited behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub minutes: u32,
    pub blocks: u32,
    pub ac_only: bool,
    pub temperature: u8,
}

impl Limits {
    fn validate(self) -> RunResult<Self> {
        if self.minutes > 10_080
            || self.blocks > 10_000
            || (self.temperature != 0 && !(50..=100).contains(&self.temperature))
        {
            return Err("Invalid mining safeguards.".into());
        }
        Ok(self)
    }
}

impl Profiles {
    pub fn new(root: &Path) -> Self {
        Self(root.join("connections.json"))
    }

    pub fn load(&self) -> RunResult<(Network, Vec<Peer>)> {
        self.settings().map(|(network, peers, _)| (network, peers))
    }

    pub fn limits(&self) -> RunResult<Limits> {
        let path = self.0.with_file_name("limits.json");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Limits::default()),
            Ok(meta) if meta.is_file() && meta.len() <= 1024 => (),
            _ => return Err("Invalid mining safeguards file.".into()),
        }
        let mut bytes = Vec::new();
        File::open(path)?.take(1025).read_to_end(&mut bytes)?;
        if bytes.len() > 1024 {
            return Err("Invalid mining safeguards file.".into());
        }
        serde_json::from_slice::<Limits>(&bytes)?.validate()
    }

    pub fn save_limits(&self, limits: Limits) -> RunResult<()> {
        let bytes = serde_json::to_vec(&limits.validate()?)?;
        let path = self.0.with_file_name("limits.json");
        let parent = path.parent().ok_or("mining settings directory")?;
        fs::create_dir_all(parent)?;
        let _lock = wallet_file::mutation_lock(&path)?;
        self.limits()?;
        let mut staged = wallet_file::stage(parent, |file| file.write_all(&bytes))?;
        fs::rename(&staged.0, &path)?;
        staged.0.clear();
        wallet_file::sync_directory(parent)?;
        Ok(())
    }

    pub fn settings(&self) -> RunResult<(Network, Vec<Peer>, bool)> {
        let metadata = match fs::symlink_metadata(&self.0) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok((Network::Regtest, Vec::new(), DEFAULT_DISCOVERY));
            }
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            return Err("invalid mining connection profiles".into());
        }
        let mut bytes = Vec::new();
        File::open(&self.0)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("mining connection profiles exceed their size limit".into());
        }
        let record: Record = serde_json::from_slice(&bytes)?;
        if record.nodes.len() > NETWORKS.len() * MAX_CONNECTIONS {
            return Err("too many mining connection profiles".into());
        }
        let mut peers = Vec::with_capacity(record.nodes.len());
        for entry in record.nodes {
            let network = Network::named(&entry.network)?;
            let peer = Peer {
                network,
                endpoint: address_connection::endpoint(network, &entry.address.to_string())?,
                id: hex::decode(entry.identity)?
                    .try_into()
                    .map_err(|_| "mining node identity")?,
            };
            validate_add(&peers, peer)?;
            peers.push(peer);
        }
        Ok((Network::named(&record.network)?, peers, record.discover))
    }

    pub fn add(&self, peer: Peer) -> RunResult<Vec<Peer>> {
        self.update(|_, peers, _| {
            validate_add(peers, peer)?;
            peers.push(peer);
            Ok(())
        })
    }

    pub fn remove(&self, peer: Peer) -> RunResult<Vec<Peer>> {
        self.update(|_, peers, _| {
            peers.retain(|item| *item != peer);
            Ok(())
        })
    }

    pub fn select_network(&self, network: Network) -> RunResult<Vec<Peer>> {
        self.update(|current, _, _| {
            *current = network;
            Ok(())
        })
    }

    pub fn set_discovery(&self, enabled: bool) -> RunResult<()> {
        if !enabled {
            for network in NETWORKS {
                let root = self.0.parent().ok_or("mining connections directory")?;
                if root
                    .join(network.name())
                    .join("mining-discoveries.cache")
                    .try_exists()?
                {
                    crate::miner_cache::HeaderCache::open(root, network)?
                        .save_discoveries(&Default::default())?;
                }
            }
        }
        self.update(|_, _, discover| {
            *discover = enabled;
            Ok(())
        })?;
        Ok(())
    }

    pub fn discoveries(&self, network: Network) -> RunResult<Vec<Peer>> {
        let root = self.0.parent().ok_or("mining connections directory")?;
        if !root
            .join(network.name())
            .join("mining-discoveries.cache")
            .try_exists()?
        {
            return Ok(Vec::new());
        }
        let cache = crate::miner_cache::HeaderCache::open(root, network)?;
        Ok(cache.discoveries()?.into_iter().collect())
    }

    pub fn forget_discovery(&self, peer: Peer) -> RunResult<()> {
        let root = self.0.parent().ok_or("mining connections directory")?;
        let cache = crate::miner_cache::HeaderCache::open(root, peer.network)?;
        let mut peers = cache.discoveries()?;
        if peers.remove(&peer) {
            cache.save_discoveries(&peers)?;
        }
        Ok(())
    }

    fn update(
        &self,
        edit: impl FnOnce(&mut Network, &mut Vec<Peer>, &mut bool) -> RunResult<()>,
    ) -> RunResult<Vec<Peer>> {
        let parent = self.0.parent().ok_or("mining connections directory")?;
        fs::create_dir_all(parent)?;
        let _lock = wallet_file::mutation_lock(&self.0)?;
        let (mut network, mut peers, mut discover) = self.settings()?;
        edit(&mut network, &mut peers, &mut discover)?;
        let bytes = serde_json::to_vec_pretty(&Record {
            network: network.name().into(),
            discover,
            nodes: peers
                .iter()
                .map(|peer| Entry {
                    network: peer.network.name().into(),
                    address: peer.endpoint,
                    identity: hex::encode(peer.id),
                })
                .collect(),
        })?;
        let mut staged = wallet_file::stage(parent, |file| file.write_all(&bytes))?;
        fs::rename(&staged.0, &self.0)?;
        staged.0.clear();
        wallet_file::sync_directory(parent)?;
        Ok(peers)
    }
}

pub fn validate_add(peers: &[Peer], peer: Peer) -> RunResult<()> {
    if peer.id == [0; 64]
        || address_connection::endpoint(peer.network, &peer.endpoint.to_string())? != peer.endpoint
    {
        return Err("invalid mining node profile".into());
    }
    if peers.iter().any(|item| {
        item.network == peer.network && (item.id == peer.id || item.endpoint == peer.endpoint)
    }) {
        return Err("This node is already in the list.".into());
    }
    if peers
        .iter()
        .filter(|item| item.network == peer.network)
        .count()
        >= MAX_CONNECTIONS
    {
        return Err("Keep up to four configured nodes per network.".into());
    }
    Ok(())
}
