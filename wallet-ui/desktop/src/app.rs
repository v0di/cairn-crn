#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
#![forbid(unsafe_code)]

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
use serde_json::{Value, json};
use zeroize::Zeroizing;

enum Job {
    Request(Value, Zeroizing<Vec<u8>>),
    Import(PathBuf, String, Zeroizing<Vec<u8>>),
    Backup(PathBuf, String, Zeroizing<Vec<u8>>),
    Start(Launch, Zeroizing<Vec<u8>>),
    StopNode,
    UseLocal,
    Mine(String, u16, u32),
    StopMining,
    Refresh,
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
        let result = Workspace::open(&root, network.name(), true);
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
                Job::Start(config, password) => {
                    operation = "start-node".to_owned();
                    (|| {
                        let network = config.network;
                        if nodes.contains_key(&network) {
                            return Err("stop-node-first".into());
                        }
                        let running = RunningNode::start(config, &password)?;
                        let invitation = running.invitation();
                        nodes.insert(network, running);
                        Ok(json!({"invitation":invitation,"running":true}))
                    })()
                }
                Job::StopNode => {
                    operation = "stop-node".to_owned();
                    app.detach_local();
                    nodes
                        .remove(&app.network())
                        .map_or(Ok(()), |mut node| node.stop())
                        .map(|()| json!({"running":false}))
                }
                Job::UseLocal => {
                    operation = "use-local".to_owned();
                    nodes
                        .get(&app.network())
                        .ok_or_else(|| "node-stopped".into())
                        .and_then(|node: &RunningNode| node.attach(&mut app))
                        .and_then(|()| app.execute(json!({"op":"workspace"}), &[]))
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
                Job::StopMining => {
                    operation = "stop-mining".to_owned();
                    nodes
                        .get_mut(&app.network())
                        .map_or(Ok(()), RunningNode::stop_mining)
                        .map(|()| json!({}))
                }
                Job::Refresh => {
                    operation = "refresh".to_owned();
                    (|| {
                        let profile = app.execute(json!({"op":"workspace"}), &[])?;
                        let node = app.execute(json!({"op":"node-status"}), &[])?;
                        let wallet = if profile["locked"] == false && node["state"] == "connected" {
                            app.execute(json!({"op":"wallet-view"}), &[])?
                        } else {
                            Value::Null
                        };
                        let mining:Vec<_>=nodes.iter().filter_map(|(network,node)|node.mining_status().map(|s|json!({"network":network.name(),"running":s.running,"seconds":s.elapsed.as_secs(),"attempts":s.attempts,"accepted":s.accepted}))).collect();
                        let local = nodes
                            .get(&app.network())
                            .filter(|node| node.running())
                            .map(RunningNode::invitation);
                        Ok(
                            json!({"profile":profile,"node":node,"wallet":wallet,"mining":mining,"local":local}),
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
    Activity,
    Wallets,
    Network,
    Mining,
    Settings,
}

struct App {
    send: Option<SyncSender<Job>>,
    receive: Option<Receiver<Reply>>,
    worker: Option<JoinHandle<()>>,
    busy: bool,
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
    root: PathBuf,
    directory: Option<PathBuf>,
    wallet_name: String,
    password: Zeroizing<String>,
    show_password: bool,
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
    outcome: Value,
    activity: Vec<Value>,
    history_cursor: Option<String>,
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
        let (send, receive, worker) = backend(context.clone(), root.clone(), network);
        let mut app = Self {
            send: Some(send),
            receive: Some(receive),
            worker: Some(worker),
            busy: false,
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
            root,
            directory: None,
            wallet_name: String::new(),
            password: Zeroizing::new(String::new()),
            show_password: false,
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
            outcome: Value::Null,
            activity: Vec::new(),
            history_cursor: None,
            activity_tip: None,
            reward: String::new(),
            workers: 1,
            memory: 64,
            theme: 0,
            hidden: false,
            smoke_test,
        };
        app.submit(Job::Refresh);
        app
    }

    fn submit(&mut self, job: Job) {
        if !self.busy
            && self
                .send
                .as_ref()
                .is_some_and(|sender| sender.try_send(job).is_ok())
        {
            self.busy = true;
        }
    }
    fn request(&mut self, request: Value) {
        self.submit(Job::Request(request, Zeroizing::new(Vec::new())));
    }
    fn secret(&mut self) -> Zeroizing<Vec<u8>> {
        self.show_password = false;
        Zeroizing::new(std::mem::take(&mut *self.password).into_bytes())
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
            self.busy = false;
            match reply.result {
                Ok(value) => match reply.operation.as_str() {
                    "refresh" => {
                        if self.profile["walletId"] != value["profile"]["walletId"]
                            || self.profile["endpoint"] != value["profile"]["endpoint"]
                        {
                            self.clear_activity();
                        }
                        self.profile = value["profile"].clone();
                        self.node = value["node"].clone();
                        self.wallet = value["wallet"].clone();
                        self.mining = value["mining"].clone();
                        self.local = value["local"].as_str().map(str::to_owned);
                        let history = &value["wallet"]["history"];
                        if history["tip"].as_str() != self.activity_tip.as_deref() {
                            self.clear_activity();
                            self.activity_tip = history["tip"].as_str().map(str::to_owned);
                            self.history_cursor = history["cursor"].as_str().map(str::to_owned);
                        }
                    }
                    "history" => {
                        if value["tip"].as_str() == self.activity_tip.as_deref() {
                            self.activity
                                .extend(value["entries"].as_array().into_iter().flatten().cloned());
                            self.history_cursor = value["cursor"].as_str().map(str::to_owned);
                        }
                    }
                    "prepare" => self.review = value,
                    "send" | "payment-status" | "rebroadcast" => {
                        self.review = Value::Null;
                        self.outcome = value;
                        self.last_refresh = Instant::now() - Duration::from_secs(4);
                    }
                    "start-node" => {
                        self.local = value["invitation"].as_str().map(str::to_owned);
                        self.notify("Node started", false);
                    }
                    "stop-node" => {
                        self.local = None;
                        self.wallet = Value::Null;
                        self.notify("Node stopped", false);
                    }
                    "backup" => self.notify("Encrypted backup saved", false),
                    "start-mining" | "stop-mining" => {
                        self.last_refresh = Instant::now() - Duration::from_secs(4)
                    }
                    _ if value["network"].is_string() => {
                        let next = value["network"].as_str().unwrap_or_default();
                        if next != self.network
                            || value["locked"] == true
                            || self.profile["endpoint"] != value["endpoint"]
                            || self.profile["walletId"] != value["walletId"]
                        {
                            self.clear_activity();
                            self.review = Value::Null;
                            self.wallet = Value::Null;
                            self.outcome = Value::Null;
                            self.recipient.clear();
                            self.amount.clear();
                        }
                        self.network = next.to_owned();
                        self.profile = value;
                        self.last_refresh = Instant::now() - Duration::from_secs(4);
                    }
                    _ => (),
                },
                Err(error) => self.notify(
                    format!(
                        "Cairn operation could not finish ({})",
                        public_error(&error.to_string())
                    ),
                    true,
                ),
            }
        }
    }

    fn clear_activity(&mut self) {
        self.activity.clear();
        self.activity_tip = None;
        self.history_cursor = None;
    }

    fn activity(&mut self, ui: &mut egui::Ui) {
        ui.heading("Activity");
        let Some(entries) = self.wallet["history"]["entries"].as_array() else {
            ui.label(if self.profile["locked"] == true {
                "Unlock your wallet to see activity."
            } else {
                "Activity is unavailable until your node responds."
            });
            return;
        };
        if entries.is_empty() {
            ui.label("No activity for this wallet yet.");
        }
        for row in entries.iter().chain(&self.activity) {
            let id = row["txid"].as_str().unwrap_or_default();
            let amount = if self.hidden {
                "••••".into()
            } else {
                row["net"]
                    .as_str()
                    .and_then(|value| value.parse::<i64>().ok())
                    .map_or_else(
                        || "Unavailable".into(),
                        |value| {
                            let units = value.unsigned_abs();
                            format!(
                                "{}{}.{:08}",
                                if value < 0 { "−" } else { "+" },
                                units / 100_000_000,
                                units % 100_000_000
                            )
                        },
                    )
            };
            let label = if row["coinbase"] == true {
                "Mining reward"
            } else {
                "Transfer"
            };
            ui.collapsing(
                format!(
                    "{label}  {amount} CRN  ·  {}  ·  {}",
                    row["status"].as_str().unwrap_or_default(),
                    id.get(..12).unwrap_or_default()
                ),
                |ui| {
                    ui.add(egui::Label::new(RichText::new(id).monospace()).wrap());
                    if ui.small_button("Copy transaction ID").clicked() {
                        ui.ctx().copy_text(id.to_owned());
                    }
                    ui.label(format!(
                        "Confirmations  {}",
                        row["confirmations"].as_u64().unwrap_or_default()
                    ));
                },
            );
        }
        if let (Some(tip), Some(cursor)) = (&self.activity_tip, &self.history_cursor)
            && self.activity.len() < 512
            && ui.button("Load older activity").clicked()
        {
            self.request(json!({"op":"history","cursor":cursor,"tip":tip}));
        }
    }

    fn credentials(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut *self.password)
                    .password(!self.show_password)
                    .hint_text("Password"),
            );
            ui.checkbox(&mut self.show_password, "Show");
        });
    }

    fn overview(&mut self, ui: &mut egui::Ui) {
        ui.heading("Overview");
        if self.profile["locked"] == true {
            ui.label("Unlock your wallet to see balances and make payments.");
            self.credentials(ui);
            if ui
                .add_enabled(
                    self.profile["hasWallet"] == true,
                    egui::Button::new("Unlock wallet"),
                )
                .clicked()
            {
                self.authenticate(json!({"op":"unlock"}));
            }
            if self.profile["hasWallet"] != true && ui.button("Choose or create wallet").clicked() {
                self.page = Page::Wallets;
            }
            return;
        }
        let balance = &self.wallet["balance"];
        egui::Frame::group(ui.style())
            .inner_margin(14)
            .show(ui, |ui| {
                ui.label("Available balance");
                ui.heading(if self.hidden {
                    "•••• CRN".into()
                } else {
                    format!("{} CRN", amount_label(&balance["spendable"]))
                });
                for (name, key) in [
                    ("Confirmed", "confirmed"),
                    ("Pending", "unconfirmed"),
                    ("Awaiting maturity", "immature"),
                    ("Reserved", "reserved"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        ui.monospace(if self.hidden {
                            "••••".into()
                        } else {
                            amount_label(&balance[key])
                        });
                    });
                }
            });
        let address = self.profile["address"].as_str().map(str::to_owned);
        ui.collapsing("Receive CRN", |ui| {
            if let Some(address) = address {
                ui.add(egui::Label::new(RichText::new(&address).monospace()).wrap());
                if ui.button("Copy address").clicked() {
                    ui.ctx().copy_text(address.clone());
                    self.notify("Address copied", false);
                }
                qr(ui, &address);
            }
        });
        ui.separator();
        ui.heading("Send CRN");
        if let Some(txid) = self.profile["uncertain"].as_str().map(str::to_owned) {
            ui.label("Check the previous payment before sending again.");
            ui.monospace(&txid);
            if ui.button("Check transaction status").clicked() {
                self.request(json!({"op":"payment-status","txid":txid}));
            }
            self.credentials(ui);
            if ui.button("Rebroadcast the signed transaction").clicked() {
                self.authenticate(json!({"op":"rebroadcast","txid":txid}));
            }
        } else if self.review["approval"].is_string() {
            let review = self.review.clone();
            ui.monospace(review["address"].as_str().unwrap_or_default());
            for (name, key) in [
                ("Amount", "amount"),
                ("Network fee", "fee"),
                ("Total debit", "total"),
            ] {
                ui.label(format!(
                    "{name}  {} CRN",
                    if self.hidden {
                        "••••".into()
                    } else {
                        amount_label(&review[key])
                    }
                ));
            }
            self.credentials(ui);
            if ui.button("Authorize and send").clicked() {
                self.authenticate(json!({"op":"send","approval":review["approval"]}));
            }
            if ui.button("Edit payment").clicked() {
                self.review = Value::Null;
                self.request(json!({"op":"cancel"}));
            }
        } else {
            ui.add(
                egui::TextEdit::singleline(&mut self.recipient)
                    .hint_text("Recipient address")
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.amount)
                        .hint_text("Amount in CRN")
                        .desired_width(140.0),
                );
                ui.label("Fee in grains");
                ui.add(egui::TextEdit::singleline(&mut self.fee).desired_width(84.0));
            });
            if ui.button("Review transfer").clicked() {
                self.request(json!({"op":"prepare","address":self.recipient.trim(),"amount":self.amount.trim(),"fee":self.fee.trim()}));
            }
        }
        if let Some(txid) = self.outcome["txid"].as_str().map(str::to_owned) {
            ui.label(format!(
                "Transaction {}",
                self.outcome["state"].as_str().unwrap_or("unknown")
            ));
            ui.add(egui::Label::new(RichText::new(&txid).monospace()).wrap());
            if ui.button("Copy transaction ID").clicked() {
                ui.ctx().copy_text(txid);
            }
        }
    }

    fn wallets(&mut self, ui: &mut egui::Ui) {
        ui.heading("Wallets");
        for row in self.profile["wallets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(
                        row["active"] == true,
                        row["name"].as_str().unwrap_or("Wallet"),
                    )
                    .clicked()
                {
                    self.request(json!({"op":"select-wallet","id":row["id"]}));
                }
                if let Some(address) = row["address"].as_str()
                    && ui.small_button("Copy address").clicked()
                {
                    ui.ctx().copy_text(address.to_owned());
                    self.notify("Address copied", false);
                }
                if ui.small_button("Back up").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("cairn-backup.wallet")
                        .save_file()
                {
                    let secret = self.secret();
                    self.submit(Job::Backup(
                        path,
                        row["id"].as_str().unwrap_or_default().to_owned(),
                        secret,
                    ));
                }
            });
        }
        ui.separator();
        ui.add(egui::TextEdit::singleline(&mut self.wallet_name).hint_text("Wallet name"));
        self.credentials(ui);
        ui.horizontal(|ui| {
            if ui.button("Create wallet").clicked() {
                self.authenticate(json!({"op":"create-wallet","name":self.wallet_name}));
            }
            if ui.button("Restore from backup").clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Cairn wallet", &["wallet", "cpw"])
                    .pick_file()
            {
                let secret = self.secret();
                self.submit(Job::Import(file, self.wallet_name.clone(), secret));
            }
        });
        ui.label("Enter the wallet password above before unlocking or exporting a backup.");
        if ui.button("Unlock selected wallet").clicked() {
            self.authenticate(json!({"op":"unlock"}));
        }
    }

    fn network(&mut self, ui: &mut egui::Ui) {
        ui.heading("Network");
        ui.horizontal(|ui| {
            for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
                if ui
                    .selectable_label(network.name() == self.network, network.name())
                    .clicked()
                    && network.name() != self.network
                {
                    self.bind = format!("127.0.0.1:{}", network.port());
                    self.local = None;
                    self.request(json!({"op":"switch-network","network":network.name()}));
                }
            }
        });
        ui.collapsing("Local node", |ui| {
            if let Some(code) = self.local.clone() {
                ui.horizontal(|ui| {
                    if ui.button("Use this node").clicked() {
                        self.submit(Job::UseLocal);
                    }
                    if ui.button("Stop node").clicked() {
                        self.submit(Job::StopNode);
                    }
                });
                ui.collapsing("Wallet connection details", |ui| {
                    if let Ok(peer) = node::parse_invitation(&code) {
                        ui.label(peer.endpoint.to_string());
                        ui.add(egui::Label::new(hex::encode(peer.id)).wrap());
                    }
                    if ui.button("Copy connection details").clicked() {
                        ui.ctx().copy_text(code.clone());
                    }
                    qr(ui, &code);
                });
            } else {
                if ui.button("Choose node folder").clicked() {
                    self.directory = rfd::FileDialog::new().pick_folder();
                }
                if let Some(path) = &self.directory {
                    ui.label(path.display().to_string());
                }
                row(ui, "Bind address", &mut self.bind, "127.0.0.1:39701");
                row(
                    ui,
                    "Advertised address",
                    &mut self.advert,
                    "Optional reachable IP and port",
                );
                row(
                    ui,
                    "Bootstrap peer",
                    &mut self.seed,
                    "Optional connection code",
                );
                row(
                    ui,
                    "Allow wallet identity",
                    &mut self.allowed,
                    "Optional ID from the wallet client",
                );
                ui.checkbox(&mut self.public, "Accept network peers");
                ui.label("Node identity password");
                self.credentials(ui);
                if ui.button("Start node").clicked() {
                    match self.launch() {
                        Ok(config) => {
                            let pass = self.secret();
                            self.submit(Job::Start(config, pass));
                        }
                        Err(error) => self.notify(error.to_string(), true),
                    }
                }
            }
        });
        ui.collapsing("Wallet endpoint",|ui| {
            if let Some(identity)=self.profile["connectionIdentity"].as_str(){ui.add(egui::Label::new(identity).wrap());if ui.button("Copy this wallet’s connection identity").clicked(){ui.ctx().copy_text(identity.to_owned());}}
            ui.label("Connection identity password");self.credentials(ui);
            if ui.button("Create or unlock connection identity").clicked(){self.authenticate(json!({"op":"connection-identity"}));}
            row(ui,"Name",&mut self.node_name,"Wallet endpoint");
            row(ui,"Address",&mut self.endpoint,"IP address and port");
            row(ui,"Fingerprint",&mut self.fingerprint,"128 hexadecimal characters");
            if ui.button("Connect to wallet endpoint").clicked(){self.request(json!({"op":"connect-node","name":if self.node_name.trim().is_empty(){"Wallet endpoint"}else{self.node_name.trim()},"endpoint":self.endpoint.trim(),"fingerprint":self.fingerprint.trim()}));}
        });
        for row in self.profile["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            ui.horizontal_wrapped(|ui| {
                ui.label(row["name"].as_str().unwrap_or("Wallet endpoint"));
                ui.monospace(row["endpoint"].as_str().unwrap_or_default());
                if ui.small_button("Use").clicked() {
                    self.request(json!({"op":"use-node","id":row["id"]}));
                }
                if ui.small_button("Remove").clicked() {
                    self.request(json!({"op":"remove-node","id":row["id"]}));
                }
            });
        }
    }

    fn launch(&self) -> RunResult<Launch> {
        let network = Network::named(&self.network)?;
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

    fn mining(&mut self, ui: &mut egui::Ui) {
        ui.heading("Mining");
        ui.label("CPU · 64 MiB of working memory per worker");
        row(
            ui,
            "Reward address",
            &mut self.reward,
            "Cairn receiving address",
        );
        if let Some(address) = self.profile["address"].as_str()
            && ui.button("Use this wallet's address").clicked()
        {
            self.reward = address.into();
        }
        ui.horizontal(|ui| {
            ui.label("CPU workers");
            ui.add(egui::DragValue::new(&mut self.workers).range(1..=64));
            ui.label("Memory budget (MiB)");
            ui.add(egui::DragValue::new(&mut self.memory).range(64..=4096));
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.local.is_some(), egui::Button::new("Start mining"))
                .clicked()
            {
                self.submit(Job::Mine(
                    self.reward.trim().to_owned(),
                    self.workers,
                    self.memory,
                ));
            }
            if ui.button("Stop mining").clicked() {
                self.submit(Job::StopMining);
            }
        });
        if self.local.is_none() {
            ui.label("Start a local node on this network to mine.");
        }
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
        context.set_theme(match self.theme {
            1 => egui::ThemePreference::Light,
            2 => egui::ThemePreference::Dark,
            _ => egui::ThemePreference::System,
        });
        if context.input(|input| !input.events.is_empty()) {
            self.last_action = Instant::now();
        }
        if !self.busy
            && self.profile["locked"] == false
            && self.last_action.elapsed() > Duration::from_secs(300)
        {
            self.request(json!({"op":"lock"}));
            self.wallet = Value::Null;
            self.review = Value::Null;
        }
        if !self.busy && self.last_refresh.elapsed() > Duration::from_secs(3) {
            self.last_refresh = Instant::now();
            self.submit(Job::Refresh);
        }
        context.request_repaint_after(Duration::from_millis(250));
        egui::Panel::top("header").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Cairn");
                ui.label(&self.network);
                ui.label(if self.node["state"] == "connected" {
                    "● Connected"
                } else {
                    "○ Disconnected"
                });
                if let Some(height) = self.node["chain"]["height"].as_u64() {
                    ui.label(format!("Height {height}"));
                }
                if ui
                    .small_button(if self.hidden {
                        "Show amounts"
                    } else {
                        "Hide amounts"
                    })
                    .clicked()
                {
                    self.hidden = !self.hidden;
                }
                if self.profile["locked"] == false && ui.small_button("Lock").clicked() {
                    self.request(json!({"op":"lock"}));
                    self.wallet = Value::Null;
                    self.review = Value::Null;
                }
                if self.busy {
                    ui.spinner();
                }
            });
            for status in self
                .mining
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| row["running"] == true)
            {
                ui.label(format!(
                    "{} mining  •  {} s  •  {} proofs  •  {} accepted",
                    status["network"].as_str().unwrap_or_default(),
                    status["seconds"],
                    status["attempts"],
                    status["accepted"]
                ));
            }
        });
        egui::Panel::left("navigation")
            .default_size(122.0)
            .show(ui, |ui| {
                for (page, name) in [
                    (Page::Overview, "Overview"),
                    (Page::Activity, "Activity"),
                    (Page::Wallets, "Wallets"),
                    (Page::Network, "Network"),
                    (Page::Mining, "Mining"),
                    (Page::Settings, "Settings"),
                ] {
                    ui.selectable_value(&mut self.page, page, name);
                }
            });
        egui::Panel::bottom("messages").show(ui, |ui| {
            if let Some((time, message, error)) = &self.notice
                && time.elapsed() < Duration::from_secs(7)
            {
                ui.colored_label(
                    if *error {
                        Color32::LIGHT_RED
                    } else {
                        Color32::from_rgb(55, 163, 113)
                    },
                    message,
                );
            } else {
                ui.label(" ");
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.set_max_width(840.0);
                ui.add_enabled_ui(!self.busy, |ui| match self.page {
                    Page::Overview => self.overview(ui),
                    Page::Activity => self.activity(ui),
                    Page::Wallets => self.wallets(ui),
                    Page::Network => self.network(ui),
                    Page::Mining => self.mining(ui),
                    Page::Settings => {
                        ui.heading("Settings");
                        ui.horizontal(|ui| {
                            ui.label("Appearance");
                            ui.selectable_value(&mut self.theme, 0, "System");
                            ui.selectable_value(&mut self.theme, 1, "Light");
                            ui.selectable_value(&mut self.theme, 2, "Dark");
                        });
                        ui.label("Wallets lock after five minutes of inactivity.");
                        if ui.button("Choose wallet directory").clicked()
                            && let Some(path) = rfd::FileDialog::new().pick_folder()
                        {
                            self.request(json!({"op":"wallet-directory","path":path}));
                        }
                    }
                });
            });
        });
        if self.smoke_test && self.profile["network"] == "regtest" && self.profile["locked"] == true
        {
            if std::fs::write(self.root.join("startup-verified"), b"regtest locked\n").is_ok() {
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.smoke_test = false;
        }
    }
}

