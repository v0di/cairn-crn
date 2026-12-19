//! Saved desktop mining endpoints and their explicit identity pins.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    Network, RunResult, address_connection, node::Peer, service_discovery::MAX_CONNECTIONS,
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
}

pub struct Profiles(PathBuf);

impl Profiles {
    pub fn new(root: &Path) -> Self {
        Self(root.join("connections.json"))
    }

    pub fn load(&self) -> RunResult<(Network, Vec<Peer>)> {
        let metadata = match fs::symlink_metadata(&self.0) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok((Network::Regtest, Vec::new()));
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
        Ok((Network::named(&record.network)?, peers))
    }

    pub fn add(&self, peer: Peer) -> RunResult<Vec<Peer>> {
        self.update(|_, peers| {
            validate_add(peers, peer)?;
            peers.push(peer);
            Ok(())
        })
    }

    pub fn remove(&self, peer: Peer) -> RunResult<Vec<Peer>> {
        self.update(|_, peers| {
            peers.retain(|item| *item != peer);
            Ok(())
        })
    }

    pub fn select_network(&self, network: Network) -> RunResult<Vec<Peer>> {
        self.update(|current, _| {
            *current = network;
            Ok(())
        })
    }

    fn update(
        &self,
        edit: impl FnOnce(&mut Network, &mut Vec<Peer>) -> RunResult<()>,
    ) -> RunResult<Vec<Peer>> {
        let parent = self.0.parent().ok_or("mining connections directory")?;
        fs::create_dir_all(parent)?;
        let _lock = wallet_file::mutation_lock(&self.0)?;
        let (mut network, mut peers) = self.load()?;
        edit(&mut network, &mut peers)?;
        let bytes = serde_json::to_vec_pretty(&Record {
            network: network.name().into(),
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
