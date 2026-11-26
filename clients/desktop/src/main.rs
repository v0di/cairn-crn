#![forbid(unsafe_code)]

mod design;
mod scan;

use std::{
    env,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use cairn_rust::{
    RunResult, now, rpc, store,
    wallet_client::{self, Workspace},
};
use design::{Action, Skin};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Stroke, Ui, vec2};
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Page {
    Overview,
    Activity,
    Wallets,
    Network,
    Settings,
    Send,
    Receive,
    Scan,
    Inbox,
}

const NAV: [(Page, &str, &str); 5] = [
    (Page::Overview, "▦", "Overview"),
    (Page::Activity, "≋", "Activity"),
    (Page::Wallets, "◫", "Wallets"),
    (Page::Network, "◎", "Network"),
    (Page::Settings, "⚙", "Settings"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Create,
    Restore,
    Open,
}

enum Job {
    Open(String),
    Call(Value, Zeroizing<Vec<u8>>),
    Existing(String, PathBuf, Zeroizing<Vec<u8>>),
    Restore(String, PathBuf, Zeroizing<Vec<u8>>),
    Backup(PathBuf, Zeroizing<Vec<u8>>),
    Node(String, PathBuf),
    QrImage(PathBuf),
}

struct Work {
    stamp: u64,
    name: &'static str,
    job: Job,
}
struct Answer {
    stamp: u64,
    name: &'static str,
    result: Result<Value, String>,
}

fn execute(state: &mut Option<Workspace>, base: &Path, job: Job) -> RunResult<Value> {
    if let Job::Open(network) = &job {
        let mut opened = Workspace::open(base, network, true)?;
        let view = opened.execute(json!({"op":"workspace"}), &[])?;
        *state = Some(opened);
        return Ok(view);
    }
    let service = state.as_mut().ok_or("workspace-unavailable")?;
    match job {
        Job::Call(value, secret) => service.execute(value, &secret),
        Job::Existing(name, file, secret) => service.open_file(&name, &file, &secret),
        Job::Restore(name, file, secret) => {
            let backup = rpc::bounded(&file, 4096)?;
            service.execute(
                json!({"op":"restore-wallet","name":name,"envelope":STANDARD.encode(backup)}),
                &secret,
            )
        }
        Job::Backup(file, secret) => {
            let response = service.execute(json!({"op":"backup"}), &secret)?;
            let data = STANDARD.decode(
                response["envelope"]
                    .as_str()
                    .ok_or("wallet-backup-format")?,
            )?;
            store::write_new(&file, &data)?;
            Ok(json!({}))
        }
        Job::Node(name, directory) => service.attach_local(&name, &directory),
        Job::QrImage(file) => Ok(json!({"payload":scan::file(&file)?})),
        Job::Open(_) => unreachable!(),
    }
}

struct Motion {
    start: Instant,
    opening: bool,
    wallet: Option<Value>,
}

struct Cairn {
    base: PathBuf,
    incoming: Receiver<Answer>,
    outgoing: SyncSender<Work>,
    generation: u64,
    busy: Option<&'static str>,
    wallet: Value,
    node: Value,
    wallet_view: Value,
    history: Value,
    page: Page,
    filter: usize,
    query: String,
    selected_transaction: Option<Value>,
    history_loaded: bool,
    network: String,
    appearance: String,
    reduced_motion: bool,
    hidden: bool,
    password: String,
    reveal: bool,
    focus_password: bool,
    motion: Option<Motion>,
    setup: Option<Setup>,
    selected_file: Option<PathBuf>,
    name: String,
    node_name: String,
    invite: String,
    reviewed_invite: Zeroizing<String>,
    issued_invite: Zeroizing<String>,
    invite_expires: u64,
    referral: Value,
    recipient: String,
    amount: String,
    review: Value,
    outcome: Value,
    scan_value: String,
    inbox: Value,
    error: Option<String>,
    toast: Option<(&'static str, Instant)>,
    fresh: Option<u64>,
    next_refresh: Instant,
    confirm_remove: Option<(String, String)>,
}

impl Cairn {
    fn new(base: PathBuf) -> Self {
        let (outgoing, pending) = mpsc::sync_channel::<Work>(2);
        let (completed, incoming) = mpsc::channel();
        let private = base.clone();
        thread::spawn(move || {
            let mut workspace = None;
            while let Ok(work) = pending.recv() {
                let result = execute(&mut workspace, &private, work.job)
                    .map_err(|error| wallet_client::public_error(&error.to_string()).to_owned());
                if completed
                    .send(Answer {
                        stamp: work.stamp,
                        name: work.name,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut result = Self {
            appearance: wallet_client::appearance(&base).into(),
            base,
            incoming,
            outgoing,
            generation: 1,
            busy: None,
            wallet: Value::Null,
            node: Value::Null,
            wallet_view: Value::Null,
            history: Value::Null,
            page: Page::Overview,
            filter: 0,
            query: String::new(),
            selected_transaction: None,
            history_loaded: false,
            network: "regtest".into(),
            reduced_motion: false,
            hidden: false,
            password: String::new(),
            reveal: false,
            focus_password: false,
            motion: None,
            setup: None,
            selected_file: None,
            name: String::new(),
            node_name: String::new(),
            invite: String::new(),
            reviewed_invite: Zeroizing::default(),
            issued_invite: Zeroizing::default(),
            invite_expires: 0,
            referral: Value::Null,
            recipient: String::new(),
            amount: String::new(),
            review: Value::Null,
            outcome: Value::Null,
            scan_value: String::new(),
            inbox: Value::Null,
            error: None,
            toast: None,
            fresh: None,
            next_refresh: Instant::now(),
            confirm_remove: None,
        };
        result.launch("workspace", Job::Open(result.network.clone()));
        result
    }

    fn launch(&mut self, name: &'static str, job: Job) {
        if self.busy.is_some() {
            return;
        }
        match self.outgoing.try_send(Work {
            stamp: self.generation,
            name,
            job,
        }) {
            Ok(()) => {
                self.busy = Some(name);
                if !matches!(name, "wallet-view" | "node-status") {
                    self.error = None;
                }
            }
            Err(_) => self.error = Some("workspace-busy".into()),
        }
    }

    fn call(&mut self, name: &'static str, request: Value) {
        self.launch(name, Job::Call(request, Zeroizing::default()));
    }

    fn secret(&mut self) -> Zeroizing<Vec<u8>> {
        self.reveal = false;
        let result = Zeroizing::new(self.password.as_bytes().to_vec());
        self.password.zeroize();
        self.scan_value.zeroize();
        self.query.zeroize();
        self.issued_invite.zeroize();
        result
    }

    fn protected(&mut self, name: &'static str, request: Value) {
        let secret = self.secret();
        self.launch(name, Job::Call(request, secret));
    }

    fn clear_data(&mut self) {
        self.wallet["address"] = Value::Null;
        self.wallet["locked"] = json!(true);
        self.wallet["uncertain"] = Value::Null;
        self.wallet_view = Value::Null;
        self.history = Value::Null;
        self.selected_transaction = None;
        self.history_loaded = false;
        self.review = Value::Null;
        self.outcome = Value::Null;
        self.recipient.zeroize();
        self.amount.zeroize();
        self.password.zeroize();
        self.scan_value.zeroize();
        self.query.zeroize();
        self.fresh = None;
        self.reveal = false;
    }

    fn unlocked(&self) -> bool {
        let open = self.wallet["locked"] == false && self.motion.is_none();
        open && self.wallet["address"].is_string()
    }

    fn lock(&mut self) {
        let animated = self.unlocked() && !self.reduced_motion;
        self.generation = self.generation.wrapping_add(1);
        self.clear_data();
        self.page = Page::Overview;
        self.busy = None;
        self.call("lock", json!({"op":"lock"}));
        self.focus_password = true;
        self.motion = animated.then(|| Motion {
            start: Instant::now(),
            opening: false,
            wallet: None,
        });
    }

    fn change_network(&mut self, wanted: String) {
        if self.busy.is_some() || wanted == self.network {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.clear_data();
        self.motion = None;
        self.wallet = Value::Null;
        self.node = Value::Null;
        self.network = wanted.clone();
        self.launch("workspace", Job::Open(wanted));
    }

    fn refresh(&mut self) {
        if self.unlocked() {
            self.call("wallet-view", json!({"op":"wallet-view","history":true}));
        } else {
            self.call("node-status", json!({"op":"node-status"}));
        }
    }

    fn accept(&mut self, answer: Answer) {
        if answer.stamp != self.generation {
            return;
        }
        self.busy = None;
        let value = match answer.result {
            Ok(value) => value,
            Err(error) => {
                if matches!(answer.name, "wallet-view" | "node-status") {
                    self.node["state"] = json!("disconnected");
                } else {
                    self.error = Some(error);
                    self.focus_password = answer.name == "unlock";
                }
                return;
            }
        };
        match answer.name {
            "workspace" | "select-wallet" | "remove-wallet" | "create-wallet"
            | "restore-wallet" | "existing" => {
                self.clear_data();
                self.wallet = value;
                self.setup = None;
                self.selected_file = None;
                self.focus_password = true;
                self.page = Page::Overview;
                self.next_refresh = Instant::now();
            }
            "unlock" => {
                self.focus_password = false;
                if self.reduced_motion {
                    self.wallet = value;
                    self.next_refresh = Instant::now();
                } else {
                    self.motion = Some(Motion {
                        start: Instant::now(),
                        opening: true,
                        wallet: Some(value),
                    });
                }
            }
            "lock" | "rename-wallet" => self.wallet = value,
            "wallet-view" => {
                if self.unlocked() {
                    self.node["state"] = json!("connected");
                    self.fresh = Some(now());
                    if self.history.is_null() || self.history["tip"] != value["history"]["tip"] {
                        self.history = value["history"].clone();
                        self.history_loaded = true;
                    }
                    self.wallet_view = value;
                }
            }
            "history" => {
                self.history = value;
                self.history_loaded = true;
            }
            "node-status" | "reconnect" => self.node = value,
            "test-node" => {
                self.toast = Some(("Saved node verified", Instant::now()));
            }
            "pair-node" | "use-node" | "remove-node" | "rename-node" | "local-node" => {
                self.referral = Value::Null;
                self.invite.zeroize();
                self.reviewed_invite.zeroize();
                self.wallet = value;
                self.wallet_view = Value::Null;
                self.history = Value::Null;
                self.review = Value::Null;
                self.selected_transaction = None;
                self.node = Value::Null;
                self.fresh = None;
                self.next_refresh = Instant::now();
                self.toast = Some(("Node settings updated", Instant::now()));
            }
            "inspect-invitation" => self.referral = value,
            "issue-invitation" => {
                self.issued_invite = Zeroizing::new(string(&value, "invitation").to_owned());
                self.invite_expires = value["expires"].as_u64().unwrap_or_default();
            }
            "qr-image" => {
                self.scan_value = string(&value, "payload").to_owned();
                self.toast = Some(("QR image read", Instant::now()));
            }
            "validate-address" => {
                self.review = Value::Null;
                self.outcome = Value::Null;
                self.call("cancel", json!({"op":"cancel"}));
                self.recipient = string(&value, "address").to_owned();
                self.scan_value.zeroize();
                self.page = Page::Send;
            }
            "prepare" => {
                if value["funding"].is_object() {
                    self.error = Some(
                        if value["funding"]["singlePayment"].is_string() {
                            "wallet-input-limit"
                        } else {
                            "insufficient-funds"
                        }
                        .into(),
                    );
                } else {
                    self.review = value;
                }
            }
            "send" => {
                self.review = Value::Null;
                self.outcome = value;
                self.next_refresh = Instant::now();
            }
            "payment-status" | "rebroadcast" => {
                let acknowledged = answer.name == "rebroadcast"
                    || matches!(
                        value["state"].as_str(),
                        Some("mempool" | "confirmed" | "confirmed-pruned")
                    );
                self.outcome["state"] = if answer.name == "rebroadcast" {
                    json!("mempool")
                } else {
                    value["state"].clone()
                };
                if acknowledged {
                    self.outcome["uncertain"] = json!(false);
                    self.wallet["uncertain"] = Value::Null;
                }
                self.toast = Some(("Payment status checked", Instant::now()));
            }
            "backup" => self.toast = Some(("Encrypted backup saved", Instant::now())),
            "notifications" | "read-notifications" => self.inbox = value,
            _ => {}
        }
    }

    fn tick(&mut self, ui: &Ui) {
        while let Ok(answer) = self.incoming.try_recv() {
            self.accept(answer);
        }
        if ui.input(|input| input.viewport().minimized == Some(true))
            && (self.unlocked() || self.motion.as_ref().is_some_and(|motion| motion.opening))
        {
            self.lock();
        }
        if self
            .motion
            .as_ref()
            .is_some_and(|motion| motion.start.elapsed() >= Duration::from_millis(760))
            && let Some(wallet) = self.motion.take().and_then(|motion| motion.wallet)
        {
            self.wallet = wallet;
            self.next_refresh = Instant::now();
        }
        if self.busy.is_some() || self.motion.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if self.busy.is_none() && self.motion.is_none() && Instant::now() >= self.next_refresh {
            self.next_refresh = Instant::now() + Duration::from_secs(5);
            if self.wallet.is_object()
                && self.unlocked()
                && self.wallet["endpoint"].is_string()
                && self.review.is_null()
                && matches!(self.page, Page::Overview | Page::Activity)
            {
                self.refresh();
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        if self
            .toast
            .is_some_and(|(_, stamp)| stamp.elapsed() > Duration::from_secs(4))
        {
            self.toast = None;
        }
        if !ui.input(|input| input.focused) {
            self.reveal = false;
        }
    }

    fn navigate(&mut self, page: Page) {
        if page != Page::Network {
            self.issued_invite.zeroize();
        }
        self.page = page;
        self.error = None;
        if page == Page::Inbox {
            self.call("notifications", json!({"op":"notifications"}));
        }
        if page == Page::Network {
            self.call("node-status", json!({"op":"node-status"}));
        }
    }

    fn header(&mut self, ui: &mut Ui, skin: Skin, narrow: bool) {
        let body = |ui: &mut Ui, this: &mut Self| {
            let name = this.wallet["name"].as_str().unwrap_or("Choose wallet");
            let clipped: String = name.chars().take(if narrow { 12 } else { 27 }).collect();
            egui::ComboBox::from_id_salt("wallet-picker")
                .width(if narrow { 92. } else { 155. })
                .selected_text(clipped)
                .show_ui(ui, |ui| {
                    for row in entries(&this.wallet, "wallets") {
                        if ui
                            .selectable_label(row["active"] == true, string(&row, "name"))
                            .clicked()
                        {
                            this.call(
                                "select-wallet",
                                json!({"op":"select-wallet","id":row["id"]}),
                            );
                        }
                    }
                    if design::button(ui, skin, "Manage wallets", Action::Quiet).clicked() {
                        this.navigate(Page::Wallets);
                    }
                });
            let mut network = this.network.clone();
            egui::ComboBox::from_id_salt("network-picker")
                .width(73.)
                .selected_text(network_name(&network))
                .show_ui(ui, |ui| {
                    for n in ["regtest", "testnet", "mainnet"] {
                        ui.selectable_value(&mut network, n.to_owned(), network_name(n));
                    }
                });
            this.change_network(network);
            if !narrow {
                this.node_indicator(ui, skin);
            }
            if design::button(
                ui,
                skin,
                if narrow { "Notices" } else { "Notifications" },
                Action::Quiet,
            )
            .clicked()
            {
                this.navigate(Page::Inbox);
            }
            if this.unlocked() && design::button(ui, skin, "Lock", Action::Secondary).clicked() {
                this.lock();
            }
        };
        if narrow {
            design::brand(ui, skin);
            ui.horizontal_wrapped(|ui| body(ui, self));
        } else {
            ui.horizontal_wrapped(|ui| {
                design::brand(ui, skin);
                ui.add_space(9.0);
                body(ui, self);
            });
        }
    }

    fn node_indicator(&mut self, ui: &mut Ui, skin: Skin) {
        let (text, ink) = match self.node["state"].as_str() {
            Some("connected") => ("● Connected", skin.accent),
            Some("disconnected") => ("! Connection lost", skin.warning),
            _ => ("○ Node status", skin.muted),
        };
        if ui
            .add(egui::Button::new(RichText::new(text).color(ink)).frame(false))
            .clicked()
        {
            self.navigate(Page::Network);
        }
    }

    fn render(&mut self, ui: &mut Ui) {
        self.tick(ui);
        let dark = match self.appearance.as_str() {
            "dark" => true,
            "light" => false,
            _ => ui.ctx().system_theme() == Some(egui::Theme::Dark),
        };
        let skin = Skin::new(dark);
        skin.apply(ui);
        ui.painter().rect_filled(ui.max_rect(), 0, skin.paper);
        let small = ui.available_width() < 810.0;
        egui::Panel::top("wallet-context")
            .frame(
                Frame::new()
                    .fill(skin.raised)
                    .stroke(Stroke::new(1.0, skin.line))
                    .inner_margin(Margin::symmetric(13, 8)),
            )
            .show(ui, |ui| self.header(ui, skin, small));
        egui::Panel::left("sections")
            .exact_size(if small { 53.0 } else { 170.0 })
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(skin.raised)
                    .inner_margin(Margin::symmetric(7, 14)),
            )
            .show(ui, |ui| {
                for (page, symbol, title) in NAV {
                    if design::nav(ui, skin, symbol, title, small, page == self.page) {
                        self.navigate(page);
                    }
                }
            });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.page)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(1080.0);
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(width, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(width);
                                Frame::new()
                                    .inner_margin(Margin::symmetric(
                                        if small { 10 } else { 28 },
                                        19,
                                    ))
                                    .show(ui, |ui| self.content(ui, skin));
                            },
                        );
                    });
                });
        });
    }

    fn content(&mut self, ui: &mut Ui, skin: Skin) {
        if let Some((message, _)) = self.toast {
            ui.label(design::title(message, 14.).color(skin.accent));
        }
        if self.wallet.is_null() {
            design::card(ui, skin, |ui| {
                design::brand(ui, skin);
                if let Some(error) = &self.error {
                    ui.label(RichText::new(error_text(error)).color(skin.bad));
                    if design::button(ui, skin, "Try again", Action::Primary).clicked() {
                        self.launch("workspace", Job::Open(self.network.clone()));
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        design::hint(ui, skin, "Loading wallet workspace");
                    });
                }
            });
            return;
        }
        if matches!(
            self.page,
            Page::Wallets | Page::Settings | Page::Network | Page::Inbox
        ) {
            match self.page {
                Page::Wallets => self.wallets_page(ui, skin),
                Page::Settings => self.settings_page(ui, skin),
                Page::Network => self.network_page(ui, skin),
                _ => self.inbox_page(ui, skin),
            }
        } else if self.setup.is_some() || self.wallet["hasWallet"] != true {
            self.setup_page(ui, skin);
        } else if !self.unlocked() {
            self.lock_page(ui, skin);
        } else {
            match self.page {
                Page::Overview => self.overview(ui, skin),
                Page::Activity => self.activity(ui, skin, false),
                Page::Send => self.send_page(ui, skin),
                Page::Receive => self.receive(ui, skin),
                Page::Scan => self.scan(ui, skin),
                _ => {}
            }
        }
    }

    fn errors(&self, ui: &mut Ui, skin: Skin) {
        if let Some(error) = &self.error {
            ui.label(RichText::new(error_text(error)).color(skin.bad));
        }
    }

    fn begin_setup(&mut self, kind: Setup) {
        self.name.clear();
        self.password.zeroize();
        self.selected_file = None;
        self.setup = Some(kind);
        self.page = Page::Overview;
        self.error = None;
    }

    fn setup_page(&mut self, ui: &mut Ui, skin: Skin) {
        design::card(ui, skin, |ui| {
            let Some(mode) = self.setup else {
                design::dialog_heading(ui, "Set up your wallet");
                design::hint(ui, skin, format!("{} network", network_name(&self.network)));
                ui.add_space(5.);
                for (kind, action, details) in [
                    (
                        Setup::Create,
                        "Create wallet",
                        "Create a new encrypted wallet on this device.",
                    ),
                    (
                        Setup::Restore,
                        "Restore wallet",
                        "Import an encrypted Cairn wallet backup.",
                    ),
                    (
                        Setup::Open,
                        "Open existing wallet",
                        "Add an existing wallet file to your list.",
                    ),
                ] {
                    if design::button(
                        ui,
                        skin,
                        action,
                        if kind == Setup::Create {
                            Action::Primary
                        } else {
                            Action::Secondary
                        },
                    )
                    .clicked()
                    {
                        self.begin_setup(kind);
                    }
                    design::hint(ui, skin, details);
                }
                if design::button(ui, skin, "Node setup", Action::Quiet).clicked() {
                    self.navigate(Page::Network);
                }
                return;
            };
            design::dialog_heading(
                ui,
                match mode {
                    Setup::Create => "Create wallet",
                    Setup::Restore => "Restore wallet",
                    Setup::Open => "Open existing wallet",
                },
            );
            design::hint(ui, skin, network_name(&self.network));
            design::entry(ui, "Wallet name", "e.g. Personal", &mut self.name);
            if mode != Setup::Create {
                if design::button(
                    ui,
                    skin,
                    if mode == Setup::Restore {
                        "Choose encrypted backup"
                    } else {
                        "Choose wallet file"
                    },
                    Action::Secondary,
                )
                .clicked()
                {
                    self.selected_file = rfd::FileDialog::new()
                        .add_filter("Cairn wallet", &["wallet"])
                        .pick_file();
                }
                if let Some(file) = &self.selected_file {
                    design::hint(
                        ui,
                        skin,
                        file.file_name().unwrap_or_default().to_string_lossy(),
                    );
                }
            }
            design::password(ui, skin, &mut self.password, &mut self.reveal);
            design::hint(
                ui,
                skin,
                "Use the password for the selected wallet. New wallets need at least eight bytes.",
            );
            self.errors(ui, skin);
            ui.horizontal_wrapped(|ui| {
                let ready = self.busy.is_none()
                    && !self.name.trim().is_empty()
                    && !self.password.is_empty()
                    && (mode == Setup::Create || self.selected_file.is_some());
                if ui
                    .add_enabled_ui(ready, |ui| {
                        design::button(
                            ui,
                            skin,
                            if mode == Setup::Create {
                                "Create wallet"
                            } else {
                                "Verify wallet"
                            },
                            Action::Primary,
                        )
                    })
                    .inner
                    .clicked()
                {
                    let name = self.name.clone();
                    let pass = self.secret();
                    match (mode, self.selected_file.clone()) {
                        (Setup::Create, _) => self.launch(
                            "create-wallet",
                            Job::Call(json!({"op":"create-wallet","name":name}), pass),
                        ),
                        (Setup::Restore, Some(path)) => {
                            self.launch("restore-wallet", Job::Restore(name, path, pass))
                        }
                        (Setup::Open, Some(path)) => {
                            self.launch("existing", Job::Existing(name, path, pass))
                        }
                        _ => {}
                    }
                }
                if self.busy.is_some() {
                    ui.spinner();
                }
                if design::button(ui, skin, "Cancel", Action::Quiet).clicked() {
                    self.setup = None;
                    self.password.zeroize();
                }
            });
        });
    }

    fn lock_page(&mut self, ui: &mut Ui, skin: Skin) {
        design::card(ui, skin, |ui| {
            ui.set_max_width(480.);
            let phase = self
                .motion
                .as_ref()
                .map_or(1., |m| m.start.elapsed().as_secs_f32() / 0.76);
            let opening = self.motion.as_ref().is_some_and(|m| m.opening);
            design::vault(ui, skin, phase.clamp(0., 1.), opening);
            design::dialog_heading(
                ui,
                if opening {
                    "Wallet unlocked"
                } else {
                    "Wallet locked"
                },
            );
            design::hint(
                ui,
                skin,
                format!(
                    "{} · {}",
                    string(&self.wallet, "name"),
                    network_name(&self.network)
                ),
            );
            if entries(&self.wallet, "wallets").len() > 1
                && design::button(ui, skin, "Switch wallet", Action::Quiet).clicked()
            {
                self.navigate(Page::Wallets);
            }
            let _ = ui.add_enabled_ui(self.motion.is_none() && self.busy.is_none(), |ui| {
                let field = design::password(ui, skin, &mut self.password, &mut self.reveal);
                if self.focus_password {
                    field.request_focus();
                    self.focus_password = false;
                }
                self.errors(ui, skin);
                let enter = (field.has_focus() || field.lost_focus())
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if (design::button(ui, skin, "Unlock", Action::Primary).clicked() || enter)
                    && !self.password.is_empty()
                {
                    self.protected("unlock", json!({"op":"unlock"}));
                }
            });
            if self.busy.is_some() || opening {
                ui.spinner();
            }
        });
    }

    fn overview(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Account overview");
        design::card(ui, skin, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(design::title("Available to spend", 16.));
                if design::button(
                    ui,
                    skin,
                    if self.hidden {
                        "Show balances"
                    } else {
                        "Hide balances"
                    },
                    Action::Quiet,
                )
                .clicked()
                {
                    self.hidden = !self.hidden;
                }
            });
            design::balance(
                ui,
                skin,
                &shown(&self.wallet_view["balance"], "spendable", self.hidden),
                true,
            );
            design::hint(
                ui,
                skin,
                self.fresh.map_or_else(
                    || "Balance unavailable".into(),
                    |at| format!("Updated {} sec ago", now().saturating_sub(at)),
                ),
            );
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (label, key) in [
                    ("Confirmed", "confirmed"),
                    ("Pending", "unconfirmed"),
                    ("Immature", "immature"),
                    ("Reserved", "reserved"),
                ] {
                    ui.vertical(|ui| {
                        design::hint(ui, skin, label);
                        design::balance(
                            ui,
                            skin,
                            &shown(&self.wallet_view["balance"], key, self.hidden),
                            false,
                        );
                    });
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if design::button(ui, skin, "Send", Action::Primary).clicked() {
                self.navigate(Page::Send);
            }
            if design::button(ui, skin, "Receive", Action::Secondary).clicked() {
                self.navigate(Page::Receive);
            }
            if design::button(ui, skin, "Scan or paste", Action::Secondary).clicked() {
                self.navigate(Page::Scan);
            }
        });
        if self.wallet["endpoint"].is_null() || self.node["state"] == "disconnected" {
            design::card(ui, skin, |ui| {
                ui.label(
                    design::title(
                        if self.wallet["endpoint"].is_null() {
                            "No node selected"
                        } else {
                            "Connection lost"
                        },
                        16.,
                    )
                    .color(skin.warning),
                );
                design::hint(
                    ui,
                    skin,
                    "Connect a node to load the balance and submit payments.",
                );
                if design::button(ui, skin, "Open network", Action::Secondary).clicked() {
                    self.navigate(Page::Network);
                }
            });
        }
        self.activity(ui, skin, true);
    }

    fn wallets_page(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Wallets");
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [
                (Setup::Create, "Create"),
                (Setup::Restore, "Restore"),
                (Setup::Open, "Open existing"),
            ] {
                if design::button(ui, skin, label, Action::Secondary).clicked() {
                    self.begin_setup(kind);
                }
            }
        });
        let mut rows = entries(&self.wallet, "wallets");
        rows.sort_by_key(|row| row["active"] != true);
        for row in rows {
            design::card(ui, skin, |ui| {
                let active = row["active"] == true;
                ui.label(design::title(string(&row, "name"), 18.));
                design::hint(
                    ui,
                    skin,
                    if active {
                        "Active · Encrypted"
                    } else {
                        "Encrypted"
                    },
                );
                ui.horizontal_wrapped(|ui| {
                    if design::button(
                        ui,
                        skin,
                        if active {
                            "Open wallet"
                        } else {
                            "Switch to wallet"
                        },
                        Action::Secondary,
                    )
                    .clicked()
                    {
                        if active {
                            self.navigate(Page::Overview);
                            self.focus_password = true;
                        } else {
                            self.call(
                                "select-wallet",
                                json!({"op":"select-wallet","id":row["id"]}),
                            );
                        }
                    }
                    if design::button(ui, skin, "Remove from list", Action::Destructive).clicked() {
                        self.confirm_remove =
                            Some((string(&row, "id").into(), string(&row, "name").into()));
                    }
                });
                if active {
                    design::entry(ui, "New name", string(&row, "name"), &mut self.name);
                    if design::button(ui, skin, "Save name", Action::Quiet).clicked() {
                        self.call(
                            "rename-wallet",
                            json!({"op":"rename-wallet","id":row["id"],"name":self.name}),
                        );
                    }
                    if self.unlocked() {
                        design::password(ui, skin, &mut self.password, &mut self.reveal);
                        if design::button(ui, skin, "Save encrypted backup", Action::Secondary)
                            .clicked()
                            && let Some(file) = rfd::FileDialog::new()
                                .set_file_name("cairn-backup.wallet")
                                .save_file()
                        {
                            let secret = self.secret();
                            self.launch("backup", Job::Backup(file, secret));
                        }
                    }
                }
            });
        }
        if let Some((id, label)) = self.confirm_remove.clone() {
            design::card(ui, skin, |ui| {
                ui.label(design::title(
                    format!("Remove {label} from this list?"),
                    18.,
                ));
                design::hint(
                    ui,
                    skin,
                    "The encrypted wallet file remains on disk. You can open it again with the password.",
                );
                design::password(ui, skin, &mut self.password, &mut self.reveal);
                if design::button(ui, skin, "Confirm removal", Action::Destructive).clicked() {
                    self.protected("remove-wallet", json!({"op":"remove-wallet","id":id}));
                    self.confirm_remove = None;
                }
                if design::button(ui, skin, "Cancel", Action::Quiet).clicked() {
                    self.confirm_remove = None;
                }
            });
        }
        self.errors(ui, skin);
    }

    fn network_page(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Network");
        design::card(ui, skin, |ui| {
            ui.label(design::title(network_name(&self.network), 20.));
            self.node_indicator(ui, skin);
            if let Some(height) = self.node["chain"]["height"].as_u64() {
                design::hint(ui, skin, format!("Node chain height {height}"));
            }
            if let Some(time) = self.node["lastContact"].as_u64() {
                design::hint(
                    ui,
                    skin,
                    format!("Last contact {} sec ago", now().saturating_sub(time)),
                );
            }
            if design::button(ui, skin, "Reconnect", Action::Secondary).clicked() {
                self.call("reconnect", json!({"op":"reconnect"}));
            }
            if entries(&self.wallet, "nodes")
                .iter()
                .any(|row| row["active"] == true && row["local"] == true)
                && design::button(ui, skin, "Pair my phone", Action::Secondary).clicked()
            {
                self.call("issue-invitation", json!({"op":"issue-invitation"}));
            }
        });
        if !self.issued_invite.is_empty() {
            let remaining = self.invite_expires.saturating_sub(now());
            if remaining == 0 {
                self.issued_invite.zeroize();
            } else {
                design::card(ui, skin, |ui| {
                    ui.label(design::title("Pair my phone", 20.));
                    design::hint(
                        ui,
                        skin,
                        format!("Scan in Cairn on your phone. Expires in {remaining} seconds."),
                    );
                    ui.vertical_centered(|ui| design::qr(ui, self.issued_invite.as_str()));
                    if design::button(ui, skin, "Hide code", Action::Quiet).clicked() {
                        self.issued_invite.zeroize();
                    }
                });
            }
        }
        for row in entries(&self.wallet, "nodes") {
            design::card(ui, skin, |ui| {
                ui.label(design::title(string(&row, "name"), 16.));
                design::hint(
                    ui,
                    skin,
                    format!(
                        "{} · {}",
                        string(&row, "endpoint"),
                        if row["active"] == true {
                            "Selected"
                        } else {
                            "Saved"
                        }
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    if design::button(ui, skin, "Use this node", Action::Secondary).clicked() {
                        self.call("use-node", json!({"op":"use-node","id":row["id"]}));
                    }
                    if design::button(ui, skin, "Test connection", Action::Quiet).clicked() {
                        self.call("test-node", json!({"op":"test-node","id":row["id"]}));
                    }
                    if design::button(ui, skin, "Remove node", Action::Quiet).clicked() {
                        self.call("remove-node", json!({"op":"remove-node","id":row["id"]}));
                    }
                });
            });
        }
        design::card(ui, skin, |ui| {
            ui.label(design::title("Add a node", 20.));
            design::entry(ui, "Node name", "e.g. Home node", &mut self.node_name);
            if design::button(ui, skin, "Choose local node profile", Action::Secondary).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                let name = if self.node_name.trim().is_empty() {
                    "Local node".to_owned()
                } else {
                    self.node_name.clone()
                };
                self.launch("local-node", Job::Node(name, path));
            }
            design::entry(
                ui,
                "Pairing invitation",
                "Paste the code from your node",
                &mut self.invite,
            );
            if design::button(ui, skin, "Inspect invitation", Action::Secondary).clicked() {
                self.inspect_invitation();
            }
            if self.referral.is_object() && self.invite.trim() == self.reviewed_invite.as_str() {
                design::data_label(ui, skin, "Endpoint", string(&self.referral, "address"));
                design::data_label(
                    ui,
                    skin,
                    "Identity fingerprint",
                    string(&self.referral, "fingerprint"),
                );
                design::hint(ui, skin, string(&self.referral, "network"));
                if design::button(ui, skin, "Confirm pairing", Action::Primary).clicked() {
                    self.call("pair-node", json!({"op":"pair-node","name":self.node_name,"invitation":self.reviewed_invite.as_str()}));
                }
            }
            self.errors(ui, skin);
        });
    }

    fn send_page(&mut self, ui: &mut Ui, skin: Skin) {
        if self.outcome.is_null() && self.wallet["uncertain"].is_string() {
            self.outcome = json!({"uncertain":true,"txid":self.wallet["uncertain"]});
        }
        design::dialog_heading(ui, "Send CRN");
        design::card(ui, skin, |ui| {
            design::hint(
                ui,
                skin,
                format!(
                    "{} · {}",
                    string(&self.wallet, "name"),
                    network_name(&self.network)
                ),
            );
            if self.outcome.is_object() {
                let id = string(&self.outcome, "txid").to_owned();
                let state = if self.outcome["uncertain"] == true {
                    "Outcome unknown"
                } else {
                    "Payment submitted"
                };
                ui.label(design::title(state, 21.));
                let node_status = match self.outcome["state"].as_str() {
                    Some("unknown") => Some("The selected node has no record of this transaction."),
                    Some("mempool") => Some("Awaiting confirmation"),
                    Some("confirmed" | "confirmed-pruned") => Some("Payment confirmed"),
                    _ => None,
                };
                if let Some(status) = node_status {
                    design::hint(ui, skin, status);
                }
                design::data_label(ui, skin, "Transaction ID", &id);
                if design::button(ui, skin, "Check status", Action::Secondary).clicked() {
                    self.call("payment-status", json!({"op":"payment-status","txid":id}));
                }
                if self.outcome["uncertain"] == true
                    && design::button(ui, skin, "Retry same transaction", Action::Quiet).clicked()
                {
                    self.call("rebroadcast", json!({"op":"rebroadcast","txid":id}));
                }
                if self.outcome["uncertain"] != true
                    && design::button(ui, skin, "New payment", Action::Quiet).clicked()
                {
                    self.outcome = Value::Null;
                    self.recipient.zeroize();
                    self.amount.zeroize();
                }
            } else if self.review.is_object() {
                ui.label(design::title("Review and authorize", 22.));
                for (caption, key) in [
                    ("Amount", "amount"),
                    ("Network fee", "fee"),
                    ("Total debit", "total"),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        design::hint(ui, skin, caption);
                        design::balance(ui, skin, &shown(&self.review, key, self.hidden), false);
                    });
                }
                let recipient = string(&self.review, "address").to_owned();
                design::data_label(ui, skin, "Recipient", &recipient);
                if design::button(ui, skin, "Copy recipient", Action::Quiet).clicked() {
                    ui.ctx().copy_text(recipient);
                    self.toast = Some(("Recipient copied", Instant::now()));
                }
                design::password(ui, skin, &mut self.password, &mut self.reveal);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled_ui(self.busy.is_none() && !self.password.is_empty(), |ui| {
                            design::button(ui, skin, "Authorize and send", Action::Primary)
                        })
                        .inner
                        .clicked()
                    {
                        self.protected(
                            "send",
                            json!({"op":"send","approval":self.review["approval"]}),
                        );
                    }
                    if design::button(ui, skin, "Edit details", Action::Secondary).clicked() {
                        self.call("cancel", json!({"op":"cancel"}));
                        self.review = Value::Null;
                        self.password.zeroize();
                    }
                });
            } else {
                design::hint(
                    ui,
                    skin,
                    format!(
                        "Available {} CRN",
                        shown(&self.wallet_view["balance"], "spendable", self.hidden)
                    ),
                );
                design::entry(
                    ui,
                    "Recipient address",
                    "Paste a Cairn address",
                    &mut self.recipient,
                );
                design::entry(ui, "Amount in CRN", "0.00", &mut self.amount);
                design::hint(ui, skin, "Review the network fee before authorizing.");
                if ui
                    .add_enabled_ui(
                        self.busy.is_none() && self.wallet["endpoint"].is_string(),
                        |ui| design::button(ui, skin, "Review payment", Action::Primary),
                    )
                    .inner
                    .clicked()
                {
                    self.call("prepare", json!({"op":"prepare","address":self.recipient.trim(),"amount":self.amount.trim()}));
                }
                if self.wallet["endpoint"].is_null() {
                    design::hint(ui, skin, "Connect a node to prepare this payment.");
                }
                if design::button(ui, skin, "Scan or paste", Action::Quiet).clicked() {
                    self.navigate(Page::Scan);
                }
            }
            if self.busy.is_some() {
                ui.spinner();
            }
            self.errors(ui, skin);
        });
    }

    fn receive(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Receive CRN");
        design::card(ui, skin, |ui| {
            design::hint(
                ui,
                skin,
                format!(
                    "{} · {}",
                    string(&self.wallet, "name"),
                    network_name(&self.network)
                ),
            );
            let address = string(&self.wallet, "address").to_owned();
            ui.vertical_centered(|ui| design::qr(ui, &address));
            design::data_label(ui, skin, "Receiving address", &address);
            if design::button(ui, skin, "Copy address", Action::Primary).clicked() {
                ui.ctx().copy_text(address);
                self.toast = Some(("Receiving address copied", Instant::now()));
            }
        });
    }

    fn scan(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Read a QR code");
        design::card(ui, skin, |ui| {
            design::hint(
                ui,
                skin,
                "Open a QR image or paste a Cairn address or node invitation.",
            );
            if design::button(ui, skin, "Open QR image", Action::Secondary).clicked()
                && self.busy.is_none()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("QR image", &["png", "jpg", "jpeg"])
                    .pick_file()
            {
                self.launch("qr-image", Job::QrImage(file));
            }
            design::entry(
                ui,
                "Decoded text",
                "Cairn address or node invitation",
                &mut self.scan_value,
            );
            if design::button(ui, skin, "Use as recipient", Action::Primary).clicked() {
                self.call(
                    "validate-address",
                    json!({"op":"validate-address","address":self.scan_value.trim()}),
                );
            }
            if design::button(ui, skin, "Review node invitation", Action::Secondary).clicked() {
                self.invite = self.scan_value.trim().to_owned();
                self.page = Page::Network;
                self.inspect_invitation();
                self.scan_value.zeroize();
            }
            self.errors(ui, skin);
        });
    }

    fn inspect_invitation(&mut self) {
        if self.busy.is_none() {
            self.reviewed_invite = Zeroizing::new(self.invite.trim().to_owned());
            self.referral = Value::Null;
            self.call(
                "inspect-invitation",
                json!({"op":"inspect-invitation","invitation":self.reviewed_invite.as_str()}),
            );
        }
    }

    fn activity(&mut self, ui: &mut Ui, skin: Skin, recent: bool) {
        if !recent {
            design::dialog_heading(ui, "Activity");
            if let Some(row) = self.selected_transaction.clone() {
                design::card(ui, skin, |ui| {
                    if design::button(ui, skin, "Back to activity", Action::Quiet).clicked() {
                        self.selected_transaction = None;
                    }
                    ui.label(design::title(direction(&row), 24.));
                    design::balance(ui, skin, &shown(&row, "net", self.hidden), true);
                    design::hint(
                        ui,
                        skin,
                        format!("{} · {}", network_name(&self.network), confirmation(&row)),
                    );
                    design::hint(ui, skin, activity_date(&row));
                    design::data_label(ui, skin, "Transaction ID", string(&row, "txid"));
                    if design::button(ui, skin, "Copy ID", Action::Secondary).clicked() {
                        ui.ctx().copy_text(string(&row, "txid").to_owned());
                        self.toast = Some(("Transaction ID copied", Instant::now()));
                    }
                });
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for (value, title) in [(0, "All"), (1, "Sent"), (2, "Received")] {
                    ui.selectable_value(&mut self.filter, value, title);
                }
                if design::button(ui, skin, "Refresh", Action::Quiet).clicked() {
                    self.refresh();
                }
            });
            design::entry(
                ui,
                "Search transaction ID",
                "Full or partial identifier",
                &mut self.query,
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(design::title("Recent activity", 22.));
                if design::button(ui, skin, "View activity", Action::Quiet).clicked() {
                    self.navigate(Page::Activity);
                }
            });
        }
        let mut rows = entries(&self.history, "entries");
        if recent {
            rows.truncate(4);
        } else {
            let query = self.query.trim().to_ascii_lowercase();
            rows.retain(|row| {
                let sent = string(row, "net").starts_with('-');
                (self.filter == 0 || (self.filter == 1) == sent)
                    && string(row, "txid").contains(&query)
            });
        }
        design::card(ui, skin, |ui| {
            if rows.is_empty() {
                design::hint(
                    ui,
                    skin,
                    if !self.history_loaded {
                        "Activity is unavailable until the node reports history."
                    } else if self.query.is_empty() && self.filter == 0 {
                        "No confirmed activity yet."
                    } else {
                        "No transactions match these filters."
                    },
                );
            }
            if ui.available_width() >= 510. && !rows.is_empty() {
                egui::Grid::new(("activity-table", recent))
                    .num_columns(5)
                    .spacing([16., 8.])
                    .striped(true)
                    .show(ui, |ui| {
                        for title in [
                            "Date (UTC)",
                            "Type",
                            "Transaction",
                            "Amount (CRN)",
                            "Status",
                        ] {
                            design::hint(ui, skin, title);
                        }
                        ui.end_row();
                        for row in &rows {
                            design::hint(ui, skin, activity_date(row));
                            self.transaction_button(ui, skin, row);
                            let id = string(row, "txid");
                            ui.monospace(id.get(..12).unwrap_or(id));
                            ui.monospace(shown(row, "net", self.hidden));
                            design::hint(ui, skin, confirmation(row));
                            ui.end_row();
                        }
                    });
            } else {
                for row in &rows {
                    ui.horizontal_wrapped(|ui| {
                        self.transaction_button(ui, skin, row);
                        design::balance(ui, skin, &shown(row, "net", self.hidden), false);
                    });
                    design::hint(
                        ui,
                        skin,
                        format!("{} · {}", activity_date(row), confirmation(row)),
                    );
                    ui.separator();
                }
            }
        });
        if !recent
            && self.history["cursor"].is_string()
            && design::button(ui, skin, "Older transactions", Action::Secondary).clicked()
        {
            self.call(
                "history",
                json!({"op":"history","cursor":self.history["cursor"],"tip":self.history["tip"]}),
            );
        }
    }

    fn transaction_button(&mut self, ui: &mut Ui, skin: Skin, row: &Value) {
        if design::button(ui, skin, direction(row), Action::Quiet).clicked() {
            self.selected_transaction = Some(row.clone());
            self.page = Page::Activity;
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Settings");
        design::card(ui, skin, |ui| {
            ui.label(design::title("Appearance", 20.));
            let previous = self.appearance.clone();
            ui.horizontal_wrapped(|ui| {
                for (key, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
                    ui.selectable_value(&mut self.appearance, key.into(), label);
                }
            });
            if self.appearance != previous {
                match wallet_client::save_appearance(&self.base, &self.appearance) {
                    Ok(()) => self.toast = Some(("Appearance saved", Instant::now())),
                    Err(_) => {
                        self.appearance = previous;
                        self.error = Some("preferences-save".into());
                    }
                }
            }
            ui.checkbox(&mut self.reduced_motion, "Reduce motion");
            ui.checkbox(&mut self.hidden, "Hide balances and payment amounts");
            self.errors(ui, skin);
        });
    }

    fn inbox_page(&mut self, ui: &mut Ui, skin: Skin) {
        design::dialog_heading(ui, "Notifications");
        if design::button(ui, skin, "Mark all as read", Action::Quiet).clicked() {
            self.call("read-notifications", json!({"op":"read-notifications"}));
        }
        let rows = entries(&self.inbox, "entries");
        if rows.is_empty() {
            design::hint(ui, skin, "No wallet events in this session.");
        }
        for row in rows {
            design::card(ui, skin, |ui| {
                let text = if row["read"] == true {
                    string(&row, "title").to_owned()
                } else {
                    format!("● {}", string(&row, "title"))
                };
                ui.label(design::title(text, 17.));
                if let Some(at) = row["time"].as_u64() {
                    design::hint(ui, skin, format!("{} sec ago", now().saturating_sub(at)));
                }
            });
        }
    }
}