fn row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(label);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
}
fn amount_label(value: &Value) -> String {
    value
        .as_str()
        .and_then(|amount| amount.parse::<u64>().ok())
        .map_or_else(
            || "Unavailable".into(),
            |amount| format!("{}.{:08}", amount / 100_000_000, amount % 100_000_000),
        )
}
fn qr(ui: &mut egui::Ui, data: &str) {
    let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else {
        return;
    };
    let width = code.width();
    let side = (ui.available_width().min(230.0) / (width + 8) as f32)
        .floor()
        .max(1.0);
    let (rect, _) = ui.allocate_exact_size(
        egui::Vec2::splat(side * (width + 8) as f32),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                let start = rect.min + egui::vec2((x + 4) as f32 * side, (y + 4) as f32 * side);
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(start, egui::Vec2::splat(side)),
                    0.0,
                    Color32::BLACK,
                );
            }
        }
    }
}

fn main() -> eframe::Result {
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
            ArcIcon::create(rgba.into_raw(), width, height)
        });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Cairn Wallet")
        .with_inner_size([1060.0, 760.0])
        .with_min_inner_size([690.0, 520.0]);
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

struct ArcIcon;
impl ArcIcon {
    fn create(rgba: Vec<u8>, width: u32, height: u32) -> std::sync::Arc<egui::IconData> {
        std::sync::Arc::new(egui::IconData {
            rgba,
            width,
            height,
        })
    }
}
