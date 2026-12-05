#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]

#[allow(unsafe_code)]
mod backdrop;
#[cfg(feature = "visual-fixtures")]
mod fixture;
mod local_profiles;
mod presentation;
mod screens;
mod style;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    net::SocketAddr,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use cairn::{
    Network, RunResult, crypto, node,
    operator::{Launch, RunningNode},
    wallet_client::{Workspace, public_error},
};
use eframe::egui::{self, Color32, RichText};
use local_profiles::{LocalProfile, Profiles};
use presentation::{Overlay, Preferences};
use serde_json::{Value, json};
use style::{Icon, Theme, action, card, copy_value, heading, headline};
use zeroize::Zeroizing;

enum Job {
    Request(Value, Zeroizing<Vec<u8>>),
    Import(PathBuf, String, Zeroizing<Vec<u8>>),
    Backup(PathBuf, String, Zeroizing<Vec<u8>>),
    Start(Launch, String, bool, Zeroizing<Vec<u8>>),
    SaveLocal(PathBuf),
    RenameLocal(String, String),
    RemoveLocal(String),
    StopNode(Network),
    UseLocal(Network),
    Mine(String, u16, u32),
    StopMining(Network),
    WalletDirectory(Network, Option<PathBuf>),
    Refresh(Option<String>),
}

struct Reply {
    operation: String,
    result: RunResult<Value>,
}