impl eframe::App for Cairn {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }
}

impl Drop for Cairn {
    fn drop(&mut self) {
        self.password.zeroize();
        self.scan_value.zeroize();
        self.invite.zeroize();
    }
}

fn string<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or_default()
}
fn entries(data: &Value, key: &str) -> Vec<Value> {
    data[key].as_array().cloned().unwrap_or_default()
}

fn shown(data: &Value, key: &str, hidden: bool) -> String {
    if hidden {
        return "••••••".into();
    }
    let Some(value) = data[key]
        .as_str()
        .and_then(|amount| amount.parse::<i64>().ok())
    else {
        return "—".into();
    };
    let sign = if value < 0 { "−" } else { "" };
    let units = value.unsigned_abs();
    let rest = units % 100_000_000;
    if rest == 0 {
        return format!("{sign}{}", units / 100_000_000);
    }
    let fraction = format!("{rest:08}");
    format!("{sign}{}.{fraction}", units / 100_000_000)
        .trim_end_matches('0')
        .to_owned()
}

fn direction(row: &Value) -> &'static str {
    if row["coinbase"] == true {
        "Mining reward"
    } else if string(row, "net").starts_with('-') {
        "Sent"
    } else {
        "Received"
    }
}

fn confirmation(row: &Value) -> String {
    row["confirmations"].as_u64().map_or_else(
        || "Awaiting confirmation".into(),
        |value| format!("{value} confirmed"),
    )
}

