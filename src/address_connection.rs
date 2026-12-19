//! Manual public endpoints and bounded local first-contact trust.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, IsTerminal, Read, Write},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use crate::{
    Digest, Network, RunResult,
    node::{self, Client, Peer},
    transport::{Identity, Service},
    wallet_file,
};

const MAX_PINS: usize = 128;
const MAX_BYTES: u64 = 48 * 1024;

pub fn endpoint(network: Network, input: &str) -> RunResult<SocketAddr> {
    let input = input.trim();
    if input.len() > 80 {
        return Err("connection-endpoint".into());
    }
    let addr: SocketAddr = input.parse().map_err(|_| "connection-endpoint")?;
    let addr = match addr {
        SocketAddr::V6(v6) if v6.scope_id() != 0 || v6.flowinfo() != 0 => {
            return Err("connection-endpoint-scope".into());
        }
        SocketAddr::V6(v6) => v6
            .ip()
            .to_ipv4_mapped()
            .map_or(addr, |ip| SocketAddr::from((ip, v6.port()))),
        _ => addr,
    };
    if addr.port() == 0
        || addr.ip().is_unspecified()
        || addr.ip().is_multicast()
        || addr.ip() == Ipv4Addr::BROADCAST
        || (network == Network::Regtest && !addr.ip().is_loopback())
    {
        return Err("connection-endpoint-network".into());
    }
    Ok(addr)
}

/// Connection codes are accepted as preconfigured pins for migration only.
pub fn target(network: Network, input: &str) -> RunResult<Peer> {
    if input.starts_with("cairn:") {
        let peer = node::parse_invitation(input)?;
        if peer.network != network || peer.id == [0; 64] {
            return Err("connection-identity-network".into());
        }
        return Ok(Peer {
            endpoint: endpoint(network, &peer.endpoint.to_string())?,
            ..peer
        });
    }
    Ok(Peer {
        network,
        endpoint: endpoint(network, input)?,
        id: [0; 64],
    })
}

/// Location for the standalone public Wallet and Miner trust catalog.
pub fn user_book() -> RunResult<TrustBook> {
    Ok(TrustBook::new(
        user_config_root()?.join("endpoint-trust-v1.json"),
    ))
}

pub(crate) fn user_config_root() -> RunResult<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    let root = root
        .filter(|path| path.is_absolute())
        .ok_or("connection-trust-directory")?;
    Ok(root.join("cairn"))
}

/// Resolve explicit CLI addresses with the same pin policy as the clients.
pub fn cli_targets(
    network: Network,
    inputs: &[&str],
    service: Service,
    first_use: bool,
    replacement: Option<&str>,
) -> RunResult<Vec<Peer>> {
    let targets = inputs
        .iter()
        .map(|input| target(network, input))
        .collect::<RunResult<Vec<_>>>()?;
    let endpoints: BTreeSet<_> = targets.iter().map(|peer| peer.endpoint).collect();
    if targets.is_empty() || endpoints.len() != targets.len() {
        return Err("specify distinct node addresses".into());
    }
    let replacement = replacement
        .map(|input| endpoint(network, input))
        .transpose()?;
    if replacement.is_some_and(|address| {
        !targets
            .iter()
            .any(|peer| peer.endpoint == address && peer.id == [0; 64])
    }) {
        return Err("use --node IP:PORT with --replace-node-trust IP:PORT".into());
    }
    let book = user_book()?;
    targets.into_iter().map(|peer| {
        if replacement == Some(peer.endpoint) {
            return book.replace_public(peer, service);
        }
        match book.resolve_public(peer, service, first_use) {
            Err(error) if error.to_string() == "connection-first-use-confirmation-required" && io::stdin().is_terminal() => {
                let reviewed = Client::probe_public(network, peer.endpoint, service)?;
                eprint!("Trust {} on {}? Cairn verified possession of the key. The operator is unknown. [y/N] ",
                    reviewed.endpoint, network.name());
                io::stderr().flush()?;
                let mut answer = String::new();
                io::stdin().read_line(&mut answer)?;
                if !answer.trim().eq_ignore_ascii_case("y") {
                    return Err("connection-trust-declined".into());
                }
                Client::connect_public(reviewed, service)?.status()?;
                book.remember(reviewed, None)?;
                Ok(reviewed)
            }
            result => result,
        }
    }).collect()
}

