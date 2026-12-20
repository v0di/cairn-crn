use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::SocketAddr,
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

use super::Launch;
use crate::{Network, RunResult, address_connection, node, store::PruneLimit, wallet_file};

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_PROFILES: usize = 128;

#[derive(Clone)]
pub struct LocalProfile {
    pub launch: Launch,
    pub services: node::PublicServices,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    directory: PathBuf,
    network: String,
    bind: SocketAddr,
    advertise: Option<SocketAddr>,
    bootstrap: Vec<String>,
    open_peers: bool,
    wallet_sync: bool,
    mining: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prune_mib: Option<u64>,
}

impl Record {
    fn read(self) -> RunResult<LocalProfile> {
        if !self.directory.is_absolute() || self.bootstrap.len() > 16 {
            return Err("invalid local node profile".into());
        }
        let network = Network::named(&self.network)?;
        let bootstrap = self
            .bootstrap
            .iter()
            .map(|address| address_connection::target(network, address))
            .collect::<RunResult<_>>()?;
        Ok(LocalProfile {
            launch: Launch {
                directory: self.directory,
                network,
                bind: self.bind,
                advertise: self.advertise,
                bootstrap,
                open_peers: self.open_peers,
                prune: self.prune_mib.map(PruneLimit::from_mib).transpose()?,
                wallet_ids: Default::default(),
            },
            services: node::PublicServices {
                wallet_sync: self.wallet_sync,
                mining: self.mining,
            },
        })
    }
}

impl From<LocalProfile> for Record {
    fn from(profile: LocalProfile) -> Self {
        let launch = profile.launch;
        Self {
            directory: launch.directory,
            network: launch.network.name().into(),
            bind: launch.bind,
            advertise: launch.advertise,
            bootstrap: launch
                .bootstrap
                .into_iter()
                .map(|peer| {
                    if peer.id == [0; 64] {
                        peer.endpoint.to_string()
                    } else {
                        node::invitation(peer)
                    }
                })
                .collect(),
            open_peers: launch.open_peers,
            wallet_sync: profile.services.wallet_sync,
            mining: profile.services.mining,
            prune_mib: launch.prune.map(PruneLimit::mib),
        }
    }
}

/// Local Node app launch settings. Identity passwords and live session state stay in memory.
#[derive(Clone)]
pub struct ProfileCatalog(PathBuf);

impl ProfileCatalog {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn records(&self) -> RunResult<Vec<Record>> {
        let file = match File::open(&self.0) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("node profile catalog exceeds its size limit".into());
        }
        let records = serde_json::from_slice::<Vec<Record>>(&bytes)?;
        if records.len() > MAX_PROFILES {
            return Err("node profile catalog has too many profiles".into());
        }
        Ok(records)
    }

    pub fn load(&self) -> RunResult<Vec<LocalProfile>> {
        self.records()?.into_iter().map(Record::read).collect()
    }

    pub fn remember(&self, mut profile: LocalProfile) -> RunResult<()> {
        if let Ok(directory) = profile.launch.directory.canonicalize() {
            profile.launch.directory = directory;
        }
        let parent = self.0.parent().ok_or("missing node profile directory")?;
        fs::create_dir_all(parent)?;
        let guard = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension("lock"))?;
        guard.lock()?;

        // Validate the existing catalog before updating it, so damage never silently erases entries.
        let mut profiles = self.load()?;
        let directory = &profile.launch.directory;
        if let Some(current) = profiles.iter_mut().find(|current| {
            &current.launch.directory == directory
                || current
                    .launch
                    .directory
                    .canonicalize()
                    .is_ok_and(|saved| &saved == directory)
        }) {
            *current = profile;
        } else {
            profiles.push(profile);
        }
        if profiles.len() > MAX_PROFILES {
            return Err("node profile catalog has too many profiles".into());
        }
        let records: Vec<_> = profiles.into_iter().map(Record::from).collect();
        let bytes = serde_json::to_vec_pretty(&records)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("node profile catalog exceeds its size limit".into());
        }
        let mut staged = wallet_file::stage(parent, |file| file.write_all(&bytes))?;
        fs::rename(&staged.0, &self.0)?;
        staged.0.clear();
        wallet_file::sync_directory(parent)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn concurrent_profile_updates_preserve_pins_and_reject_a_damaged_catalog() -> RunResult<()> {
        let folder = std::env::temp_dir().join(format!(
            "cairn-profile-catalog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&folder)?;
        let result = (|| -> RunResult<()> {
            let path = folder.join("profiles.json");
            let catalog = ProfileCatalog::new(path.clone());
            let target = "127.0.0.1:34031".parse()?;
            let profile = |name: &str| LocalProfile {
                launch: Launch {
                    directory: folder.join(name),
                    network: Network::Regtest,
                    bind: target,
                    advertise: Some(target),
                    bootstrap: vec![node::Peer {
                        network: Network::Regtest,
                        endpoint: target,
                        id: [7; 64],
                    }],
                    wallet_ids: Default::default(),
                    open_peers: true,
                    prune: None,
                },
                services: node::PublicServices {
                    wallet_sync: true,
                    mining: false,
                },
            };
            thread::scope(|scope| -> RunResult<()> {
                let first = scope.spawn(|| catalog.remember(profile("one")));
                catalog.remember(profile("two"))?;
                first.join().expect("catalog writer panicked")
            })?;
            let profiles = catalog.load()?;
            assert_eq!(profiles.len(), 2);
            assert!(
                profiles
                    .iter()
                    .all(|profile| profile.launch.bootstrap[0].id == [7; 64])
            );
            // The path was saved before the folder existed. Opening a real folder may produce
            // a different canonical spelling on Windows, but must still update the same entry.
            fs::create_dir(folder.join("two"))?;
            let mut update = profile("two");
            update.services.mining = true;
            update.launch.prune = Some(PruneLimit::from_mib(256)?);
            catalog.remember(update)?;
            let profiles = catalog.load()?;
            assert_eq!(profiles.len(), 2);
            assert_eq!(
                profiles
                    .iter()
                    .filter(|profile| profile.services.mining)
                    .count(),
                1
            );
            assert_eq!(
                profiles
                    .iter()
                    .find(|profile| profile.services.mining)
                    .and_then(|profile| profile.launch.prune)
                    .map(PruneLimit::mib),
                Some(256)
            );
            fs::write(&path, b"[")?;
            assert!(catalog.load().is_err());
            assert!(catalog.remember(profile("three")).is_err());
            assert_eq!(fs::read(path)?, b"[");
            Ok(())
        })();
        fs::remove_dir_all(folder)?;
        result
    }
}