fn activity_date(row: &Value) -> String {
    row["time"]
        .as_i64()
        .and_then(|unix| time::OffsetDateTime::from_unix_timestamp(unix).ok())
        .map(|value| value.date().to_string())
        .unwrap_or_else(|| format!("Block {}", row["height"].as_u64().unwrap_or_default()))
}

fn network_name(name: &str) -> &str {
    match name {
        "regtest" => "Regtest",
        "testnet" => "Testnet",
        "mainnet" => "Mainnet",
        _ => name,
    }
}

fn error_text(error: &str) -> &str {
    match error {
        "wallet-authentication-failed" => {
            "The password did not unlock this wallet. Check it and try again."
        }
        "wallet-size" | "wallet-backup-format" => "Choose an encrypted Cairn wallet backup.",
        "wallet-file-missing" => "The selected wallet file could not be found.",
        "wallet-format-network-kdf"
        | "address-network"
        | "phone-invitation-network"
        | "node-network" => "Select the network that matches this wallet, address, or invitation.",
        "name-length-or-character" => "Enter a name from 1 to 48 characters.",
        "wallet-already-listed" => "This wallet is already in your list.",
        "workspace-reopen" => {
            "Another wallet window changed the workspace. Reopen the app before changing it again."
        }
        "amount-precision" | "amount-range" => {
            "Enter a CRN amount with up to eight decimal places."
        }
        "insufficient-funds" => "The spendable outputs cannot cover this amount and fee.",
        "wallet-input-limit" => {
            "This payment needs more inputs than one transaction can use. Try a smaller amount."
        }
        "qr-image-open" => "Cairn could not read the image. Choose a file under 12 MB.",
        "qr-image-format" | "qr-image-invalid" | "qr-image-dimensions" => {
            "Choose a valid PNG or JPEG image no larger than 2048 × 2048 pixels."
        }
        "qr-code-multiple" => "Choose an image containing just one QR code.",
        "qr-code-missing" | "qr-code-invalid" | "qr-code-payload" => {
            "Cairn could not read a valid QR code in this image."
        }
        "phone-connect" => "Could not reach the node. Check the endpoint and try again.",
        "phone-invitation-expired-or-clock" => {
            "This invitation expired. Generate a fresh invitation at the node."
        }
        "local-pairing-required" | "phone-disabled" => {
            "Select a local node profile with phone access enabled."
        }
        "payment-review-expired" | "payment-review-changed" => {
            "Review this payment again before authorizing."
        }
        "check-previous-payment" => {
            "Check the earlier payment status before preparing another payment."
        }
        "preferences-save" => "The appearance setting could not be saved.",
        _ => {
            "Cairn could not complete the operation. Check the wallet file, network and node settings."
        }
    }
}