fn backend(
    context: egui::Context,
    root: PathBuf,
    network: Network,
) -> (SyncSender<Job>, Receiver<Reply>, JoinHandle<()>) {
    let (send, jobs) = mpsc::sync_channel(2);
    let (replies, receive) = mpsc::sync_channel(2);
    let worker = thread::spawn(move || {
        let result = Workspace::open(&root, network.name());
        let mut app = match result {
            Ok(app) => app,
            Err(error) => {
                let _ = replies.send(Reply {
                    operation: "startup".into(),
                    result: Err(error),
                });
                context.request_repaint();
                return;
            }
        };
        let mut nodes = BTreeMap::new();
        let mut profiles = Profiles::load(&root);
        while let Ok(job) = jobs.recv() {
            let operation;
            let result = match job {
                Job::Request(request, password) => {
                    operation = request["op"].as_str().unwrap_or_default().to_owned();
                    app.execute(request, &password)
                }
                Job::Import(path, name, password) => {
                    operation = "restore-wallet".to_owned();
                    (|| {
                        let mut bytes = Vec::new();
                        File::open(path)?.take(129).read_to_end(&mut bytes)?;
                        app.execute(json!({"op":"restore-wallet","name":name,"envelope":STANDARD.encode(bytes)}),&password)
                    })()
                }
                Job::Backup(path, id, password) => {
                    operation = "backup".to_owned();
                    app.export_backup(&id, &path, &password).map(|()| json!({}))
                }
                Job::Start(mut config, name, existing, password) => {
                    operation = "start-node".to_owned();
                    (|| {
                        let network = config.network;
                        if nodes.contains_key(&network) {
                            return Err("stop-node-first".into());
                        }
                        let catalog = profiles.as_mut().map_err(|_| "local-node-catalog")?;
                        if !existing {
                            std::fs::create_dir_all(&config.directory)?;
                        }
                        config.directory = config.directory.canonicalize()?;
                        let saved = LocalProfile::from_launch(&config, &name)?;
                        let running = if existing {
                            RunningNode::start_existing(config, &password)?
                        } else {
                            RunningNode::start(config, &password)?
                        };
                        catalog.save(&root, saved)?;
                        let invitation = running.invitation();
                        nodes.insert(network, running);
                        Ok(json!({"invitation":invitation,"network":network.name(),"running":true}))
                    })()
                }
                Job::SaveLocal(directory) => {
                    operation = "save-local-profile".to_owned();
                    (|| {
                        let catalog = profiles.as_mut().map_err(|_| "local-node-catalog")?;
                        let directory = directory.canonicalize()?;
                        if catalog.find_directory(&directory).is_none() {
                            let profile = LocalProfile::existing(directory)?;
                            catalog.save(&root, profile)?;
                        }
                        Ok(json!({}))
                    })()
                }
                Job::RenameLocal(id, name) => {
                    operation = "rename-local-profile".to_owned();
                    (|| {
                        profiles
                            .as_mut()
                            .map_err(|_| "local-node-catalog")?
                            .rename(&root, &id, &name)?;
                        Ok(json!({}))
                    })()
                }
                Job::RemoveLocal(id) => {
                    operation = "remove-local-profile".to_owned();
                    (|| {
                        let catalog = profiles.as_mut().map_err(|_| "local-node-catalog")?;
                        let row = catalog.find(&id)?;
                        let network = Network::named(&row.network)?;
                        if nodes
                            .get(&network)
                            .is_some_and(|node| node.directory() == row.directory)
                        {
                            if network == app.network() {
                                app.detach_local();
                            }
                            if let Some(mut node) = nodes.remove(&network) {
                                node.stop()?;
                            }
                        }
                        catalog.remove(&root, &id)?;
                        Ok(json!({}))
                    })()
                }
                Job::StopNode(network) => {
                    operation = "stop-node".to_owned();
                    if network == app.network() {
                        app.detach_local();
                    }
                    nodes
                        .remove(&network)
                        .map_or(Ok(()), |mut node| node.stop())
                        .map(|()| json!({"running":false,"network":network.name()}))
                }
                Job::UseLocal(network) => {
                    operation = "use-local".to_owned();
                    (|| {
                        let node = nodes.get(&network).ok_or("node-stopped")?;
                        if app.network() == network {
                            node.attach(&mut app)?;
                            return app.execute(json!({"op":"workspace"}), &[]);
                        }
                        let mut target = Workspace::open(&root, network.name())?;
                        node.attach(&mut target)?;
                        let profile = target.execute(json!({"op":"workspace"}), &[])?;
                        app = target;
                        Ok(profile)
                    })()
                }
                Job::Mine(address, workers, memory) => {
                    operation = "start-mining".to_owned();
                    (|| {
                        let owner = crypto::decode_address(app.network(), &address)?;
                        nodes
                            .get_mut(&app.network())
                            .ok_or("node-stopped")?
                            .mine(owner, workers, memory)?;
                        Ok(json!({}))
                    })()
                }
                Job::StopMining(network) => {
                    operation = "stop-mining".to_owned();
                    nodes
                        .get_mut(&network)
                        .map_or(Ok(()), RunningNode::stop_mining)
                        .map(|()| json!({}))
                }
                Job::WalletDirectory(network, path) => {
                    operation = "wallet-directory".to_owned();
                    let request = match path {
                        Some(path) => json!({"op":"wallet-directory","path":path}),
                        None => json!({"op":"default-wallet-directory"}),
                    };
                    if app.network() == network {
                        app.execute(request, &[])
                    } else {
                        Workspace::open(&root, network.name())
                            .and_then(|mut other| other.execute(request, &[]))
                            .map(|_| json!({"settingsNetwork":network.name()}))
                    }
                }
                Job::Refresh(known) => {
                    operation = "refresh".to_owned();
                    (|| {
                        let profile = app.execute(json!({"op":"workspace"}), &[])?;
                        let refresh = app.execute(
                            json!({"op":"refresh","wallet":profile["locked"] == false,"known":known}),
                            &[],
                        )?;
                        let mut node = refresh["node"].clone();
                        let local_profiles = profiles
                            .as_ref()
                            .map(|catalog| catalog.rows(&nodes, &profile))
                            .unwrap_or_default();
                        if profile["localConnection"] == true
                            && node["state"] == "connected"
                            && let Some(selected) =
                                local_profiles.iter().find(|row| row["active"] == true)
                            && selected["chain"]["tip"] == node["chain"]["tip"]
                        {
                            node["chain"] = selected["chain"].clone();
                        }
                        let wallet = &refresh["view"];
                        let mining:Vec<_>=nodes.iter().filter_map(|(network,node)|node.mining_status().map(|s|json!({"network":network.name(),"running":s.running,"seconds":s.elapsed.as_secs(),"attempts":s.attempts,"accepted":s.accepted}))).collect();
                        let local = nodes
                            .get(&app.network())
                            .filter(|node| node.running())
                            .map(RunningNode::invitation);
                        let local_nodes: BTreeMap<_, _> = nodes
                            .iter()
                            .filter(|(_, node)| node.running())
                            .map(|(network, node)| (network.name(), node.invitation()))
                            .collect();
                        Ok(
                            json!({"profile":profile,"node":node,"wallet":wallet,"mining":mining,"local":local,"localNodes":local_nodes,"localProfiles":local_profiles,"localProfilesUnavailable":profiles.is_err(),"revision":refresh["revision"],"unchanged":refresh["unchanged"]}),
                        )
                    })()
                }
            };
            if replies.send(Reply { operation, result }).is_err() {
                break;
            }
            context.request_repaint();
        }
    });
    (send, receive, worker)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Send,
    Receive,
    Activity,
    Network,
    Mining,
    Settings,
}

