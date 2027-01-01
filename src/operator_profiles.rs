use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::SocketAddr,
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

use super::{Launch, MAX_WALLET_IDS, WalletAccess, wallet_identity};
use crate::{Digest, Network, RunResult, address_connection, node, store::PruneLimit, wallet_file};

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_PROFILES: usize = 128;

#[derive(Clone)]
pub struct LocalProfile {
    pub launch: Launch,
    pub services: node::PublicServices,
}

#[derive(Serialize, Deserialize, PartialEq)]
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    wallet_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prune_mib: Option<u64>,
}

impl Record {
    fn read(self) -> RunResult<LocalProfile> {
        if !self.directory.is_absolute() || self.bootstrap.len() > 16 {
            return Err("invalid local node profile".into());
        }
        let network = Network::named(&self.network)?;
        let wallet_ids = self
            .wallet_ids
            .iter()
            .map(|id| wallet_identity(id))
            .collect::<RunResult<BTreeSet<_>>>()?;
        if wallet_ids.len() != self.wallet_ids.len() || wallet_ids.len() > MAX_WALLET_IDS {
            return Err("Invalid or duplicate authorized wallet identities.".into());
        }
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
                wallet_ids,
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
            wallet_ids: launch.wallet_ids.iter().map(hex::encode).collect(),
            prune_mib: launch.prune.map(PruneLimit::mib),
        }
    }
}

/// Local Node app launch settings. Identity passwords and live session state stay in memory.
#[derive(Clone)]
pub struct ProfileCatalog(PathBuf);

// A newly created profile may still have its original (non-verbatim on
// Windows) spelling in the UI while the catalog stores the canonical path.
fn same_directory(saved: &Launch, profile: &Launch) -> bool {
    saved.directory == profile.directory
        || saved.directory.canonicalize().is_ok_and(|path| {
            profile
                .directory
                .canonicalize()
                .is_ok_and(|other| path == other)
        })
}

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

    // Hold the lease for the whole listener lifetime. A second Node window
    // must not edit a supposedly stopped profile behind the running listener.
    pub fn lock_profile(&self, profile: &Launch, previously_saved: bool) -> RunResult<File> {
        let lease = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(profile.directory.join("wallet-access.lock"))?;
        lease
            .try_lock()
            .map_err(|_| "This node profile is in use by another window.")?;
        let profiles = self.load()?;
        let current = profiles
            .iter()
            .find(|saved| same_directory(&saved.launch, profile));
        if current.is_some_and(|saved| {
            saved.launch.network != profile.network || saved.launch.wallet_ids != profile.wallet_ids
        }) || (previously_saved && current.is_none())
        {
            return Err(
                "Node permissions changed. Reopen Cairn Node to reload this profile.".into(),
            );
        }
        Ok(lease)
    }

    pub fn remember(&self, mut profile: LocalProfile) -> RunResult<()> {
        if let Ok(directory) = profile.launch.directory.canonicalize() {
            profile.launch.directory = directory;
        }
        self.edit(|profiles| {
            if let Some(current) = profiles
                .iter_mut()
                .find(|current| same_directory(&current.launch, &profile.launch))
            {
                if current.launch.network != profile.launch.network
                    || current.launch.wallet_ids != profile.launch.wallet_ids
                {
                    return Err(
                        "Node permissions changed. Reopen Cairn Node before starting this profile."
                            .into(),
                    );
                }
                *current = profile;
            } else {
                profiles.push(profile);
            }
            Ok(())
        })
    }

    /// Forget a saved profile without deleting the chain, identity, or directory.
    pub fn remove(&self, profile: &LocalProfile) -> RunResult<()> {
        let _lease = match self.lock_profile(&profile.launch, true) {
            Ok(lease) => Some(lease),
            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|err| err.kind() == io::ErrorKind::NotFound) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        self.edit(|profiles| {
            let index = profiles
                .iter()
                .position(|saved| same_directory(&saved.launch, &profile.launch))
                .ok_or("This node is no longer saved. Reopen Cairn Node.")?;
            let mut actual = Record::from(profiles[index].clone());
            let expected = Record::from(profile.clone());
            // The running session may use the non-verbatim Windows spelling.
            actual.directory.clone_from(&expected.directory);
            if actual != expected {
                return Err(
                    "This node changed elsewhere. Reopen Cairn Node before removing it.".into(),
                );
            }
            profiles.remove(index);
            Ok(())
        })
    }

    pub fn update_wallets(
        &self,
        profile: &Launch,
        ids: &BTreeSet<Digest>,
        access: Option<&WalletAccess>,
    ) -> RunResult<()> {
        if ids.len() > MAX_WALLET_IDS || ids.contains(&[0; 64]) {
            return Err("Invalid wallet permissions.".into());
        }
        let _lease = if access.is_none() {
            Some(self.lock_profile(profile, true)?)
        } else {
            None
        };
        self.edit(|profiles| {
            let current = profiles
                .iter_mut()
                .find(|saved| {
                    same_directory(&saved.launch, profile)
                        && saved.launch.network == profile.network
                })
                .ok_or("The selected node profile is missing.")?;
            if current.launch.wallet_ids != profile.wallet_ids {
                return Err("Wallet permissions changed elsewhere. Reopen Cairn Node.".into());
            }
            current.launch.wallet_ids.clone_from(ids);
            Ok(())
        })?;
        if let Some(access) = access {
            access.0.replace(ids)?;
        }
        Ok(())
    }

    fn edit(&self, change: impl FnOnce(&mut Vec<LocalProfile>) -> RunResult<()>) -> RunResult<()> {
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
        change(&mut profiles)?;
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
            let saved = profiles
                .iter()
                .find(|profile| profile.services.mining)
                .unwrap();
            assert!(saved.launch.wallet_ids.is_empty());
            let grants = BTreeSet::from([[1; 64], [2; 64]]);
            catalog.update_wallets(&saved.launch, &grants, None)?;
            assert!(catalog.remember(saved.clone()).is_err());
            assert!(
                catalog
                    .update_wallets(&saved.launch, &BTreeSet::new(), None)
                    .is_err()
            );
            assert!(catalog.lock_profile(&saved.launch, true).is_err());
            let updated = catalog
                .load()?
                .into_iter()
                .find(|profile| profile.services.mining)
                .unwrap();
            assert_eq!(updated.launch.wallet_ids, grants);
            let oversized = (0..=MAX_WALLET_IDS)
                .map(|index| {
                    let mut id = [1; 64];
                    id[..2].copy_from_slice(&(index as u16).to_be_bytes());
                    id
                })
                .collect();
            assert!(
                catalog
                    .update_wallets(&updated.launch, &oversized, None)
                    .is_err()
            );
            assert!(
                catalog.remove(saved).is_err(),
                "stale permissions must survive"
            );
            let lease = catalog.lock_profile(&updated.launch, true)?;
            assert!(catalog.remove(&updated).is_err());
            drop(lease);
            let mut records = catalog.records()?;
            for bad in [
                vec!["bad".into()],
                vec![hex::encode([0; 64])],
                vec![hex::encode([1; 64]); 2],
            ] {
                records[0].wallet_ids = bad;
                fs::write(&path, serde_json::to_vec(&records)?)?;
                assert!(catalog.load().is_err());
                assert!(
                    catalog
                        .update_wallets(&updated.launch, &BTreeSet::new(), None)
                        .is_err()
                );
            }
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
