use crate::preferences;
use cairn::{
    Network, RunResult,
    node::Peer,
    operator::{Launch, RunningNode},
};
use cairn_wallet_desktop::bootstrap::Record;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    net::SocketAddr,
    path::PathBuf,
};

const FILE: &str = "desktop-nodes.json";
const MAX_SIZE: u64 = 256 * 1024;
const MAX_PROFILES: usize = 64;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalProfile {
    pub directory: PathBuf,
    pub name: String,
    pub network: String,
    pub bind: SocketAddr,
    pub advertise: Option<SocketAddr>,
    pub bootstrap: Vec<Record>,
    pub wallet_ids: Vec<String>,
    pub open_peers: bool,
}

impl LocalProfile {
    pub fn from_launch(launch: &Launch, name: &str) -> RunResult<Self> {
        Ok(Self {
            directory: launch.directory.clone(),
            name: name_label(name)?.to_owned(),
            network: launch.network.name().into(),
            bind: launch.bind,
            advertise: launch.advertise,
            bootstrap: launch.bootstrap.iter().copied().map(Record::from).collect(),
            wallet_ids: launch.wallet_ids.iter().map(hex::encode).collect(),
            open_peers: launch.open_peers,
        })
    }

    pub fn existing(directory: PathBuf) -> RunResult<Self> {
        let directory = directory.canonicalize()?;
        let archive = directory.join("chain.redb");
        if !archive
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file())
        {
            return Err("node-file-type".into());
        }
        let network = cairn::store::Store::archive_network(&archive)?;
        let name = directory
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name_label(name).ok())
            .unwrap_or("Local node")
            .to_owned();
        Self::from_launch(
            &Launch {
                network,
                directory,
                bind: SocketAddr::from(([127, 0, 0, 1], network.port())),
                advertise: None,
                bootstrap: Vec::new(),
                wallet_ids: BTreeSet::new(),
                open_peers: false,
                prune: None,
            },
            &name,
        )
    }

    pub fn id(&self) -> String {
        // Paths are compared as native paths before the profile is added.
        self.directory.to_string_lossy().into_owned()
    }

    pub fn bootstrap_peers(&self) -> RunResult<Vec<Peer>> {
        let network = Network::named(&self.network)?;
        if self.bootstrap.len() > 16 {
            return Err("node-admission-limit".into());
        }
        self.bootstrap
            .iter()
            .map(|entry| entry.peer(network))
            .collect()
    }
}

fn name_label(name: &str) -> RunResult<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
        return Err("local-node-name".into());
    }
    Ok(name)
}

#[derive(Default)]
pub(super) struct Profiles(Vec<LocalProfile>);