pub struct TrustBook(PathBuf);

impl TrustBook {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn entries(&self) -> RunResult<BTreeMap<String, String>> {
        let mut bytes = Vec::new();
        match File::open(&self.0) {
            Ok(file) => {
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(error) => return Err(error.into()),
        }
        if bytes.len() as u64 > MAX_BYTES {
            return Err("connection-trust-size".into());
        }
        let entries: BTreeMap<String, String> = serde_json::from_slice(&bytes)?;
        if entries.len() > MAX_PINS {
            return Err("connection-trust-size".into());
        }
        for (key, value) in &entries {
            let (network, address) = key.split_once('/').ok_or("connection-trust-record")?;
            let network = Network::named(network)?;
            let address = endpoint(network, address)?;
            if *key != Self::key(network, address) {
                return Err("connection-trust-record".into());
            }
            decode(value)?;
        }
        Ok(entries)
    }

    fn key(network: Network, address: SocketAddr) -> String {
        format!("{}/{address}", network.name())
    }

    pub fn pin(&self, network: Network, address: SocketAddr) -> RunResult<Option<Digest>> {
        self.entries()?
            .get(&Self::key(network, address))
            .map(|id| decode(id))
            .transpose()
    }

    /// Compare and persist a verified key. Concurrent first-contact decisions
    /// can agree, but they cannot replace one another.
    pub fn remember(&self, peer: Peer, previous: Option<Digest>) -> RunResult<()> {
        let id = hex::encode(peer.id);
        decode(&id)?;
        let parent = self
            .0
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let guard = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension("lock"))?;
        guard.try_lock()?;
        let mut entries = self.entries()?;
        let key = Self::key(peer.network, peer.endpoint);
        let current = entries.get(&key).map(|id| decode(id)).transpose()?;
        if current == Some(peer.id) {
            return Ok(());
        }
        if current != previous {
            return Err("connection-trust-changed".into());
        }
        if current.is_none() && entries.len() >= MAX_PINS {
            return Err("connection-trust-capacity".into());
        }
        entries.insert(key, id);
        let bytes = serde_json::to_vec(&entries)?;
        let temporary = wallet_file::stage(parent, |file| file.write_all(&bytes))?;
        fs::rename(&temporary.0, &self.0)?;
        wallet_file::sync_directory(parent)?;
        Ok(())
    }

    pub fn resolve_public(
        &self,
        mut peer: Peer,
        service: Service,
        first_use: bool,
    ) -> RunResult<Peer> {
        let known = self.pin(peer.network, peer.endpoint)?;
        if let Some(known) = known {
            if peer.id != [0; 64] && peer.id != known {
                return Err("connection-server-pin".into());
            }
            peer.id = known;
            return Ok(peer);
        }
        if peer.id != [0; 64] {
            return Ok(peer);
        }
        if !first_use {
            return Err("connection-first-use-confirmation-required".into());
        }
        let mut client = Client::dial(
            peer.endpoint,
            &Identity::generate(peer.network)?,
            service,
            None,
            None,
        )?;
        client.status()?;
        peer.id = client.endpoint_id();
        self.remember(peer, None)?;
        Ok(peer)
    }

    pub fn replace_public(&self, peer: Peer, service: Service) -> RunResult<Peer> {
        let previous = self
            .pin(peer.network, peer.endpoint)?
            .ok_or("connection-no-existing-pin")?;
        let verified = Client::probe_public(peer.network, peer.endpoint, service)?;
        self.remember(verified, Some(previous))?;
        Ok(verified)
    }
}

fn decode(value: &str) -> RunResult<Digest> {
    let mut result = [0; 64];
    hex::decode_to_slice(value, &mut result)?;
    if result == [0; 64] {
        return Err("connection-trust-record".into());
    }
    Ok(result)
}
