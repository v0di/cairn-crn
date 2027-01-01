#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cairn::{
    Digest, Network, RunResult,
    node::{BlockInspection, BlockQuery, LocalStatus, Peer, PublicServices},
    operator::{Launch, LocalProfile, ProfileCatalog, RunningNode, WalletAccess, wallet_identity},
    store::PruneLimit,
    traffic::{Report as TrafficReport, Sampler},
};
use cairn_wallet_desktop::{bootstrap, operator_shell, style};
use eframe::egui::{self, Ui};
use zeroize::Zeroizing;

#[cfg(any(test, feature = "visual-fixtures"))]
#[path = "node_fixture.rs"]
mod fixture;
mod qr;
#[path = "node_operator_view.rs"]
mod view;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
enum Screen {
    #[default]
    Overview,
    Network,
    Blockchain,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Stopped,
    Starting,
    Running,
    Stopping,
}

enum Removal {
    Confirm(usize),
    Stopping(usize),
    Saving(usize, JoinHandle<RunResult<()>>),
}

struct NodeApp {
    screen: Screen,
    setup_open: bool,
    restart_target: Option<usize>,
    removal: Option<Removal>,
    settings: cairn_wallet_desktop::operator_settings::Settings,
    network: Network,
    directory: String,
    folder_status: Option<Result<bool, String>>,
    bind: String,
    advertise: String,
    bootstrap: String,
    known_bootstrap: Vec<Peer>,
    password: Zeroizing<String>,
    reveal_password: bool,
    services: PublicServices,
    open_peers: bool,
    prune: bool,
    prune_mib: String,
    catalog: Option<ProfileCatalog>,
    nodes: Sessions,
    selected: Option<usize>,
    close_when_stopped: bool,
    notice: style::Notice,
    connection_qr: Option<egui::TextureHandle>,
    wallet_input: String,
    revoke: Option<Digest>,
    wallet_edit: Option<WalletEdit>,
    wallet_notice: Option<&'static str>,
    inspection: Inspection,
    error: String,
}

impl Default for NodeApp {
    fn default() -> Self {
        Self {
            screen: Screen::Overview,
            setup_open: false,
            restart_target: None,
            removal: None,
            settings: Default::default(),
            network: Network::Regtest,
            directory: String::new(),
            folder_status: None,
            bind: "127.0.0.1:0".into(),
            advertise: String::new(),
            bootstrap: String::new(),
            known_bootstrap: Vec::new(),
            password: Zeroizing::new(String::new()),
            reveal_password: false,
            services: PublicServices {
                wallet_sync: true,
                mining: true,
            },
            open_peers: true,
            prune: false,
            prune_mib: "2048".into(),
            catalog: None,
            nodes: Sessions::default(),
            selected: None,
            close_when_stopped: false,
            notice: style::Notice::default(),
            connection_qr: None,
            wallet_input: String::new(),
            revoke: None,
            wallet_edit: None,
            wallet_notice: None,
            inspection: Inspection::default(),
            error: String::new(),
        }
    }
}

struct Connection {
    access: Option<WalletAccess>,
    listener: SocketAddr,
    peer: Peer,
    started: Instant,
    bootstrap_count: usize,
    prune: Option<PruneLimit>,
}

struct WalletEdit {
    index: usize,
    ids: std::collections::BTreeSet<Digest>,
    added: bool,
    worker: JoinHandle<RunResult<()>>,
}

#[derive(Clone, Default)]
struct Snapshot {
    connection: Option<Arc<Connection>>,
    status: Option<Arc<LocalStatus>>,
    status_at: Option<Instant>,
    bytes: Option<u64>,
    traffic: TrafficReport,
    save_error: Option<Arc<str>>,
}

impl Snapshot {
    fn apply_status(&mut self, status: Option<LocalStatus>, observed_at: Instant) {
        if let Some(status) = status {
            self.status = Some(Arc::new(status));
            self.status_at = Some(observed_at);
        }
    }

    fn status_stale(&self, now: Instant) -> bool {
        self.status_at
            .is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_secs(3))
    }
}

#[derive(Default)]
struct Sessions(Vec<NodeSession>);

impl Drop for Sessions {
    fn drop(&mut self) {
        for node in &self.0 {
            node.stop();
        }
    }
}

struct NodeSession {
    config: Launch,
    services: PublicServices,
    job: Option<Job>,
    snapshot: Arc<Snapshot>,
    error: Option<String>,
}

impl NodeSession {
    fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    fn phase(&self) -> Phase {
        match &self.job {
            Some(job) if job.stop.load(Ordering::Relaxed) => Phase::Stopping,
            _ if self.snapshot.connection.is_some() => Phase::Running,
            Some(_) => Phase::Starting,
            None => Phase::Stopped,
        }
    }

    fn poll(&mut self) -> bool {
        let Some(job) = &mut self.job else {
            return false;
        };
        if job.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Ok(view) = job.view.lock() {
                self.snapshot = Arc::clone(&view);
                if let Some(connection) = &self.snapshot.connection {
                    self.config.prune = connection.prune;
                }
            }
            if let Some(thread) = job.thread.take() {
                self.error = thread
                    .join()
                    .unwrap_or_else(|_| Err("Node worker stopped unexpectedly.".into()))
                    .err()
                    .or_else(|| self.snapshot.save_error.as_deref().map(str::to_owned));
            }
            self.job = None;
            self.snapshot = Arc::default();
            return true;
        }
        if let Ok(view) = job.view.try_lock() {
            if self.snapshot.save_error != view.save_error
                && let Some(error) = &view.save_error
            {
                self.error = Some(error.to_string());
            }
            self.snapshot = Arc::clone(&view);
            if let Some(connection) = &self.snapshot.connection {
                self.config.prune = connection.prune;
            }
        }
        false
    }
}

