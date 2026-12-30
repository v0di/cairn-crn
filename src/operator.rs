//! Life-cycle management for a node running in the desktop application.
#[path = "operator_profiles.rs"]
mod profiles;
pub use profiles::{LocalProfile, ProfileCatalog};

pub const MAX_WALLET_IDS: usize = 256;

pub fn wallet_identity(text: &str) -> RunResult<Digest> {
    let mut id = [0; 64];
    hex::decode_to_slice(text.trim(), &mut id)
        .map_err(|_| "Enter the full 128-character hexadecimal wallet connection identity.")?;
    if id == [0; 64] {
        return Err("The wallet connection identity cannot be all zeros.".into());
    }
    Ok(id)
}

#[derive(Clone)]
pub struct WalletAccess(node::WalletAccess);

use std::{
    collections::BTreeSet,
    fs,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{
    Digest, Network, RunResult,
    node::{self, Admission, Node, Peer, PublicServices, Status},
    now, pow,
    store::{PruneLimit, Store},
    transport::Identity,
    wallet_file,
};

#[derive(Clone)]
pub struct Launch {
    pub network: Network,
    pub directory: PathBuf,
    pub bind: SocketAddr,
    pub advertise: Option<SocketAddr>,
    pub bootstrap: Vec<Peer>,
    pub wallet_ids: BTreeSet<Digest>,
    pub open_peers: bool,
    pub prune: Option<PruneLimit>,
}

pub struct RunningNode {
    node: Arc<Node>,
    peer: Peer,
    client_peer: Peer,
    client_key: Arc<Identity>,
    done: Arc<AtomicBool>,
    join: Option<JoinHandle<RunResult<()>>>,
    miner: Option<Mining>,
    directory: PathBuf,
    listen: SocketAddr,
    prune: Option<PruneLimit>,
}

// The encrypted identity KDF uses a process-wide memory budget.
static IDENTITY_OPEN: Mutex<()> = Mutex::new(());

impl RunningNode {
    pub fn start(config: Launch, password: &[u8]) -> RunResult<Self> {
        Self::launch(config, password, true, PublicServices::default())
    }

    pub fn start_existing(config: Launch, password: &[u8]) -> RunResult<Self> {
        Self::launch(config, password, false, PublicServices::default())
    }

    pub fn start_with_services(
        config: Launch,
        password: &[u8],
        create_archive: bool,
        services: PublicServices,
    ) -> RunResult<Self> {
        Self::launch(config, password, create_archive, services)
    }

    fn launch(
        config: Launch,
        password: &[u8],
        create_archive: bool,
        services: PublicServices,
    ) -> RunResult<Self> {
        if config.bootstrap.len() > 16
            || config.wallet_ids.len() > MAX_WALLET_IDS
            || config.wallet_ids.contains(&[0; 64])
        {
            return Err("node-admission-limit".into());
        }
        if config
            .bootstrap
            .iter()
            .any(|peer| peer.network != config.network)
        {
            return Err("node-network".into());
        }
        let database = config.directory.join("chain.redb");
        if create_archive {
            fs::create_dir_all(&config.directory)?;
        } else if !fs::symlink_metadata(&database).is_ok_and(|entry| entry.is_file()) {
            return Err("node-file-type".into());
        }
        let listener = TcpListener::bind(config.bind)?;
        let actual = listener.local_addr()?;
        let listening = node::PeerListener {
            bound: actual,
            configured: config.advertise,
        };
        let identity_file = config.directory.join("node.idn");
        let identity = {
            let _guard = IDENTITY_OPEN.lock().map_err(|_| "node-identity-lock")?;
            match wallet_file::load_identity(config.network, &identity_file, password) {
                Ok(identity) => identity,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    wallet_file::create_identity(config.network, &identity_file, password)?;
                    wallet_file::load_identity(config.network, &identity_file, password)?
                }
                Err(error) => return Err(error.into()),
            }
        };
        let peer = Peer {
            network: config.network,
            endpoint: listening.reported(),
            id: identity.id(),
        };
        node::parse_invitation(&node::invitation(peer))?;
        let endpoint = if actual.ip().is_unspecified() {
            if actual.is_ipv4() {
                SocketAddr::from(([127, 0, 0, 1], actual.port()))
            } else {
                SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, actual.port()))
            }
        } else if actual.ip().is_loopback() {
            actual
        } else {
            return Err("desktop-node-bind-use-loopback-or-wildcard".into());
        };
        let client_peer = Peer { endpoint, ..peer };
        let store = match fs::symlink_metadata(&database) {
            Ok(entry) if entry.is_file() => {
                let mut store = Store::open(config.network, &database, now())?;
                if let Some(limit) = config.prune {
                    store.set_prune_limit(limit)?;
                }
                store
            }
            Ok(_) => return Err("node-file-type".into()),
            Err(error) if create_archive && error.kind() == std::io::ErrorKind::NotFound => {
                Store::create_with_limit(config.network, &database, config.prune)?
            }
            Err(error) => return Err(error.into()),
        };
        let prune = store.pruned_storage().map(|state| state.limit);
        let node = Arc::new(Node::new(store)?);
        let client_key = Arc::new(Identity::generate(config.network)?);
        node.wallet_access.replace(&config.wallet_ids)?;
        let admission = Arc::new(Admission {
            open_peers: config.open_peers,
            wallets: BTreeSet::from([client_key.id()]),
            peers: config.bootstrap.iter().map(|peer| peer.id).collect(),
        });
        let identity = Arc::new(identity);
        let directory = config.directory;
        let done = Arc::new(AtomicBool::new(false));
        let task_flag = Arc::clone(&done);
        let service = Arc::clone(&node);
        let join = thread::Builder::new()
            .name("cairn-node".into())
            .spawn(move || {
                thread::scope(|scope| {
                    let followers = Arc::clone(&service);
                    let key = Arc::clone(&identity);
                    let stop = Arc::clone(&task_flag);
                    let peers = scope.spawn(move || {
                        followers.follow_listener_with_services(
                            &config.bootstrap,
                            &key,
                            listening,
                            services,
                            &stop,
                        )
                    });
                    let result = service
                        .serve_with_services(listener, identity, admission, services, &task_flag);
                    task_flag.store(true, Ordering::Relaxed);
                    peers.join().map_err(|_| "peer-worker-stopped")??;
                    result
                })
            })?;
        Ok(Self {
            node,
            peer,
            client_peer,
            client_key,
            done,
            join: Some(join),
            miner: None,
            directory,
            listen: actual,
            prune,
        })
    }

    pub fn invitation(&self) -> String {
        node::invitation(self.peer)
    }

    pub fn advertised_peer(&self) -> Peer {
        self.peer
    }

    pub fn wallet_access(&self) -> WalletAccess {
        WalletAccess(self.node.wallet_access.clone())
    }
    pub fn running(&self) -> bool {
        self.join.as_ref().is_some_and(|join| !join.is_finished())
    }
    pub fn status(&self) -> RunResult<Status> {
        self.node.status()
    }

    pub fn directory(&self) -> &std::path::Path {
        &self.directory
    }

    pub fn listen(&self) -> SocketAddr {
        self.listen
    }

    pub fn prune_limit(&self) -> Option<PruneLimit> {
        self.prune
    }

    pub fn local_status(&self) -> RunResult<node::LocalStatus> {
        self.node.local_status()
    }
    pub fn inspect_block(&self, query: node::BlockQuery) -> RunResult<node::BlockInspection> {
        self.node.inspect_block(query)
    }
    pub fn traffic(&self) -> &crate::traffic::Traffic {
        self.node.traffic()
    }
    pub fn attach(&self, workspace: &mut crate::wallet_client::Workspace) -> RunResult<()> {
        workspace.local_connection(self.client_peer, Arc::clone(&self.client_key))
    }

    pub fn mine(&mut self, owner: Digest, workers: u16, memory_mib: u32) -> RunResult<()> {
        if !self.running() {
            return Err("node-stopped".into());
        }
        if self.miner.as_ref().is_some_and(Mining::running) {
            return Err("mining-active".into());
        }
        self.stop_mining()?;
        let memory = memory_mib.checked_mul(1024).ok_or("mining-memory-budget")?;
        let maximum = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(64);
        if workers == 0
            || usize::from(workers) > maximum
            || u32::from(workers) * pow::MEMORY_KIB > memory
        {
            return Err("mining-resources".into());
        }
        let node = Arc::clone(&self.node);
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Counters::default());
        let cancel = Arc::clone(&stop);
        let counters = Arc::clone(&progress);
        let worker = thread::Builder::new()
            .name("cairn-miner".into())
            .spawn(move || {
                while !cancel.load(Ordering::Relaxed) {
                    let mut entropy = [0; 8];
                    getrandom::getrandom(&mut entropy).map_err(|_| "os-entropy")?;
                    let (mut candidate, revision) =
                        node.mining_template(&owner, u64::from_be_bytes(entropy))?;
                    while !cancel.load(Ordering::Relaxed)
                        && node.mining_job_current(candidate.header.parent, revision)?
                    {
                        let last = candidate
                            .header
                            .nonce
                            .saturating_add(u64::from(workers) * 8 - 1);
                        if let Some(proven) = pow::mine_counted(
                            &candidate.header,
                            last,
                            workers,
                            memory,
                            &cancel,
                            &counters.attempts,
                        )? {
                            candidate.header = proven;
                            match node.submit_mined(candidate) {
                                Ok(Some(true)) => {
                                    counters.accepted.fetch_add(1, Ordering::Relaxed);
                                }
                                Ok(_) => (),
                                Err(error)
                                    if error.downcast_ref::<std::io::Error>().is_some_and(
                                        |error| error.kind() == std::io::ErrorKind::WouldBlock,
                                    ) => {}
                                Err(error) => return Err(error),
                            }
                            break;
                        }
                        let Some(next) = last.checked_add(1) else {
                            break;
                        };
                        candidate.header.nonce = next;
                    }
                }
                Ok(())
            })?;
        self.miner = Some(Mining {
            stop,
            progress,
            started: Instant::now(),
            worker,
        });
        Ok(())
    }

    pub fn mining_status(&self) -> Option<MiningStatus> {
        self.miner.as_ref().map(|miner| MiningStatus {
            running: miner.running(),
            elapsed: miner.started.elapsed(),
            attempts: miner.progress.attempts.load(Ordering::Relaxed),
            accepted: miner.progress.accepted.load(Ordering::Relaxed),
        })
    }

    pub fn stop_mining(&mut self) -> RunResult<()> {
        if let Some(miner) = self.miner.take() {
            miner.stop.store(true, Ordering::Relaxed);
            miner.worker.join().map_err(|_| "mining-worker-stopped")??;
        }
        Ok(())
    }

    pub fn stop(&mut self) -> RunResult<()> {
        let mining = self.stop_mining();
        self.done.store(true, Ordering::Relaxed);
        let worker = self
            .join
            .take()
            .map(|join| join.join().map_err(|_| "node-worker-stopped"))
            .transpose()?;
        if let Some(result) = worker {
            result?;
        }
        mining
    }
}

impl Drop for RunningNode {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[derive(Default)]
struct Counters {
    attempts: AtomicU64,
    accepted: AtomicU64,
}

struct Mining {
    stop: Arc<AtomicBool>,
    progress: Arc<Counters>,
    started: Instant,
    worker: JoinHandle<RunResult<()>>,
}
impl Mining {
    fn running(&self) -> bool {
        !self.worker.is_finished()
    }
}

pub struct MiningStatus {
    pub running: bool,
    pub elapsed: Duration,
    pub attempts: u64,
    pub accepted: u64,
}