impl Profiles {
    pub fn load(root: &std::path::Path) -> RunResult<Self> {
        let file = match File::open(root.join(FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_SIZE + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_SIZE {
            return Err("local-node-catalog-size".into());
        }
        let profiles: Vec<LocalProfile> = serde_json::from_slice(&bytes)?;
        let mut directories = BTreeSet::new();
        if profiles.len() > MAX_PROFILES
            || profiles.iter().any(|row| {
                !row.directory.is_absolute()
                    || name_label(&row.name).is_err()
                    || Network::named(&row.network).is_err()
                    || !directories.insert(&row.directory)
            })
        {
            return Err("local-node-catalog".into());
        }
        Ok(Self(profiles))
    }

    pub fn save(&mut self, root: &std::path::Path, mut profile: LocalProfile) -> RunResult<()> {
        profile.directory = profile.directory.canonicalize()?;
        let mut next = self.0.clone();
        if let Some(current) = next
            .iter_mut()
            .find(|row| row.directory == profile.directory)
        {
            *current = profile;
        } else {
            next.push(profile);
        }
        self.commit(root, next)
    }

    pub fn remove(&mut self, root: &std::path::Path, id: &str) -> RunResult<()> {
        let mut next = self.0.clone();
        next.retain(|row| row.id() != id);
        self.commit(root, next)
    }

    pub fn find_directory(&self, directory: &std::path::Path) -> Option<&LocalProfile> {
        self.0.iter().find(|row| row.directory == directory)
    }

    pub fn find(&self, id: &str) -> RunResult<&LocalProfile> {
        self.0
            .iter()
            .find(|row| row.id() == id)
            .ok_or_else(|| "local-node-profile".into())
    }

    pub fn rename(&mut self, root: &std::path::Path, id: &str, name: &str) -> RunResult<()> {
        let mut next = self.0.clone();
        let profile = next
            .iter_mut()
            .find(|row| row.id() == id)
            .ok_or("local-node-profile")?;
        profile.name = name_label(name)?.to_owned();
        self.commit(root, next)
    }

    fn commit(&mut self, root: &std::path::Path, mut next: Vec<LocalProfile>) -> RunResult<()> {
        for profile in &mut next {
            if let Ok(peers) = profile.bootstrap_peers() {
                profile.bootstrap = peers.into_iter().map(Record::from).collect();
            }
        }
        if next.len() > MAX_PROFILES || serde_json::to_vec(&next)?.len() as u64 > MAX_SIZE {
            return Err("local-node-catalog-size".into());
        }
        preferences::save_json(root, FILE, &next)?;
        self.0 = next;
        Ok(())
    }

    pub fn rows(
        &self,
        nodes: &BTreeMap<PathBuf, RunningNode>,
        selected: Option<&str>,
    ) -> Vec<Value> {
        self.0.iter().map(|saved| {
            let running = nodes.get(&saved.directory).filter(|node| node.running());
            let peer = running.map(RunningNode::advertised_peer);
            let listen = running.map(RunningNode::listen);
            let id = saved.id();
            json!({
                "local":true,"nodeType":"local","id":id,"name":saved.name,"network":saved.network,
                "state":if running.is_some(){"running"}else{"stopped"},
                "active":selected==Some(id.as_str()),"folder":saved.directory,
                "endpoint":peer.map(|peer|peer.endpoint.to_string()),
                "fingerprint":peer.map(|peer|hex::encode(peer.id)),
                "listen":listen.map(|address|address.to_string()),
                "lastPorts":{"peer":listen.map(|address|address.port())},
                "bytes":saved.directory.join("chain.redb").symlink_metadata().ok().filter(|meta|meta.is_file()).map(|meta|meta.len()),
                "chain":running.and_then(chain),"configuration":saved
            })
        }).collect()
    }
}

pub(super) fn chain(node: &RunningNode) -> Option<Value> {
    let local = node.local_status().ok()?;
    Some(json!({
        "height":local.status.height,"tip":hex::encode(local.status.tip),
        "connections":local.peer_sessions,"lastPeerCheck":local.last_peer_check,
        "mempool":local.pending,"nextBlockWork":local.next_block_work,"chainWork":local.chain_work,
        "bytes":node.directory().join("chain.redb").metadata().ok().map(|metadata|metadata.len())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_bootstrap_migrates_to_address_and_preserves_its_pin() -> RunResult<()> {
        use cairn_wallet_desktop::bootstrap;

        let root =
            std::env::temp_dir().join(format!("cairn-bootstrap-catalog-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let result = (|| -> RunResult<()> {
            let network = Network::Regtest;
            let pinned = Peer {
                network,
                endpoint: "127.0.0.1:39491".parse()?,
                id: [19; 64],
            };
            let profile = LocalProfile {
                directory: root.join("sample"),
                name: "Legacy profile".into(),
                network: network.name().into(),
                bind: "127.0.0.1:0".parse()?,
                advertise: None,
                bootstrap: vec![Record::Legacy(cairn::node::invitation(pinned))],
                wallet_ids: Vec::new(),
                open_peers: true,
            };
            let identity = profile.id();
            let path = root.join(FILE);
            let old = serde_json::to_vec(&[profile])?;
            std::fs::write(&path, &old)?;
            let mut catalog = Profiles::load(&root)?;
            assert_eq!(catalog.find(&identity)?.bootstrap_peers()?, [pinned]);
            assert_eq!(std::fs::read(&path)?, old);
            catalog.rename(&root, &identity, "Updated profile")?;
            let data: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
            assert_eq!(
                data[0]["bootstrap"][0]["endpoint"],
                pinned.endpoint.to_string()
            );
            assert_eq!(
                data[0]["bootstrap"][0]["fingerprint"],
                hex::encode(pinned.id)
            );
            let stored = Profiles::load(&root)?.find(&identity)?.bootstrap_peers()?;
            assert_eq!(
                bootstrap::candidate(network, &pinned.endpoint.to_string(), &stored)?,
                pinned
            );
            let other = cairn::node::invitation(Peer {
                id: [18; 64],
                ..pinned
            });
            assert!(bootstrap::candidate(network, &other, &stored).is_err());
            Ok(())
        })();
        std::fs::remove_file(root.join(FILE))?;
        std::fs::remove_dir(root)?;
        result
    }

    #[test]
    fn existing_profile_is_saved_without_starting_and_removal_preserves_archive() {
        let root = std::env::temp_dir().join(format!("cairn-profile-test-{}", std::process::id()));
        let directory = root.join("node");
        std::fs::create_dir(&root).unwrap();
        let result = (|| -> RunResult<()> {
            std::fs::create_dir(&directory)?;
            let archive = directory.join("chain.redb");
            drop(cairn::store::Store::create(Network::Regtest, &archive)?);
            let mut catalog = Profiles::default();
            let profile = LocalProfile::existing(directory.clone())?;
            let id = profile.id();
            assert_eq!(profile.network, "regtest");
            catalog.save(&root, profile)?;
            catalog.rename(&root, &id, "Test archive")?;
            let mut reopened = Profiles::load(&root)?;
            let rows = reopened.rows(&BTreeMap::new(), None);
            assert_eq!(rows[0]["name"], "Test archive");
            assert_eq!(rows[0]["state"], "stopped");
            assert_eq!(rows[0]["active"], false);
            assert!(rows[0]["chain"].is_null());
            reopened.remove(&root, &id)?;
            assert!(Profiles::load(&root)?.0.is_empty());
            assert_eq!(
                cairn::store::Store::archive_network(&archive)?,
                Network::Regtest
            );
            assert!(!directory.join("node.idn").exists());
            Ok(())
        })();
        std::fs::remove_dir_all(root).unwrap();
        result.unwrap();
    }

    #[test]
    fn starting_an_existing_profile_cannot_recreate_its_missing_archive() {
        let directory =
            std::env::temp_dir().join(format!("cairn-missing-archive-{}", std::process::id()));
        assert!(!directory.exists());
        let result = RunningNode::start_existing(
            Launch {
                network: Network::Regtest,
                directory: directory.clone(),
                bind: "127.0.0.1:0".parse().unwrap(),
                advertise: None,
                bootstrap: Vec::new(),
                wallet_ids: BTreeSet::new(),
                open_peers: false,
                prune: None,
            },
            b"Disposable identity password",
        );
        assert!(result.is_err());
        assert!(!directory.exists());
    }
}