struct App {
    send: Option<SyncSender<Job>>,
    receive: Option<Receiver<Reply>>,
    worker: Option<JoinHandle<()>>,
    busy: bool,
    refreshing: bool,
    page: Page,
    network: String,
    profile: Value,
    node: Value,
    wallet: Value,
    mining: Value,
    last_refresh: Instant,
    last_action: Instant,
    notice: Option<(Instant, String, bool)>,
    local: Option<String>,
    local_nodes: Value,
    local_profiles: Vec<Value>,
    local_profiles_unavailable: bool,
    inspected_connection: Option<String>,
    launch_network: Network,
    launch_name: String,
    launch_existing: bool,
    launch_advanced: bool,
    node_network_filter: usize,
    node_type_filter: usize,
    node_status_filter: usize,
    node_page: usize,
    root: PathBuf,
    directory: Option<PathBuf>,
    wallet_name: String,
    password: Zeroizing<String>,
    show_password: bool,
    password_widget: Option<(egui::Context, egui::Id)>,
    endpoint: String,
    fingerprint: String,
    node_name: String,
    bind: String,
    advert: String,
    allowed: String,
    seed: String,
    public: bool,
    recipient: String,
    amount: String,
    fee: String,
    review: Value,
    authorize_review: bool,
    outcome: Value,
    activity: Vec<Value>,
    history_cursor: Option<String>,
    wallet_revision: Option<String>,
    contact: Option<Instant>,
    activity_filter: usize,
    activity_search: String,
    overlay: Option<Overlay>,
    focus_password: bool,
    wallet_error: Option<String>,
    selected_detail: Value,
    pending_name: String,
    backup_path: Option<PathBuf>,
    wallet_directory_network: Network,
    allocation: Option<egui::TextureHandle>,
    qr_cache: Option<(String, egui::TextureHandle)>,
    preferences: Preferences,
    fee_choice: usize,
    fees: Value,
    fees_for: Option<(String, String, String)>,
    activity_tip: Option<String>,
    reward: String,
    workers: u16,
    memory: u32,
    theme: u8,
    hidden: bool,
    smoke_test: bool,
}

impl App {
    fn new(context: &egui::Context, root: PathBuf, network: Network, smoke_test: bool) -> Self {
        style::fonts(context);
        let preferences = Preferences::load(&root);
        let mark = presentation::load_mark(context);
        let (send, receive, worker) = backend(context.clone(), root.clone(), network);
        let mut app = Self {
            send: Some(send),
            receive: Some(receive),
            worker: Some(worker),
            busy: false,
            refreshing: false,
            page: Page::Overview,
            network: network.name().into(),
            profile: Value::Null,
            node: Value::Null,
            wallet: Value::Null,
            mining: Value::Null,
            last_refresh: Instant::now(),
            last_action: Instant::now(),
            notice: None,
            local: None,
            local_nodes: json!({}),
            local_profiles: Vec::new(),
            local_profiles_unavailable: false,
            inspected_connection: None,
            launch_network: network,
            launch_name: String::new(),
            launch_existing: false,
            launch_advanced: false,
            node_network_filter: 0,
            node_type_filter: 0,
            node_status_filter: 0,
            node_page: 0,
            root,
            directory: None,
            wallet_name: String::new(),
            password: Zeroizing::new(String::new()),
            show_password: false,
            password_widget: None,
            endpoint: String::new(),
            fingerprint: String::new(),
            node_name: String::new(),
            bind: format!("127.0.0.1:{}", network.port()),
            advert: String::new(),
            allowed: String::new(),
            seed: String::new(),
            public: false,
            recipient: String::new(),
            amount: String::new(),
            fee: "1000".into(),
            review: Value::Null,
            authorize_review: false,
            outcome: Value::Null,
            activity: Vec::new(),
            history_cursor: None,
            wallet_revision: None,
            contact: None,
            activity_filter: 0,
            activity_search: String::new(),
            overlay: None,
            focus_password: false,
            wallet_error: None,
            selected_detail: Value::Null,
            pending_name: String::new(),
            backup_path: None,
            wallet_directory_network: network,
            allocation: mark,
            qr_cache: None,
            preferences,
            fee_choice: 1,
            fees: Value::Null,
            fees_for: None,
            activity_tip: None,
            reward: String::new(),
            workers: 1,
            memory: 64,
            theme: preferences.theme,
            hidden: false,
            smoke_test,
        };
        app.submit(Job::Refresh(None));
        app
    }