struct Job {
    stop: Arc<AtomicBool>,
    view: Arc<Mutex<Arc<Snapshot>>>,
    inspect: SyncSender<InspectionRequest>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

type InspectionResult = Result<BlockInspection, String>;

struct InspectionRequest {
    query: BlockQuery,
    result: SyncSender<InspectionResult>,
}

#[derive(Default)]
struct Inspection {
    input: String,
    waiting: Option<Receiver<InspectionResult>>,
    result: Option<InspectionResult>,
    page: usize,
}

impl Inspection {
    fn query(input: &str) -> Result<BlockQuery, &'static str> {
        let input = input.trim();
        if input.len() == 128 {
            let mut id = [0; 64];
            hex::decode_to_slice(input, &mut id).map_err(|_| "Enter a hexadecimal block ID.")?;
            return Ok(BlockQuery::Id(id));
        }
        if input.is_empty() || !input.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("Enter a block height or a complete 128-character block ID.");
        }
        input
            .parse::<u32>()
            .map(BlockQuery::Height)
            .map_err(|_| "Block height is out of range.")
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl NodeApp {
    fn open(catalog: ProfileCatalog) -> Self {
        let mut app = Self::default();
        match catalog.load() {
            Ok(profiles) => {
                app.nodes.0 = profiles
                    .into_iter()
                    .map(|profile| NodeSession {
                        config: profile.launch,
                        services: profile.services,
                        job: None,
                        snapshot: Arc::default(),
                        error: None,
                    })
                    .collect();
                if !app.nodes.0.is_empty() {
                    app.select(0);
                }
            }
            Err(error) => app.error = format!("Could not read saved node profiles: {error}"),
        }
        app.catalog = Some(catalog);
        app
    }

    fn launch_config(&self) -> RunResult<Launch> {
        if self.directory.trim().is_empty() {
            return Err("Choose a node profile folder.".into());
        }
        if self.password.len() < 12 {
            return Err("Enter the node identity password (at least 12 bytes).".into());
        }
        if self.bootstrap.len() > 8192 {
            return Err("Bootstrap addresses must fit within 8 KiB.".into());
        }
        let bootstrap = self
            .bootstrap
            .split_whitespace()
            .map(|input| {
                bootstrap::candidate(self.network, input, &self.known_bootstrap).map_err(|error| {
                    if error.to_string() == "connection-identity-network" {
                        "A bootstrap node belongs to a different network.".into()
                    } else {
                        error
                    }
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if bootstrap.len() > 16 {
            return Err("Add up to 16 bootstrap nodes.".into());
        }
        Ok(Launch {
            network: self.network,
            directory: PathBuf::from(&self.directory),
            bind: self
                .bind
                .trim()
                .parse()
                .map_err(|_| "Enter a valid listen IP address and port.")?,
            advertise: if self.advertise.trim().is_empty() {
                None
            } else {
                Some(
                    self.advertise
                        .trim()
                        .parse()
                        .map_err(|_| "Enter a valid advertised IP address and port.")?,
                )
            },
            bootstrap,
            wallet_ids: Default::default(),
            open_peers: self.open_peers,
            prune: if self.prune {
                Some(PruneLimit::from_mib(
                    self.prune_mib
                        .trim()
                        .parse()
                        .map_err(|_| "Enter a whole number of MiB for the retained block limit.")?,
                )?)
            } else {
                None
            },
        })
    }

    fn check_folder(&mut self) {
        self.folder_status = (!self.directory.trim().is_empty()).then(|| {
            let path = std::path::Path::new(&self.directory);
            let create = Self::new_profile(path).map_err(|error| error.to_string())?;
            if create
                && self
                    .nodes
                    .0
                    .iter()
                    .any(|node| node.config.directory == path)
            {
                return Err(
                    "Saved node files are missing. Restore the folder or remove the saved profile."
                        .into(),
                );
            }
            Ok(create)
        });
    }

    fn new_profile(directory: &std::path::Path) -> RunResult<bool> {
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(error.into()),
        };
        let mut empty = true;
        for entry in entries {
            let entry = entry?;
            if entry.file_name() != "wallet-access.lock" || !entry.file_type()?.is_file() {
                empty = false;
                break;
            }
        }
        if empty {
            return Ok(true);
        }
        if ["chain.redb", "node.idn"].iter().all(|file| {
            std::fs::symlink_metadata(directory.join(file)).is_ok_and(|meta| meta.is_file())
        }) {
            return Ok(false);
        }
        Err(
            "Choose an empty folder or an existing node folder with both chain.redb and node.idn."
                .into(),
        )
    }

    fn start(&mut self) -> RunResult<()> {
        if self.wallet_edit.is_some() {
            return Err("Wait for wallet permissions to finish saving.".into());
        }
        if self.close_when_stopped {
            return Err("Wait for the application to finish shutting down.".into());
        }
        let mut config = self.launch_config()?;
        let absolute = std::path::absolute(&config.directory)?;
        let canonical = absolute.canonicalize();
        config.directory = canonical.unwrap_or(absolute);
        let existing = self.nodes.0.iter().position(|node| {
            node.config.directory == config.directory
                || node
                    .config
                    .directory
                    .canonicalize()
                    .is_ok_and(|path| path == config.directory)
        });
        if existing.is_some_and(|index| self.nodes.0[index].job.is_some()) {
            return Err("This profile already has a node session.".into());
        }
        if self.restart_target.is_some() && self.restart_target != existing {
            return Err("Choose Add node to start a different profile.".into());
        }
        if self.restart_target.is_none()
            && let Some(index) = existing
        {
            self.select(index);
            self.prepare_restart(index);
            return Err("Review the saved permissions and enter the password to restart.".into());
        }
        if let Some(index) = existing {
            let saved = &self.nodes.0[index].config;
            if config.network != saved.network {
                return Err("This node folder belongs to a different network.".into());
            }
            config.wallet_ids.clone_from(&saved.wallet_ids);
        }
        let create = Self::new_profile(&config.directory).inspect_err(|error| {
            self.folder_status = Some(Err(error.to_string()));
        })?;
        if create && existing.is_some() {
            let error =
                "The saved node files are missing. Restore the folder or remove the saved profile.";
            self.folder_status = Some(Err(error.into()));
            return Err(error.into());
        }
        if self
            .folder_status
            .as_ref()
            .is_some_and(|status| status.as_ref().ok() != Some(&create))
        {
            self.folder_status = Some(Ok(create));
            return Err("The folder changed. Review its status before starting.".into());
        }
        let worker_config = config.clone();
        let bootstrap_count = config.bootstrap.len();
        let password = std::mem::take(&mut self.password);
        self.reveal_password = false;
        let services = self.services;
        let catalog = self.catalog.clone();
        let mut profile = LocalProfile {
            launch: config.clone(),
            services,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let view = Arc::new(Mutex::new(Arc::default()));
        let signal = Arc::clone(&stop);
        let state = Arc::clone(&view);
        let (inspect, inspect_requests) = mpsc::sync_channel::<InspectionRequest>(1);
        let thread = thread::Builder::new()
            .name("cairn-node-desktop".into())
            .spawn(move || {
                let run = || -> RunResult<()> {
                    let _lease = if let Some(catalog) = &catalog {
                        if create {
                            std::fs::create_dir_all(&worker_config.directory)?;
                        }
                        Some(catalog.lock_profile(&worker_config, existing.is_some())?)
                    } else {
                        None
                    };
                    let mut node = RunningNode::start_with_services(
                        worker_config,
                        password.as_bytes(),
                        create,
                        services,
                    )?;
                    drop(password);
                    let archive = node.directory().join("chain.redb");
                    let connection = Arc::new(Connection {
                        access: Some(node.wallet_access()),
                        listener: node.listen(),
                        peer: node.advertised_peer(),
                        started: Instant::now(),
                        bootstrap_count,
                        prune: node.prune_limit(),
                    });
                    let mut traffic = Sampler::default();
                    profile.launch.prune = connection.prune;
                    let save_error = catalog
                        .and_then(|catalog| catalog.remember(profile).err())
                        .map(|error| Arc::from(format!("Could not save node profile: {error}")));
                    let mut snapshot = Snapshot {
                        connection: Some(connection),
                        save_error,
                        ..Snapshot::default()
                    };
                    loop {
                        snapshot.apply_status(node.local_status().ok(), Instant::now());
                        if let Ok(info) = std::fs::metadata(&archive) {
                            snapshot.bytes = Some(info.len());
                        }
                        snapshot.traffic.clone_from(traffic.sample(node.traffic()));
                        if let Ok(mut view) = state.lock() {
                            *view = Arc::new(snapshot.clone());
                        }
                        if signal.load(Ordering::Relaxed) || !node.running() {
                            break;
                        }
                        for _ in 0..5 {
                            if signal.load(Ordering::Relaxed) {
                                break;
                            }
                            if let Ok(request) =
                                inspect_requests.recv_timeout(Duration::from_millis(100))
                            {
                                let result = node
                                    .inspect_block(request.query)
                                    .map_err(|error| error.to_string());
                                let _ = request.result.send(result);
                            }
                        }
                    }
                    node.stop()
                };
                run().map_err(|error| error.to_string())
            })?;
        let session = NodeSession {
            config,
            services,
            job: Some(Job {
                stop,
                view,
                inspect,
                thread: Some(thread),
            }),
            snapshot: Arc::default(),
            error: None,
        };
        let index = if let Some(index) = existing {
            self.nodes.0[index] = session;
            index
        } else {
            self.nodes.0.push(session);
            self.nodes.0.len() - 1
        };
        self.select(index);
        Ok(())
    }

    fn selected_node(&self) -> Option<&NodeSession> {
        self.selected.and_then(|index| self.nodes.0.get(index))
    }

    fn select(&mut self, index: usize) {
        self.close_setup();
        self.wallet_input.clear();
        self.revoke = None;
        self.wallet_notice = None;
        self.inspection = Inspection::default();
        self.selected = Some(index);
        self.connection_qr = None;
    }

    fn confirm_removal(&mut self) {
        let Some(Removal::Confirm(index)) = self.removal.take() else {
            return;
        };
        if self.wallet_edit.is_some() || self.close_when_stopped || self.catalog.is_none() {
            self.error = "Wait for the current operation or reopen Cairn Node.".into();
            return;
        }
        self.nodes.0[index].stop();
        self.removal = Some(Removal::Stopping(index));
        self.finish_removal();
    }

    fn finish_removal(&mut self) {
        match self.removal.take() {
            Some(Removal::Stopping(index)) => {
                let node = &self.nodes.0[index];
                if node.job.is_some() {
                    self.removal = Some(Removal::Stopping(index));
                    return;
                }
                let profile = LocalProfile {
                    launch: node.config.clone(),
                    services: node.services,
                };
                let Some(catalog) = self.catalog.clone() else {
                    self.error = "Node profile storage is unavailable.".into();
                    return;
                };
                match thread::Builder::new()
                    .name("remove-node".into())
                    .spawn(move || catalog.remove(&profile))
                {
                    Ok(worker) => self.removal = Some(Removal::Saving(index, worker)),
                    Err(error) => self.error = format!("Could not remove node: {error}"),
                }
            }
            Some(Removal::Saving(index, worker)) if worker.is_finished() => {
                match worker
                    .join()
                    .unwrap_or_else(|_| Err("Profile worker stopped unexpectedly.".into()))
                {
                    Ok(()) => {
                        self.nodes.0.remove(index);
                        if self.nodes.0.is_empty() {
                            self.selected = None;
                            self.close_setup();
                            self.inspection = Inspection::default();
                            self.connection_qr = None;
                            self.wallet_input.clear();
                            self.revoke = None;
                        } else {
                            let selected = self.selected.unwrap_or(index);
                            self.select(if selected > index {
                                selected - 1
                            } else {
                                selected.min(self.nodes.0.len() - 1)
                            });
                        }
                        self.wallet_notice = Some("Node removed. Its files remain on disk.");
                    }
                    Err(error) => self.error = format!("Could not remove node: {error}"),
                }
            }
            other => self.removal = other,
        }
    }

    fn change_wallet_access(&mut self, remove: Option<Digest>) -> RunResult<()> {
        self.wallet_notice = None;
        if self.wallet_edit.is_some() || self.close_when_stopped {
            return Err("Wait for the current operation to finish.".into());
        }
        let index = self.selected.ok_or("Select a node first.")?;
        let node = &self.nodes.0[index];
        if !matches!(node.phase(), Phase::Running | Phase::Stopped) {
            return Err("Wait until the node has started or stopped.".into());
        }
        let catalog = self
            .catalog
            .clone()
            .ok_or("Node profile storage is unavailable.")?;
        let profile = node.config.clone();
        let access = node
            .snapshot
            .connection
            .as_ref()
            .and_then(|connection| connection.access.clone());
        let mut ids = profile.wallet_ids.clone();
        if let Some(id) = remove {
            if !ids.remove(&id) {
                return Err("That identity is no longer authorized.".into());
            }
        } else {
            if !ids.insert(wallet_identity(&self.wallet_input)?) {
                return Err("This wallet identity is already authorized.".into());
            }
            if ids.len() > cairn::operator::MAX_WALLET_IDS {
                return Err("This node already has 256 authorized wallet identities.".into());
            }
        }
        let updated = ids.clone();
        let worker = thread::Builder::new()
            .name("cairn-wallet-access".into())
            .spawn(move || catalog.update_wallets(&profile, &updated, access.as_ref()))?;
        self.wallet_edit = Some(WalletEdit {
            index,
            ids,
            added: remove.is_none(),
            worker,
        });
        self.error.clear();
        Ok(())
    }

    fn finish_wallet_edit(&mut self) {
        if !self
            .wallet_edit
            .as_ref()
            .is_some_and(|edit| edit.worker.is_finished())
        {
            return;
        }
        let Some(edit) = self.wallet_edit.take() else {
            return;
        };
        match edit
            .worker
            .join()
            .unwrap_or_else(|_| Err("Wallet permission worker stopped unexpectedly.".into()))
        {
            Ok(()) => {
                self.nodes.0[edit.index].config.wallet_ids = edit.ids;
                if self.selected == Some(edit.index) {
                    self.wallet_input.clear();
                    self.wallet_notice = Some(if edit.added {
                        "Wallet authorized."
                    } else {
                        "Wallet access revoked."
                    });
                }
            }
            Err(error) => self.error = format!("Could not save wallet permissions: {error}"),
        }
    }

    fn inspect(&mut self, query: BlockQuery) {
        let (result, waiting) = mpsc::sync_channel(1);
        let request = InspectionRequest { query, result };
        let submitted = self
            .selected_node()
            .filter(|node| node.phase() == Phase::Running)
            .and_then(|node| node.job.as_ref())
            .is_some_and(|job| job.inspect.try_send(request).is_ok());
        self.inspection.page = 0;
        self.inspection.waiting = submitted.then_some(waiting);
        self.inspection.result =
            (!submitted).then(|| Err("The selected node cannot inspect blocks right now.".into()));
    }

    fn close_setup(&mut self) {
        self.folder_status = None;
        self.setup_open = false;
        self.restart_target = None;
        self.password.clear();
        self.reveal_password = false;
    }

    fn add_node(&mut self) {
        let defaults = Self::default();
        self.close_setup();
        self.directory.clear();
        self.bootstrap.clear();
        self.known_bootstrap.clear();
        self.advertise.clear();
        self.bind = defaults.bind;
        self.network = defaults.network;
        self.prune = false;
        self.prune_mib = defaults.prune_mib;
        self.services = defaults.services;
        self.open_peers = defaults.open_peers;
        self.setup_open = true;
    }

    fn prepare_restart(&mut self, index: usize) {
        self.setup_open = true;
        self.restart_target = Some(index);
        let node = &self.nodes.0[index];
        self.network = node.config.network;
        self.directory = node.config.directory.to_string_lossy().into_owned();
        self.bind = node.config.bind.to_string();
        self.advertise = node
            .config
            .advertise
            .map_or_else(String::new, |endpoint| endpoint.to_string());
        self.bootstrap = node
            .config
            .bootstrap
            .iter()
            .map(|peer| peer.endpoint.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        self.known_bootstrap.clone_from(&node.config.bootstrap);
        self.open_peers = node.config.open_peers;
        self.prune = node.config.prune.is_some();
        self.prune_mib = node.config.prune.map_or(2048, PruneLimit::mib).to_string();
        self.services = node.services;
        self.password = Zeroizing::default();
        self.reveal_password = false;
        self.error.clear();
        self.check_folder();
    }

    fn stop(&self) {
        if let Some(node) = self.selected_node() {
            node.stop();
        }
    }

    fn phase(&self) -> Phase {
        self.selected_node()
            .map_or(Phase::Stopped, NodeSession::phase)
    }

    fn collect_worker(&mut self, ctx: &egui::Context) {
        self.finish_wallet_edit();
        let count = self
            .nodes
            .0
            .iter()
            .filter(|node| node.job.is_some())
            .count();
        let active = count > 0 || self.wallet_edit.is_some() || self.removal.is_some();
        if self.settings.should_stop(
            ctx,
            active,
            self.close_when_stopped,
            &format!(
                "Cairn will stop {count} node session(s) and wait for storage operations to finish."
            ),
        ) {
            self.close_when_stopped = true;
            for node in &self.nodes.0 {
                node.stop();
            }
        }
        for (index, node) in self.nodes.0.iter_mut().enumerate() {
            let stopped = node.poll();
            if stopped && let Some(error) = node.error.take() {
                if matches!(self.removal, Some(Removal::Stopping(target)) if target == index) {
                    self.removal = None;
                }
                self.error = error;
            }
            if stopped && self.selected == Some(index) {
                self.connection_qr = None;
                self.inspection = Inspection::default();
            }
        }
        self.finish_removal();
        if let Some(waiting) = &self.inspection.waiting {
            let result = match waiting.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => {
                    Some(Err("The node stopped before completing the lookup.".into()))
                }
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.inspection.result = Some(result);
                self.inspection.waiting = None;
            }
        }
        if self.removal.is_some()
            || self.wallet_edit.is_some()
            || self.nodes.0.iter().any(|node| node.job.is_some())
        {
            let busy = self.removal.is_some()
                || self.close_when_stopped
                || self.wallet_edit.is_some()
                || self.inspection.waiting.is_some()
                || self
                    .nodes
                    .0
                    .iter()
                    .any(|node| matches!(node.phase(), Phase::Starting | Phase::Stopping));
            ctx.request_repaint_after(self.settings.refresh(busy));
        } else if self.close_when_stopped {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for NodeApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.collect_worker(ui.ctx());
        view::show(self, ui);
    }
}

fn options() -> eframe::NativeOptions {
    let mut options = operator_shell::options(include_bytes!("../assets/cairn-node.png"));
    options.viewport = options
        .viewport
        .with_inner_size([980.0, 690.0])
        .with_min_inner_size([450.0, 510.0]);
    options
}

fn main() -> eframe::Result<()> {
    #[cfg(feature = "visual-fixtures")]
    if let Some(result) = fixture::run() {
        return result;
    }
    eframe::run_native(
        "CAIRN Node",
        options(),
        Box::new(|cc| {
            style::fonts(&cc.egui_ctx);
            let app = profile_root().map_or_else(
                || NodeApp {
                    error: "The local application data folder is unavailable. Node profiles cannot be saved.".into(),
                    ..NodeApp::default()
                },
                |root| {
                    let mut app = NodeApp::open(ProfileCatalog::new(root.join("node-profiles-v2.json")));
                    app.settings = cairn_wallet_desktop::operator_settings::Settings::load(&root);
                    app.settings.apply(&cc.egui_ctx);
                    app
                },
            );
            Ok(Box::new(app))
        }),
    )
}

fn profile_root() -> Option<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    root.filter(|path| path.is_absolute())
        .map(|path| path.join("Cairn"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn block_lookup_accepts_canonical_input_and_rejects_overflow() {
        assert!(matches!(
            Inspection::query(" 4294967295 "),
            Ok(BlockQuery::Height(u32::MAX))
        ));
        assert!(
            matches!(Inspection::query(&"1f".repeat(64)), Ok(BlockQuery::Id(id)) if id == [31; 64])
        );
        for invalid in [
            "4294967296",
            "-1",
            "+1",
            "1e3",
            "",
            "00:01",
            &"Z".repeat(128),
        ] {
            assert!(Inspection::query(invalid).is_err());
        }
    }

    #[test]
    fn start_distinguishes_new_complete_and_partial_folders() -> RunResult<()> {
        let dir = std::env::temp_dir().join(format!("cairn-setup-{}", std::process::id()));
        assert!(NodeApp::new_profile(&dir)?);
        std::fs::create_dir(&dir)?;
        let result = (|| -> RunResult<()> {
            let mut app = NodeApp {
                directory: dir.display().to_string(),
                password: Zeroizing::new("isolated test password".into()),
                ..Default::default()
            };
            app.check_folder();
            assert_eq!(app.folder_status, Some(Ok(true)));
            std::fs::write(dir.join("chain.redb"), b"partial")?;
            assert!(NodeApp::new_profile(&dir).is_err());
            std::fs::write(dir.join("node.idn"), b"identity")?;
            assert!(app.start().is_err());
            assert!(app.nodes.0.is_empty());
            assert_eq!(app.folder_status, Some(Ok(false)));
            std::fs::remove_file(dir.join("chain.redb"))?;
            assert!(NodeApp::new_profile(&dir).is_err());
            Ok(())
        })();
        std::fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn two_profiles_run_and_stop_independently() -> RunResult<()> {
        use cairn::{
            node::Client,
            transport::{Identity, Service},
        };
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("cairn-node-ui-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let result = (|| -> RunResult<()> {
            let catalog = ProfileCatalog::new(dir.join("profiles.json"));
            let mut app = NodeApp::open(catalog.clone());
            for (name, network) in [("first", Network::Regtest), ("second", Network::Testnet)] {
                app.directory = dir
                    .join(name)
                    .into_os_string()
                    .into_string()
                    .map_err(|_| "test directory must be Unicode")?;
                app.network = network;
                app.password = Zeroizing::new("isolated test password".into());
                app.start()?;
            }
            app.password = Zeroizing::new("isolated test password".into());
            assert!(app.start().is_err());
            let poll_until = |app: &mut NodeApp, ready: fn(&[NodeSession]) -> bool| {
                let until = Instant::now() + Duration::from_secs(90);
                loop {
                    for node in &mut app.nodes.0 {
                        node.poll();
                        assert!(node.error.is_none(), "{:?}", node.error);
                    }
                    if ready(&app.nodes.0) {
                        break;
                    }
                    assert!(Instant::now() < until, "node lifecycle timed out");
                    thread::sleep(Duration::from_millis(25));
                }
            };
            poll_until(&mut app, |nodes| {
                nodes.iter().all(|node| node.phase() == Phase::Running)
            });
            let first = app.nodes.0[0]
                .snapshot
                .connection
                .as_ref()
                .unwrap()
                .listener;
            let second = app.nodes.0[1]
                .snapshot
                .connection
                .as_ref()
                .unwrap()
                .listener;
            assert_ne!(first, second);
            app.removal = Some(Removal::Confirm(1));
            app.removal = None;
            assert_eq!(app.nodes.0[1].phase(), Phase::Running);
            let wallet = Identity::generate(Network::Regtest)?;
            let other = Identity::generate(Network::Regtest)?;
            let peer = app.nodes.0[0].snapshot.connection.as_ref().unwrap().peer;
            let connect = |peer| Client::connect(peer, &wallet, Service::Wallet);
            assert!(connect(peer).is_err());
            let wait_for_edit = |app: &mut NodeApp| {
                let deadline = Instant::now() + Duration::from_secs(10);
                while app.wallet_edit.is_some() {
                    app.finish_wallet_edit();
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(10));
                }
                assert!(app.error.is_empty(), "{}", app.error);
            };
            app.select(0);
            for invalid in ["", "invalid", &"0".repeat(128), &"ff".repeat(65)] {
                app.wallet_input = invalid.into();
                assert!(app.change_wallet_access(None).is_err());
            }
            app.wallet_input = hex::encode_upper(wallet.id());
            app.change_wallet_access(None)?;
            wait_for_edit(&mut app);
            app.wallet_input = hex::encode(wallet.id());
            assert!(app.change_wallet_access(None).is_err());
            connect(peer)?.status()?;
            assert!(Client::connect(peer, &other, Service::Wallet).is_err());
            assert!(app.nodes.0[1].config.wallet_ids.is_empty());
            let mut stale = NodeApp::open(catalog.clone());
            let stale_index = stale
                .nodes
                .0
                .iter()
                .position(|node| node.config.network == Network::Regtest)
                .unwrap();
            stale.select(stale_index);
            stale.change_wallet_access(Some(wallet.id()))?;
            stale
                .wallet_edit
                .take()
                .unwrap()
                .worker
                .join()
                .unwrap()
                .expect_err("a second window cannot edit a running profile");
            app.nodes.0[0].stop();
            poll_until(&mut app, |nodes| nodes[0].phase() == Phase::Stopped);
            assert_eq!(app.nodes.0[1].phase(), Phase::Running);
            app.nodes.0[1].stop();
            poll_until(&mut app, |nodes| nodes[1].phase() == Phase::Stopped);
            let mut reopened = NodeApp::open(catalog.clone());
            assert_eq!(reopened.nodes.0.len(), 2);
            assert!(
                reopened
                    .nodes
                    .0
                    .iter()
                    .all(|node| node.phase() == Phase::Stopped)
            );
            let first = dir.join("first").canonicalize()?;
            let second = dir.join("second").canonicalize()?;
            assert!(reopened.nodes.0.iter().any(|node| {
                node.config.directory == first && node.config.network == Network::Regtest
            }));
            let second_index = reopened
                .nodes
                .0
                .iter()
                .position(|node| {
                    node.config.directory == second && node.config.network == Network::Testnet
                })
                .expect("the Testnet profile and canonical path survived");
            // The two start workers may complete in either order. Once written, the
            // catalog must restore the same order on repeated reads.
            assert!(
                reopened
                    .nodes
                    .0
                    .iter()
                    .map(|node| &node.config.directory)
                    .eq(NodeApp::open(catalog.clone())
                        .nodes
                        .0
                        .iter()
                        .map(|node| &node.config.directory))
            );
            reopened.prepare_restart(second_index);
            assert!(reopened.password.is_empty());
            assert_eq!(reopened.network, Network::Testnet);
            let first_index = 1 - second_index;
            assert_eq!(
                reopened.nodes.0[first_index].config.wallet_ids,
                BTreeSet::from([wallet.id()])
            );
            let restart = |app: &mut NodeApp| -> RunResult<Peer> {
                app.prepare_restart(first_index);
                app.password = Zeroizing::new("isolated test password".into());
                app.start()?;
                poll_until(app, |nodes| {
                    nodes.iter().any(|node| node.phase() == Phase::Running)
                });
                Ok(app
                    .selected_node()
                    .unwrap()
                    .snapshot
                    .connection
                    .as_ref()
                    .unwrap()
                    .peer)
            };
            let peer = restart(&mut reopened)?;
            let mut client = connect(peer)?;
            client.status()?;
            let mut public = Client::connect_public(peer, Service::WalletSync)?;
            public.status()?;
            reopened.change_wallet_access(Some(wallet.id()))?;
            wait_for_edit(&mut reopened);
            assert!(client.status().is_err());
            assert!(connect(peer).is_err());
            public.status()?;
            reopened.stop();
            poll_until(&mut reopened, |nodes| {
                nodes.iter().all(|node| node.phase() == Phase::Stopped)
            });
            let mut reopened = NodeApp::open(catalog.clone());
            assert!(reopened.nodes.0[first_index].config.wallet_ids.is_empty());
            let peer = restart(&mut reopened)?;
            assert!(connect(peer).is_err());
            reopened.stop();
            poll_until(&mut reopened, |nodes| {
                nodes.iter().all(|node| node.phase() == Phase::Stopped)
            });
            reopened.wallet_input = hex::encode(other.id());
            reopened.change_wallet_access(None)?;
            wait_for_edit(&mut reopened);
            assert_eq!(
                NodeApp::open(catalog.clone()).nodes.0[first_index]
                    .config
                    .wallet_ids,
                BTreeSet::from([other.id()])
            );
            let folder = reopened.nodes.0[first_index].config.directory.clone();
            let identity = std::fs::read(folder.join("node.idn"))?;
            let peer = restart(&mut reopened)?;
            reopened.removal = Some(Removal::Confirm(first_index));
            reopened.confirm_removal();
            assert_eq!(reopened.nodes.0[first_index].phase(), Phase::Stopping);
            let ctx = egui::Context::default();
            let until = Instant::now() + Duration::from_secs(90);
            while reopened.removal.is_some() {
                reopened.collect_worker(&ctx);
                assert!(Instant::now() < until, "node removal timed out");
                thread::sleep(Duration::from_millis(20));
            }
            assert!(reopened.error.is_empty(), "{}", reopened.error);
            assert_eq!(reopened.nodes.0.len(), 1);
            assert_eq!(reopened.selected, Some(0));
            assert_eq!(reopened.nodes.0[0].config.network, Network::Testnet);
            assert_eq!(NodeApp::open(catalog.clone()).nodes.0.len(), 1);
            assert_eq!(std::fs::read(folder.join("node.idn"))?, identity);
            assert!(folder.join("chain.redb").is_file());
            assert!(Client::connect_public(peer, Service::WalletSync).is_err());
            reopened.removal = Some(Removal::Confirm(0));
            reopened.confirm_removal();
            while reopened.removal.is_some() {
                reopened.collect_worker(&ctx);
                assert!(Instant::now() < until, "stopped removal timed out");
                thread::sleep(Duration::from_millis(20));
            }
            assert!(reopened.nodes.0.is_empty() && reopened.selected.is_none());
            assert!(catalog.load()?.is_empty());
            assert!(
                !std::fs::read_to_string(dir.join("profiles.json"))?
                    .contains("isolated test password")
            );
            Ok(())
        })();
        std::fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn a_busy_chain_preserves_the_last_successful_status_and_its_age() {
        let now = Instant::now();
        let mut fixture = fixture::example(Screen::Overview, egui::ThemePreference::Light);
        let snapshot = Arc::make_mut(&mut fixture.nodes.0[0].snapshot);
        let read = snapshot.status.as_deref().cloned();
        snapshot.apply_status(read, now);
        let old = snapshot.status.clone().unwrap();
        snapshot.apply_status(None, now + Duration::from_secs(1));
        assert!(Arc::ptr_eq(snapshot.status.as_ref().unwrap(), &old));
        assert_eq!(snapshot.status_at, Some(now));
        assert!(!snapshot.status_stale(now + Duration::from_secs(1)));
        assert!(snapshot.status_stale(now + Duration::from_secs(3)));
    }

    #[test]
    fn block_inspection_keeps_identifiers_collapsed_until_requested() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut app = fixture::example(Screen::Blockchain, egui::ThemePreference::Dark);
        let output = cairn_wallet_desktop::headless_frame(&ctx, egui::RawInput::default(), |ui| {
            view::show(&mut app, ui)
        });
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Active at lookup"));
        assert!(labels.contains(&"Parent, witness root and target"));
        assert!(!labels.contains(&"Witness root"));
    }

    #[test]
    fn overview_marks_stale_counts_and_separates_distinct_peers_from_sessions() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut app = fixture::example(Screen::Overview, egui::ThemePreference::Dark);
        Arc::make_mut(&mut app.nodes.0[0].snapshot).status_at =
            Some(Instant::now() - Duration::from_secs(5));
        let output = cairn_wallet_desktop::headless_frame(&ctx, egui::RawInput::default(), |ui| {
            view::show(&mut app, ui)
        });
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert!(
            labels
                .iter()
                .any(|s| s.contains("Last known") && s.contains("Peers 3"))
        );
        assert!(labels.contains(&"Peer sessions"));
        assert!(labels.contains(&"4"));
        assert_eq!(
            labels.iter().filter(|text| **text == "Stop node").count(),
            1
        );
    }

    #[test]
    fn node_cards_fit_two_across_or_stack_without_losing_telemetry() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        for appearance in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            ctx.set_theme(appearance);
            for width in [450., 980.] {
                let mut app = fixture::example(Screen::Overview, appearance);
                app.select(1);
                app.nodes.0[0].config.directory =
                    PathBuf::from("A long node profile name that must leave room for both actions");
                let snapshot = Arc::make_mut(&mut app.nodes.0[0].snapshot);
                let current = snapshot.connection.as_ref().unwrap();
                snapshot.connection = Some(Arc::new(Connection {
                    access: None,
                    listener: current.listener,
                    peer: Peer {
                        endpoint: "[2001:db8:1234:5678:9abc:def0:1234:5678]:49371"
                            .parse()
                            .unwrap(),
                        ..current.peer
                    },
                    started: current.started,
                    bootstrap_count: current.bootstrap_count,
                    prune: current.prune,
                }));
                let output = cairn_wallet_desktop::headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 690.),
                        )),
                        ..Default::default()
                    },
                    |ui| view::show(&mut app, ui),
                );
                let cards: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Rect(card)
                            if card.corner_radius
                                == egui::CornerRadius::same(style::CARD_RADIUS) =>
                        {
                            Some(card.rect)
                        }
                        _ => None,
                    })
                    .collect();
                let (first, second) = (cards[0], cards[1]);
                assert!(first.right() <= width - 15. && second.right() <= width - 15.);
                assert!(
                    first.height() <= 124. && second.height() <= 104.,
                    "cards too tall at {width}: {first:?}, {second:?}"
                );
                if width > 900. {
                    assert!(
                        (first.top() - second.top()).abs() <= 1.
                            && second.left() >= first.right() + 6.
                    );
                } else {
                    assert!(
                        (first.left() - second.left()).abs() <= 1.
                            && second.top() >= first.bottom() + 6.
                    );
                }
                let labels: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(label) => Some(label.galley.job.text.as_str()),
                        _ => None,
                    })
                    .collect();
                let rate = format!("{}/s", cairn::traffic::format_bytes(184_200));
                assert!(labels.contains(&rate.as_str()));
                let positions: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text().ends_with("B/s") => {
                            Some(text.galley.rect.translate(text.pos.to_vec2()))
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(positions.len(), 2);
                assert!(positions[0].right() < positions[1].left());
                assert!(labels.contains(&"Advertised"));
                assert!(
                    labels
                        .iter()
                        .any(|label| label.contains("Height 184") && label.contains("Pending 7"))
                );
            }
        }
    }

    #[test]
    fn new_setup_enables_all_public_roles_on_the_loopback_listener() {
        let app = NodeApp {
            directory: "regtest".into(),
            password: Zeroizing::new("disposable-password".into()),
            ..Default::default()
        };
        let config = app.launch_config().unwrap();
        assert!(config.bind.ip().is_loopback());
        assert_eq!(config.network, Network::Regtest);
        assert!(config.open_peers);
        assert_eq!(config.prune, None);
        assert!(app.services.wallet_sync);
        assert!(app.services.mining);
    }

    #[test]
    fn switching_nodes_clears_setup_and_keeps_permissions_local() {
        let mut app = fixture::example(Screen::Network, egui::ThemePreference::Dark);
        app.prepare_restart(0);
        app.password = Zeroizing::new("temporary test password".into());
        app.select(1);
        assert!(app.password.is_empty());
        assert!(!app.setup_open);
        assert!(!app.selected_node().unwrap().services.mining);
        app.prepare_restart(1);
        assert!(!app.services.mining);
        app.add_node();
        assert!(app.services.mining);
        assert!(app.directory.is_empty());
        assert!(app.restart_target.is_none());
        assert!(!app.selected_node().unwrap().services.mining);
    }

    #[test]
    fn reopening_a_saved_node_restores_its_disabled_public_roles() {
        let mut app = fixture::example(Screen::Overview, egui::ThemePreference::Dark);
        let saved = &mut app.nodes.0[0];
        saved.config.open_peers = false;
        saved.services = PublicServices::default();
        app.prepare_restart(0);
        assert!(!app.open_peers);
        assert!(!app.services.wallet_sync);
        assert!(!app.services.mining);
    }

    #[test]
    fn pruning_setup_validates_the_limit_and_restores_the_selected_profile() {
        let mut app = fixture::example(Screen::Overview, egui::ThemePreference::Dark);
        app.nodes.0[0].config.prune = Some(PruneLimit::from_mib(512).unwrap());
        app.prepare_restart(0);
        assert!(app.prune);
        assert_eq!(app.prune_mib, "512");
        app.password = Zeroizing::new("disposable-password".into());
        assert_eq!(app.launch_config().unwrap().prune.unwrap().mib(), 512);
        app.prune_mib = "0".into();
        assert!(app.launch_config().is_err());
        app.prune = false;
        assert_eq!(app.launch_config().unwrap().prune, None);
    }

    #[test]
    fn setup_rejects_cross_network_bootstrap_and_malformed_addresses() {
        let mut app = NodeApp {
            directory: "regtest".into(),
            password: Zeroizing::new("disposable-password".into()),
            bootstrap: cairn::node::invitation(Peer {
                network: Network::Testnet,
                endpoint: "[::1]:49371".parse().unwrap(),
                id: [1; 64],
            }),
            ..Default::default()
        };
        assert!(
            app.launch_config()
                .err()
                .unwrap()
                .to_string()
                .contains("different network")
        );
        app.bootstrap.clear();
        app.bind = "::".into();
        assert!(
            app.launch_config()
                .err()
                .unwrap()
                .to_string()
                .contains("listen IP")
        );
    }

    #[test]
    fn public_node_keeps_authorizations_out_of_the_way() {
        let ctx = egui::Context::default();
        let mut app = fixture::example(Screen::Network, egui::ThemePreference::Light);
        for has_ids in [true, false] {
            if !has_ids {
                app.nodes.0[0].config.wallet_ids.clear();
            }
            let output =
                cairn_wallet_desktop::headless_frame(&ctx, egui::RawInput::default(), |ui| {
                    view::show(&mut app, ui)
                });
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                labels.iter().filter(|text| **text == "Stop node").count(),
                1
            );
            assert_eq!(
                labels
                    .iter()
                    .any(|text| text.starts_with("Private wallet access")),
                has_ids
            );
            assert!(!labels.contains(&"Authorize wallet"));
        }
    }

    #[test]
    fn node_setup_stays_on_the_current_screen() {
        for screen in [Screen::Overview, Screen::Network] {
            let mut app = fixture::example(screen, egui::ThemePreference::Dark);
            app.add_node();
            assert!(app.setup_open && app.screen == screen);
            assert!(app.folder_status.is_none());
            app.close_setup();
            app.prepare_restart(0);
            assert!(app.setup_open && app.screen == screen);
            assert!(app.folder_status.is_some());
        }
    }

    #[test]
    fn every_destination_fits_window_gutters_in_both_themes() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        for appearance in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            ctx.set_theme(appearance);
            for screen in [
                Screen::Overview,
                Screen::Network,
                Screen::Blockchain,
                Screen::Settings,
            ] {
                for width in [450., 980.] {
                    let mut app = fixture::example(screen, appearance);
                    if screen == Screen::Network {
                        app.nodes.0[0].services.wallet_sync = false;
                    }
                    let output = cairn_wallet_desktop::headless_frame(
                        &ctx,
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 690.),
                            )),
                            ..Default::default()
                        },
                        |ui| view::show(&mut app, ui),
                    );
                    let mut cards = 0;
                    let mut wallet_controls = 0;
                    for shape in output.shapes {
                        if let egui::Shape::Text(text) = &shape.shape
                            && matches!(
                                text.galley.job.text.as_str(),
                                "Authorize wallet" | "Revoke"
                            )
                        {
                            wallet_controls += 1;
                        }
                        if let egui::Shape::Text(text) = &shape.shape
                            && text.galley.job.text == "Running"
                        {
                            assert_eq!(
                                text.galley.rows.len(),
                                1,
                                "running status must fit at {width}"
                            );
                        }
                        if let egui::Shape::Rect(card) = shape.shape
                            && card.corner_radius == egui::CornerRadius::same(style::CARD_RADIUS)
                        {
                            cards += 1;
                            assert!(
                                card.rect.left() >= 15. && card.rect.right() <= width - 15.,
                                "{screen:?}: {:?} overflows the {width} point window",
                                card.rect,
                            );
                        }
                    }
                    assert!(cards >= 2, "{screen:?} did not paint its cards");
                    if screen == Screen::Network {
                        assert_eq!(wallet_controls, 2);
                    }
                }
            }
        }
    }
}