fn base_directory() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .or_else(|| env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME").map(|location| PathBuf::from(location).join(".local/share"))
        })
        .unwrap_or_else(env::temp_dir)
        .join("CairnRust")
}

fn main() -> eframe::Result<()> {
    if mining::gpu_worker_entry() {
        return Ok(());
    }
    let mut arguments = env::args_os().skip(1);
    let base = match (arguments.next(), arguments.next(), arguments.next()) {
        (None, None, None) => base_directory(),
        (Some(flag), Some(path), None)
            if flag == "--data-dir" && Path::new(&path).is_absolute() =>
        {
            PathBuf::from(path)
        }
        (Some(flag), None, None) if flag == "--help" || flag == "-h" => {
            println!("CAIRN Wallet\n\nUsage: cairn-workspace-desktop [--data-dir ABSOLUTE_PATH]");
            return Ok(());
        }
        _ => {
            eprintln!("Usage: cairn-workspace-desktop [--data-dir ABSOLUTE_PATH]");
            std::process::exit(2);
        }
    };
    let window = egui::ViewportBuilder::default()
        .with_icon(egui::IconData {
            width: 64,
            height: 64,
            rgba: include_bytes!("../assets/workspace-icon.rgba").to_vec(),
        })
        .with_inner_size([1120., 720.])
        .with_min_inner_size([358., 510.]);
    eframe::run_native(
        "CAIRN Wallet",
        eframe::NativeOptions {
            viewport: window,
            ..Default::default()
        },
        Box::new(move |_| Ok(Box::new(Cairn::new(base)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_wallet_surfaces_render_in_both_themes_at_minimum_and_wide_widths() {
        let test_id = u64::from_be_bytes(cairn_rust::wallet::random().unwrap());
        let path = std::env::temp_dir().join(format!("cairn-layout-{test_id}"));
        let mut app = Cairn::new(path.clone());
        app.incoming.recv_timeout(Duration::from_secs(8)).unwrap();
        app.generation += 1;
        app.busy = None;
        for width in [358., 1220.] {
            for appearance in ["light", "dark"] {
                app.appearance = appearance.to_owned();
                for locked in [true, false] {
                    app.wallet = json!({
                        "hasWallet":true,"locked":locked,
                        "name":"Household long term savings wallet",
                        "address":if locked {Value::Null} else {json!("rcrn1fixture")}
                    });
                    for page in [
                        Page::Overview,
                        Page::Activity,
                        Page::Wallets,
                        Page::Network,
                        Page::Settings,
                        Page::Send,
                        Page::Receive,
                        Page::Scan,
                        Page::Inbox,
                    ] {
                        app.page = page;
                        let ctx = egui::Context::default();
                        let size = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 640.));
                        let frame = ctx.run_ui(
                            egui::RawInput {
                                screen_rect: Some(size),
                                ..Default::default()
                            },
                            |ui| app.render(ui),
                        );
                        assert!(frame.shapes.len() > 4, "{appearance} {width} {page:?}");
                        assert!(frame.shapes.iter().all(|part| part.clip_rect.is_finite()));
                    }
                }
            }
        }
        drop(app);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn financial_display_preserves_grains_and_privacy() {
        let balance =
            json!({"zero":"0","grain":"1","negative":"-123456789","maximum":"2099999997690000"});
        assert_eq!(shown(&balance, "zero", false), "0");
        assert_eq!(shown(&balance, "grain", false), "0.00000001");
        assert_eq!(shown(&balance, "negative", false), "−1.23456789");
        assert_eq!(shown(&balance, "maximum", false), "20999999.9769");
        assert_eq!(shown(&balance, "negative", true), "••••••");
        assert_eq!(shown(&balance, "missing", false), "—");
    }
}