    fn submit(&mut self, job: Job) {
        let refresh = matches!(job, Job::Refresh(_));
        if !self.busy
            && !(refresh && self.refreshing)
            && self
                .send
                .as_ref()
                .is_some_and(|sender| sender.try_send(job).is_ok())
        {
            if refresh {
                self.refreshing = true;
            } else {
                self.busy = true;
            }
        }
    }
    fn request(&mut self, request: Value) {
        self.submit(Job::Request(request, Zeroizing::new(Vec::new())));
    }
    fn secret(&mut self) -> Zeroizing<Vec<u8>> {
        let secret = Zeroizing::new(std::mem::take(&mut *self.password).into_bytes());
        self.clear_credentials();
        secret
    }
    fn authenticate(&mut self, request: Value) {
        let secret = self.secret();
        self.submit(Job::Request(request, secret));
    }
    fn notify(&mut self, message: impl Into<String>, error: bool) {
        self.notice = Some((Instant::now(), message.into(), error));
    }

    fn poll(&mut self) {
        while let Some(reply) = self
            .receive
            .as_ref()
            .and_then(|receive| receive.try_recv().ok())
        {
            if reply.operation == "refresh" {
                self.refreshing = false;
                if self.busy {
                    continue;
                }
            } else {
                self.busy = false;
            }
            match reply.result {
                Ok(value) => match reply.operation.as_str() {
                    "refresh" => {
                        let initial = self.profile.is_null();
                        if self.profile["walletId"] != value["profile"]["walletId"]
                            || self.profile["endpoint"] != value["profile"]["endpoint"]
                        {
                            self.clear_private();
                        }
                        let was_open = self.profile["locked"] == false;
                        self.profile = value["profile"].clone();
                        self.node = value["node"].clone();
                        if was_open && self.profile["locked"] != false {
                            self.clear_private();
                        } else if self.profile["locked"] == false
                            && value["node"]["state"] == "connected"
                        {
                            self.contact = Some(Instant::now());
                            if value["unchanged"] != true {
                                self.wallet = value["wallet"].clone();
                            }
                            self.wallet_revision = value["revision"].as_str().map(str::to_owned);
                        }
                        if initial
                            && self.profile["hasWallet"] == true
                            && self.profile["locked"] == true
                        {
                            self.open_overlay(Overlay::Unlock);
                        }
                        self.mining = value["mining"].clone();
                        self.local = value["local"].as_str().map(str::to_owned);
                        self.local_nodes = value["localNodes"].clone();
                        self.local_profiles = value["localProfiles"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        self.local_profiles_unavailable = value["localProfilesUnavailable"] == true;
                        let history = &value["wallet"]["history"];
                        if let Some(tip) = history["tip"].as_str()
                            && Some(tip) != self.activity_tip.as_deref()
                        {
                            self.clear_activity();
                            self.activity_tip = Some(tip.to_owned());
                            self.history_cursor = history["cursor"].as_str().map(str::to_owned);
                        }
                    }
                    "history" => {
                        if value["tip"].as_str() == self.activity_tip.as_deref() {
                            let mut seen: BTreeSet<_> = self.wallet["history"]["entries"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .chain(&self.activity)
                                .filter_map(|entry| entry["txid"].as_str().map(str::to_owned))
                                .collect();
                            let room = 512usize.saturating_sub(self.activity.len());
                            self.activity.extend(
                                value["entries"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter(|entry| {
                                        entry["txid"]
                                            .as_str()
                                            .is_some_and(|id| seen.insert(id.to_owned()))
                                    })
                                    .take(room)
                                    .cloned(),
                            );
                            self.history_cursor = value["cursor"]
                                .as_str()
                                .filter(|cursor| Some(*cursor) != self.history_cursor.as_deref())
                                .map(str::to_owned);
                        }
                    }
                    "test-node" => {
                        if self.overlay == Some(Overlay::SavedNode) {
                            self.selected_detail["chain"] = value["chain"].clone();
                        }
                        self.notify("Connection verified", false);
                    }
                    "use-node" | "use-local" => {
                        self.clear_private();
                        if let Some(network) = value["network"].as_str() {
                            self.network = network.to_owned();
                            self.local = self.local_nodes[network].as_str().map(str::to_owned);
                        }
                        self.profile = value;
                        self.node = Value::Null;
                        self.overlay = None;
                        self.refresh_now();
                    }
                    "prepare" => {
                        self.review = value;
                        self.authorize_review = false;
                    }
                    "fee-preview" => self.fees = value,
                    "unlock" => {
                        self.profile = value;
                        self.overlay = None;
                        self.wallet_error = None;
                        self.last_action = Instant::now();
                        self.refresh_now();
                        self.notify("Wallet unlocked", false);
                    }
                    "lock" => {
                        self.profile = value;
                        self.clear_private();
                        self.open_overlay(Overlay::Unlock);
                    }
                    "send" | "payment-status" | "rebroadcast" => {
                        self.review = Value::Null;
                        self.authorize_review = false;
                        self.outcome = value;
                        self.last_refresh = Instant::now() - Duration::from_secs(4);
                    }
                    "start-node" => {
                        if let Some(network) = value["network"].as_str() {
                            self.local_nodes[network] = value["invitation"].clone();
                            if network == self.network {
                                self.local = value["invitation"].as_str().map(str::to_owned);
                            }
                        }
                        self.overlay = None;
                        self.refresh_now();
                        self.notify("Node started", false);
                    }
                    "stop-node" => {
                        if let Some(network) = value["network"].as_str() {
                            if let Some(nodes) = self.local_nodes.as_object_mut() {
                                nodes.remove(network);
                            }
                            if network == self.network {
                                self.local = None;
                                if self.profile["localConnection"] == true {
                                    self.clear_private();
                                    self.node = Value::Null;
                                }
                            }
                        }
                        self.overlay = None;
                        self.refresh_now();
                        self.notify("Node stopped", false);
                    }
                    "save-local-profile" | "rename-local-profile" | "remove-local-profile" => {
                        self.overlay = None;
                        self.refresh_now();
                        self.notify(
                            match reply.operation.as_str() {
                                "save-local-profile" => "Local profile saved",
                                "rename-local-profile" => "Node name saved",
                                _ => "Local profile removed",
                            },
                            false,
                        );
                    }
                    "backup" => {
                        self.overlay = None;
                        self.notify("Encrypted backup saved", false);
                    }
                    "start-mining" | "stop-mining" => {
                        self.last_refresh = Instant::now() - Duration::from_secs(4)
                    }
                    "wallet-directory" if value["settingsNetwork"].is_string() => {
                        self.notify("Wallet directory saved", false);
                    }
                    "rename-node" => {
                        self.profile = value;
                        self.overlay = None;
                        self.notify("Node name saved", false);
                    }
                    _ if value["network"].is_string() => {
                        let next = value["network"].as_str().unwrap_or_default();
                        let changes_context = next != self.network
                            || value["locked"] == true
                            || self.profile["endpoint"] != value["endpoint"]
                            || self.profile["walletId"] != value["walletId"];
                        if changes_context {
                            self.clear_private();
                        }
                        if next != self.network || self.profile["endpoint"] != value["endpoint"] {
                            self.node = Value::Null;
                        }
                        if next != self.network {
                            self.local = self.local_nodes[next].as_str().map(str::to_owned);
                        }
                        self.network = next.to_owned();
                        self.profile = value;
                        match reply.operation.as_str() {
                            "select-wallet" | "create-wallet" | "restore-wallet"
                                if self.profile["locked"] == true =>
                            {
                                self.open_overlay(Overlay::Unlock);
                            }
                            "remove-wallet" | "rename-wallet" | "connect-node"
                            | "replace-node-trust" => {
                                self.overlay = None;
                                self.notify("Changes saved", false);
                            }
                            _ => {}
                        }
                        self.last_refresh = Instant::now() - Duration::from_secs(4);
                    }
                    _ => (),
                },
                Err(error) => {
                    let message = presentation::error_text(public_error(&error.to_string()));
                    if reply.operation == "unlock" {
                        self.wallet_error = Some(message.clone());
                        self.focus_password = true;
                    }
                    self.notify(message, true);
                }
            }
        }
    }

    fn clear_activity(&mut self) {
        self.activity.clear();
        self.activity_tip = None;
        self.history_cursor = None;
    }

    fn clear_private(&mut self) {
        self.clear_activity();
        self.qr_cache = None;
        self.clear_credentials();
        self.wallet_revision = None;
        self.contact = None;
        self.wallet = Value::Null;
        self.review = Value::Null;
        self.authorize_review = false;
        self.outcome = Value::Null;
        self.recipient.clear();
        self.amount.clear();
        self.activity_search.clear();
        self.fees = Value::Null;
        self.fees_for = None;
        self.selected_detail = Value::Null;
        if self.overlay == Some(Overlay::Transaction) {
            self.overlay = None;
        }
    }

    fn refresh_now(&mut self) {
        self.last_refresh = Instant::now() - Duration::from_secs(4);
    }

    fn launch(&self) -> RunResult<Launch> {
        let network = self.launch_network;
        let bind = self.bind.trim().parse::<SocketAddr>()?;
        let advertise = if self.advert.trim().is_empty() {
            None
        } else {
            Some(self.advert.trim().parse()?)
        };
        let mut bootstrap = Vec::new();
        for line in self.seed.lines().filter(|line| !line.trim().is_empty()) {
            bootstrap.push(node::parse_invitation(line.trim())?);
        }
        let mut wallet_ids = BTreeSet::new();
        for line in self.allowed.split_whitespace() {
            let bytes = hex::decode(line)?;
            wallet_ids.insert(
                bytes
                    .try_into()
                    .map_err(|_| "Invalid wallet connection identity")?,
            );
        }
        Ok(Launch {
            network,
            bind,
            advertise,
            bootstrap,
            wallet_ids,
            open_peers: self.public,
            directory: self
                .directory
                .clone()
                .unwrap_or_else(|| self.root.join("nodes").join(network.name())),
        })
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.send.take();
        self.receive.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.poll();
        let context = ui.ctx().clone();
        if context.input(|input| !input.events.is_empty()) {
            self.last_action = Instant::now();
        }
        if !self.busy
            && self.profile["locked"] == false
            && self.last_action.elapsed() > Duration::from_secs(self.preferences.idle_minutes * 60)
        {
            self.lock_now();
        }
        if !self.busy && self.last_refresh.elapsed() >= Duration::from_secs(3) {
            self.last_refresh = Instant::now();
            self.submit(Job::Refresh(self.wallet_revision.clone()));
        }
        let next_refresh = if self.busy || self.refreshing {
            Duration::from_secs(3)
        } else {
            Duration::from_secs(3).saturating_sub(self.last_refresh.elapsed())
        };
        let next_frame = if !self.busy && self.profile["locked"] == false {
            let idle = Duration::from_secs(self.preferences.idle_minutes * 60)
                .saturating_sub(self.last_action.elapsed());
            next_refresh.min(idle)
        } else {
            next_refresh
        };
        context.request_repaint_after(next_frame);
        let dark = match self.theme {
            1 => false,
            2 => true,
            _ => context.system_theme() == Some(egui::Theme::Dark),
        };
        self.shell(ui, Theme::new(dark));
        if self.smoke_test && self.profile["network"] == "regtest" && self.profile["locked"] == true
        {
            if std::fs::write(self.root.join("startup-verified"), b"regtest locked\n").is_ok() {
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.smoke_test = false;
        }
    }
}

fn amount_label(value: &Value) -> String {
    let Some(raw) = value
        .as_str()
        .and_then(|amount| amount.parse::<i128>().ok())
    else {
        return "—".into();
    };
    let units = raw.unsigned_abs();
    let whole = (units / 100_000_000).to_string();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index != 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let fraction = format!("{:08}", units % 100_000_000);
    let precision = fraction.trim_end_matches('0').len().max(2);
    let sign = if raw < 0 { "−" } else { "" };
    format!("{sign}{grouped}.{}", &fraction[..precision])
}
fn qr(ui: &mut egui::Ui, data: &str, cache: &mut Option<(String, egui::TextureHandle)>) {
    if cache.as_ref().is_none_or(|(payload, _)| payload != data) {
        let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else {
            *cache = None;
            return;
        };
        let width = code.width();
        let pitch = width + 8;
        let mut pixels = vec![255; pitch * pitch];
        for y in 0..width {
            for x in 0..width {
                if code[(x, y)] == qrcode::Color::Dark {
                    pixels[(y + 4) * pitch + x + 4] = 0;
                }
            }
        }
        let texture = ui.ctx().load_texture(
            "cairn-qr",
            egui::ColorImage::from_gray([pitch, pitch], &pixels),
            egui::TextureOptions::NEAREST,
        );
        *cache = Some((data.to_owned(), texture));
    }
    if let Some((_, texture)) = cache {
        let pitch = texture.size()[0] as f32;
        let pixels_per_point = ui.ctx().pixels_per_point();
        let available = ui.available_width().min(230.) * pixels_per_point;
        let span = (available / pitch).floor().max(1.) * pitch / pixels_per_point;
        ui.add(egui::Image::new((texture.id(), egui::Vec2::splat(span))).alt_text("QR code"));
    }
}

fn main() -> eframe::Result {
    #[cfg(feature = "visual-fixtures")]
    if let Some(result) = fixture::launch() {
        return result;
    }
    let mut args = std::env::args_os().skip(1);
    let mut root = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("Cairn");
    let mut network = Network::Mainnet;
    let mut smoke_test = false;
    let mut specified_directory = false;
    while let Some(arg) = args.next() {
        if arg == "--smoke-test" {
            smoke_test = true;
        }
        if arg == "--data-dir"
            && let Some(path) = args.next()
        {
            root = path.into();
            specified_directory = true;
        }
        if arg == "--network"
            && let Some(value) = args.next()
            && let Some(value) = value.to_str()
            && let Ok(value) = Network::named(value)
        {
            network = value;
        }
    }
    if smoke_test && (!specified_directory || network != Network::Regtest || root.exists()) {
        return Err(eframe::Error::AppCreation(
            "Smoke test requires Regtest and an unused data directory".into(),
        ));
    }
    let logo = image::load_from_memory(include_bytes!("../../assets/cairn-mark.png"))
        .ok()
        .map(|image| {
            let rgba = image.into_rgba8();
            let (width, height) = rgba.dimensions();
            std::sync::Arc::new(egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            })
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Cairn Wallet")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([420.0, 580.0]);
    if let Some(icon) = logo {
        viewport = viewport.with_icon(icon);
    }
    eframe::run_native(
        "Cairn Wallet",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |setup| {
            Ok(Box::new(App::new(
                &setup.egui_ctx,
                root,
                network,
                smoke_test,
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture {
        app: Option<App>,
        root: PathBuf,
        ctx: egui::Context,
    }

    impl Fixture {
        fn new() -> Self {
            static NUMBER: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "cairn-desktop-layout-{}-{}",
                std::process::id(),
                NUMBER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&root).unwrap();
            let ctx = egui::Context::default();
            let mut app = App::new(&ctx, root.clone(), Network::Regtest, false);
            app.profile = json!({"name":"Layout fixture","hasWallet":true,"locked":false,
                "network":"regtest","address":"public-fixture-address","walletId":"fixture.wallet"});
            app.node = json!({"state":"connected","nodeType":"local","chain":{"height":18}});
            app.wallet = json!({"balance":{"spendable":"92713000","confirmed":"92713000",
                "unconfirmed":"1000","immature":"400","reserved":"35"},
                "history":{"entries":[{"txid":"fixture-transaction","net":"92713000","status":"confirmed","time":1794614400,"confirmations":3}]}});
            Self {
                app: Some(app),
                root,
                ctx,
            }
        }

        fn frame(&mut self, width: f32, dark: bool) -> egui::FullOutput {
            let app = self.app.as_mut().unwrap();
            let mut frame = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 900.),
                    )),
                    ..Default::default()
                },
                |ui| app.shell(ui, Theme::new(dark)),
            );
            // This fixture inspects layout shapes and does not initialize a renderer.
            frame.textures_delta.clear();
            frame
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            self.app.take();
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    fn text(output: &egui::FullOutput) -> Vec<&str> {
        output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.text())
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn overview_keeps_all_balance_categories_at_wide_and_compact_sizes() {
        for (width, dark) in [(1440., false), (1440., true), (420., false), (420., true)] {
            let mut fixture = Fixture::new();
            let output = fixture.frame(width, dark);
            let labels = text(&output);
            for label in [
                "Your account",
                "Available balance",
                "Balance breakdown",
                "Confirmed",
                "Pending",
                "Waiting for maturity",
                "Reserved",
                "Send CRN",
                "Receive CRN",
            ] {
                assert!(
                    labels.contains(&label),
                    "{width} dark={dark}: missing {label}"
                );
            }
        }
    }

    #[test]
    fn lock_clears_private_views_before_the_dialog_and_keyboard_remain_available() {
        let mut fixture = Fixture::new();
        let app = fixture.app.as_mut().unwrap();
        app.review = json!({"address":"private-recipient"});
        app.recipient = "private-draft".into();
        app.wallet_revision = Some("old revision".into());
        app.lock_now();
        app.open_overlay(Overlay::Unlock);
        assert!(app.profile["address"].is_null());
        assert!(app.wallet.is_null());
        assert!(app.wallet_revision.is_none());
        assert!(app.review.is_null());
        assert!(app.recipient.is_empty());
        let _ = fixture.frame(1440., true);
        let rendered = fixture.frame(1440., true);
        let labels = text(&rendered);
        assert!(labels.contains(&"Unlock wallet"));
        assert!(labels.contains(&"Available balance"));
        assert!(
            labels
                .iter()
                .all(|label| !label.contains("0.92713") && !label.contains("private-"))
        );
    }

    #[test]
    fn conditional_refresh_preserves_loaded_history_and_cursor() {
        let mut fixture = Fixture::new();
        let app = fixture.app.as_mut().unwrap();
        app.send.take();
        app.receive.take();
        app.worker.take().unwrap().join().unwrap();
        let (replies, receiver) = std::sync::mpsc::channel();
        app.receive = Some(receiver);
        app.activity = vec![json!({"txid":"older-tx"})];
        app.activity_tip = Some("same-tip".into());
        app.history_cursor = Some("older-page".into());
        replies
            .send(Reply {
                operation: "refresh".into(),
                result: Ok(json!({
                    "profile":app.profile,
                    "node":app.node,
                    "wallet":null,
                    "unchanged":true
                })),
            })
            .unwrap();
        app.poll();
        assert_eq!(app.activity[0]["txid"], "older-tx");
        assert_eq!(app.activity_tip.as_deref(), Some("same-tip"));
        assert_eq!(app.history_cursor.as_deref(), Some("older-page"));
    }

    #[test]
    fn receive_reuses_the_qr_texture_until_wallet_context_is_cleared() {
        let mut fixture = Fixture::new();
        fixture.app.as_mut().unwrap().page = Page::Receive;
        let _ = fixture.frame(420., false);
        let first = fixture
            .app
            .as_ref()
            .unwrap()
            .qr_cache
            .as_ref()
            .unwrap()
            .1
            .id();
        let _ = fixture.frame(420., true);
        let app = fixture.app.as_mut().unwrap();
        assert_eq!(app.qr_cache.as_ref().unwrap().1.id(), first);
        app.clear_private();
        assert!(app.qr_cache.is_none());
    }

    #[test]
    fn compact_activity_renders_more_than_the_first_history_row() {
        let mut fixture = Fixture::new();
        let app = fixture.app.as_mut().unwrap();
        app.page = Page::Activity;
        app.wallet["history"]["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "txid":"second-transaction","net":"-1250000","status":"confirmed",
                "confirmations":2,"time":1794614390
            }));
        let _ = fixture.frame(420., false);
        let rendered = fixture.frame(420., false);
        let displayed = text(&rendered);
        assert!(displayed.contains(&"+0.92713 CRN"));
        assert!(displayed.contains(&"−0.0125 CRN"));
    }

    #[test]
    fn local_node_chooser_keeps_folder_selection_separate_from_launch() {
        let mut fixture = Fixture::new();
        fixture
            .app
            .as_mut()
            .unwrap()
            .open_overlay(Overlay::LocalNode);
        let _ = fixture.frame(420., false);
        let rendered = fixture.frame(420., false);
        let displayed = text(&rendered);
        assert!(displayed.contains(&"Create node"));
        assert!(displayed.contains(&"Open local profile"));
        assert!(!displayed.contains(&"Node identity password"));
    }

    #[test]
    fn theme_and_idle_timeout_can_be_replaced_and_reopened() {
        let fixture = Fixture::new();
        assert_eq!(Preferences::load(&fixture.root).theme, 0);
        let initial = Preferences {
            theme: 2,
            idle_minutes: 15,
        };
        initial.save(&fixture.root).unwrap();
        let next = Preferences {
            theme: 1,
            idle_minutes: 25,
        };
        next.save(&fixture.root).unwrap();
        let read = Preferences::load(&fixture.root);
        assert_eq!((read.theme, read.idle_minutes), (1, 25));
    }

    #[test]
    fn selected_node_remains_visible_under_nonmatching_filters() {
        let mut fixture = Fixture::new();
        let app = fixture.app.as_mut().unwrap();
        app.page = Page::Network;
        app.profile["nodes"] = json!([
            {"id":"offline","name":"Selected synthetic node","network":"regtest","local":false,"active":true},
            {"id":"secondary","name":"Hidden synthetic node","network":"regtest","local":false,"active":false}
        ]);
        app.node["state"] = json!("disconnected");
        app.node_network_filter = 1;
        app.node_type_filter = 1;
        app.node_status_filter = 1;
        let rendered = fixture.frame(1440., false);
        let labels = text(&rendered);
        assert!(labels.contains(&"Selected synthetic node"));
        assert!(labels.contains(&"Unreachable"));
        assert!(!labels.contains(&"Hidden synthetic node"));
    }

    #[test]
    fn balances_group_digits_without_losing_grain_precision() {
        assert_eq!(amount_label(&json!("42507318649275")), "425,073.18649275");
        assert_eq!(amount_label(&json!("-100000001")), "−1.00000001");
        assert_eq!(amount_label(&json!("5000000000")), "50.00");
        assert_eq!(amount_label(&Value::Null), "—");
    }
}
