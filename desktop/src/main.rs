#![forbid(unsafe_code)]
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod create_wallet;
mod dashboard;
mod files;
mod lock_motion;
#[path = "../../desktop-shared/mining.rs"]
mod mining;
mod node_launch;
mod saved_wallets;
mod theme;

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use cairn_rust::{
    RunResult,
    consensus::Network,
    rpc::Endpoint,
    wallet::{self, Intents},
};
use eframe::egui::{self, Color32, Ui};
use qrcode::{Color, QrCode};
use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use create_wallet::NewWallet;
use files::{PathField, Picker};
use theme::{Icon, Theme};

const COIN: u64 = 100_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum View {
    Overview,
    History,
    Send,
    Receive,
    Wallet,
    Node,
}

struct Payment {
    fee: u64,
    amount: u64,
    destination: String,
    unsigned: Vec<u8>,
    net: Network,
    wallet: PathBuf,
    endpoint: Endpoint,
    intents: Intents,
}

#[derive(Debug)]
enum Notice {
    Success(String),
    Info(String),
    Warning(String),
    Error(String),
}

#[derive(Debug)]
struct Notification {
    content: Notice,
    expires: Instant,
}

impl Notification {
    fn new(content: Notice, now: Instant) -> Self {
        let seconds = match content {
            Notice::Success(_) => 5,
            Notice::Info(_) | Notice::Warning(_) => 8,
            Notice::Error(_) => 12,
        };
        Self {
            content,
            expires: now + Duration::from_secs(seconds),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Refresh {
    Background,
    Wallet,
    Node,
    NodeFolder,
}

#[derive(Default)]
struct Overview {
    address: String,
    balance: Value,
    status: Value,
    history: Value,
}

impl Overview {
    fn load(net: Network, directory: &Path, address: String) -> Self {
        let mut overview = Self {
            address,
            ..Self::default()
        };
        if let Ok(endpoint) = Endpoint::for_profile(directory, net)
            && let Ok(status) = endpoint.call("status", json!({}))
        {
            overview.status = status;
            if !overview.address.is_empty()
                && let Ok(view) = endpoint.wallet_view(&overview.address, true)
                && view["balance"]["tip"] == overview.status["tip"]
            {
                overview.balance = view["balance"].clone();
                overview.history = view["history"].clone();
            }
        }
        overview
    }

    fn notice(&self, refresh: Refresh) -> Option<Notice> {
        let connected = !self.status.is_null();
        Some(match refresh {
            Refresh::Background => return None,
            Refresh::NodeFolder if !connected => {
                Notice::Warning("Node folder selected. No running node is connected.".into())
            }
            Refresh::Node | Refresh::NodeFolder if connected => {
                Notice::Success("Node connected.".into())
            }
            _ if !connected => {
                Notice::Warning("Could not connect to the node on the selected network.".into())
            }
            _ if self.address.is_empty() => {
                Notice::Info("Node connected. Unlock a wallet to see balances.".into())
            }
            _ if self.balance.is_null() || self.history.is_null() => {
                Notice::Warning("Node connected. Some wallet data could not be refreshed.".into())
            }
            _ => Notice::Success("Wallet refreshed.".into()),
        })
    }
}

struct OpenedWallet {
    network: &'static str,
    file: PathBuf,
    overview: Overview,
    message: &'static str,
    saved: Option<Vec<PathBuf>>,
}

enum Update {
    Overview(Overview, Option<Notice>),
    WalletUnlocked(OpenedWallet),
    SavedWallets(Vec<PathBuf>),
    NodeStatus(Value, Notice),
    Prepared(Box<Payment>),
    History(Value, bool),
    Invitation(Zeroizing<String>),
    Picked(Picker, Option<PathBuf>),
    Notice(Notice),
}

struct BackgroundView {
    network: &'static str,
    profile: PathBuf,
    address: String,
    revision: u64,
    result: Receiver<Overview>,
}

struct Cairn {
    view: View,
    network: &'static str,
    wallet: PathField,
    saved_wallets: Vec<PathBuf>,
    wallet_picker: bool,
    focus_wallet_password: bool,
    creation: Option<NewWallet>,
    profile: PathField,
    root: PathBuf,
    wallet_password: String,
    wallet_password_visible: bool,
    send_password: String,
    send_password_visible: bool,
    destination: String,
    amount: String,
    fee: String,
    address: String,
    balance: Value,
    status: Value,
    pending: Option<Box<Payment>>,
    funding_error: Option<wallet::FundingError>,
    task: Option<Receiver<RunResult<Update>>>,
    background_view: Option<BackgroundView>,
    refresh_revision: u64,
    next_refresh: Instant,
    older_history: bool,
    picker: Option<Picker>,
    notice: Option<Notification>,
    lock_motion: Option<lock_motion::Transition>,
    dark: bool,
    hide: bool,
    history: Value,
    invite: Option<(Zeroizing<String>, Instant)>,
    bind: String,
    port: String,
    rpc_port: String,
    seeds: String,
    allow_local: bool,
    connect_only: bool,
    prune: String,
    disk: String,
    count: u32,
    miner: mining::Engine,
    mining: Option<Arc<mining::Job>>,
}

fn profile_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("CairnRust")
}

fn crn(grains: u64) -> String {
    let whole = grains / COIN;
    let remainder = grains % COIN;
    if remainder == 0 {
        format!("{whole} CRN")
    } else {
        format!(
            "{whole}.{} CRN",
            format!("{remainder:08}").trim_end_matches('0')
        )
    }
}

fn amount(value: &str) -> RunResult<u64> {
    let (whole, extra) = value.trim().split_once('.').unwrap_or((value.trim(), ""));
    if whole.is_empty()
        || extra.len() > 8
        || !whole
            .bytes()
            .chain(extra.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return Err("Use an amount with up to eight decimal places.".into());
    }
    let fraction = if extra.is_empty() {
        0
    } else {
        extra.parse::<u64>()? * 10u64.pow((8 - extra.len()) as u32)
    };
    Ok(whole
        .parse::<u64>()?
        .checked_mul(COIN)
        .and_then(|value| value.checked_add(fraction))
        .ok_or("Amount is too large.")?)
}

fn binary() -> RunResult<PathBuf> {
    let name = if cfg!(windows) {
        "cairn-rust.exe"
    } else {
        "cairn-rust"
    };
    let file = std::env::current_exe()?.with_file_name(name);
    if !file.is_file() {
        return Err("Install cairn-rust beside the wallet executable.".into());
    }
    Ok(file)
}

fn process() -> RunResult<Command> {
    let mut cmd = Command::new(binary()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.stdin(Stdio::null());
    Ok(cmd)
}

fn check_open_wallet(file: &Path, net: Network, address: &str) -> RunResult<cairn_rust::codec::Id> {
    let public = wallet::public(file, net)?;
    if address.is_empty() || wallet::address(net, public)? != address {
        return Err("Unlock the selected wallet before continuing.".into());
    }
    Ok(public)
}

fn finish_wallet(
    net: Network,
    node: &Path,
    settings: &Path,
    file: &Path,
    address: String,
    message: &'static str,
) -> Update {
    let saved = saved_wallets::remember(settings, file).ok();
    let file = saved
        .as_ref()
        .and_then(|entries| entries.first().cloned())
        .unwrap_or_else(|| file.to_owned());
    Update::WalletUnlocked(OpenedWallet {
        network: net.name(),
        file,
        overview: Overview::load(net, node, address),
        message,
        saved,
    })
}

fn wallet_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl Cairn {
    fn new(root: PathBuf) -> Self {
        let mut app = Self {
            view: View::Overview,
            network: "regtest",
            wallet: PathField::default(),
            saved_wallets: Vec::new(),
            wallet_picker: false,
            focus_wallet_password: false,
            creation: None,
            profile: PathField::default(),
            root,
            wallet_password: String::new(),
            wallet_password_visible: false,
            send_password: String::new(),
            send_password_visible: false,
            destination: String::new(),
            amount: String::new(),
            fee: "1000".into(),
            address: String::new(),
            balance: Value::Null,
            status: Value::Null,
            pending: None,
            funding_error: None,
            task: None,
            background_view: None,
            refresh_revision: 0,
            next_refresh: Instant::now(),
            older_history: false,
            picker: None,
            notice: None,
            lock_motion: None,
            dark: false,
            hide: false,
            history: Value::Null,
            invite: None,
            bind: "127.0.0.1".into(),
            port: String::new(),
            rpc_port: String::new(),
            seeds: String::new(),
            allow_local: false,
            connect_only: false,
            prune: String::new(),
            disk: String::new(),
            count: 1,
            miner: mining::Engine::default(),
            mining: None,
        };
        app.select_network();
        app
    }
    fn select_network(&mut self) {
        let directory = self.wallet_settings();
        self.profile.set(directory.join("node-v2"));
        self.saved_wallets = saved_wallets::load(&directory).unwrap_or_default();
        self.wallet.set(
            self.saved_wallets
                .first()
                .cloned()
                .unwrap_or_else(|| directory.join("local.wallet")),
        );
        self.port.clear();
        self.rpc_port.clear();
        self.clear_wallet_view();
        self.status = Value::Null;
        self.notice = None;
        self.invite = None;
    }
    fn wallet_settings(&self) -> PathBuf {
        self.root.join(
            Network::named(self.network)
                .expect("supported network")
                .storage_name(),
        )
    }
    fn paths(&self) -> (Network, PathBuf, PathBuf) {
        (
            Network::named(self.network).expect("listed network"),
            self.profile.path(),
            self.wallet.path(),
        )
    }
    fn clear_wallet_view(&mut self) {
        if !self.address.is_empty() {
            self.lock_motion = Some(lock_motion::Transition::new(true));
        }
        self.address.clear();
        self.balance = Value::Null;
        self.history = Value::Null;
        self.older_history = false;
        self.pending = None;
        self.funding_error = None;
        self.wallet_password.zeroize();
        self.send_password.zeroize();
        self.wallet_password_visible = false;
        self.send_password_visible = false;
        self.destination.clear();
        self.amount.clear();
    }
    fn select_wallet(&mut self, path: PathBuf) {
        self.wallet.set(path);
        self.clear_wallet_view();
        self.notice = None;
    }
    fn open_wallet_page(&mut self) {
        self.view = View::Wallet;
        self.focus_wallet_password = self.address.is_empty();
    }
    fn begin_wallet_creation(&mut self) {
        self.wallet_password.zeroize();
        self.wallet_password_visible = false;
        self.creation = Some(NewWallet::new(&self.root, self.network));
    }
    fn use_overview(&mut self, overview: Overview) {
        self.address = overview.address;
        self.balance = overview.balance;
        self.status = overview.status;
        self.history = overview.history;
    }
    fn clear_node_view(&mut self) {
        self.status = Value::Null;
        self.balance = Value::Null;
        self.history = Value::Null;
        self.older_history = false;
        self.pending = None;
        self.funding_error = None;
        self.invite = None;
    }
    fn start(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> RunResult<Update> + Send + 'static,
    ) {
        if self.task.is_some() {
            return;
        }
        self.notice = None;
        self.refresh_revision = self.refresh_revision.wrapping_add(1);
        let (tx, rx) = mpsc::sync_channel(1);
        self.task = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }
    fn notify(&mut self, notice: Notice) {
        self.notice = Some(Notification::new(notice, Instant::now()));
    }
    fn notice_content(&self) -> Option<&Notice> {
        self.notice.as_ref().map(|notice| &notice.content)
    }
    fn notification_opacity(&mut self, ctx: &egui::Context, now: Instant) -> f32 {
        const FADE: Duration = Duration::from_millis(600);
        let Some(notification) = &self.notice else {
            return 1.0;
        };
        let remaining = notification.expires.saturating_duration_since(now);
        if remaining.is_zero() {
            self.notice = None;
            return 1.0;
        }
        if remaining > FADE {
            ctx.request_repaint_after(remaining - FADE);
            1.0
        } else {
            ctx.request_repaint_after(remaining.min(Duration::from_millis(16)));
            remaining.as_secs_f32() / FADE.as_secs_f32()
        }
    }
    fn collect(&mut self, ctx: &egui::Context) {
        let Some(task) = &self.task else { return };
        let result = match task.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The operation stopped unexpectedly.".into())
            }
        };
        self.task = None;
        self.mining = None;
        self.next_refresh = match &result {
            Ok(Update::Overview(..) | Update::WalletUnlocked(..) | Update::History(..)) => {
                Instant::now() + Duration::from_secs(4)
            }
            _ => Instant::now(),
        };
        match result {
            Ok(Update::Overview(overview, notice)) => {
                self.use_overview(overview);
                if let Some(notice) = notice {
                    self.notify(notice);
                }
            }
            Ok(Update::WalletUnlocked(opened)) => {
                self.creation = None;
                if self.network != opened.network {
                    self.network = opened.network;
                    self.select_network();
                }
                self.select_wallet(opened.file);
                self.use_overview(opened.overview);
                self.lock_motion = Some(lock_motion::Transition::new(false));
                if let Some(saved) = opened.saved {
                    self.saved_wallets = saved;
                    self.notify(Notice::Success(opened.message.into()));
                } else {
                    self.notify(Notice::Warning(format!(
                        "{} Could not remember this wallet's location.",
                        opened.message,
                    )));
                }
            }
            Ok(Update::SavedWallets(saved)) => {
                self.saved_wallets = saved;
                self.notify(Notice::Success(
                    "Wallet removed from the saved list.".into(),
                ));
            }
            Ok(Update::NodeStatus(status, notice)) => {
                self.status = status;
                self.notify(notice);
                if self.status.is_null() {
                    self.balance = Value::Null;
                    self.history = Value::Null;
                }
            }
            Ok(Update::Prepared(payment)) => self.pending = Some(payment),
            Ok(Update::History(page, older)) => {
                self.history = page;
                self.older_history = older;
                self.notify(Notice::Success("Activity updated.".into()));
            }
            Ok(Update::Invitation(invitation)) => {
                self.invite = Some((invitation, Instant::now() + Duration::from_secs(300)));
            }
            Ok(Update::Picked(kind, Some(path))) => self.apply_path(ctx, kind, path),
            Ok(Update::Picked(_, None)) => {}
            Ok(Update::Notice(notice)) => self.notify(notice),
            Err(error) => {
                if let Some(funding) = error.downcast_ref::<wallet::FundingError>() {
                    self.funding_error = Some(*funding);
                } else if let Some(creation) = &mut self.creation {
                    creation.error = error.to_string();
                } else {
                    self.notify(Notice::Error(error.to_string()));
                }
            }
        }
    }
    fn refresh_in_background(&mut self, ctx: &egui::Context) {
        const INTERVAL: Duration = Duration::from_secs(4);
        let now = Instant::now();
        if let Some(job) = &self.background_view {
            match job.result.try_recv() {
                Ok(mut overview) => {
                    if self.task.is_none()
                        && job.revision == self.refresh_revision
                        && job.network == self.network
                        && job.profile == self.profile.path()
                        && job.address == self.address
                    {
                        if self.older_history && overview.history["tip"] == self.history["tip"] {
                            overview.history = std::mem::take(&mut self.history);
                        } else {
                            self.older_history = false;
                        }
                        self.use_overview(overview);
                        self.next_refresh = now + INTERVAL;
                    }
                    self.background_view = None;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.background_view = None;
                    self.next_refresh = now + INTERVAL;
                }
            }
        }
        if self.task.is_some() {
            return;
        }
        if now < self.next_refresh {
            ctx.request_repaint_after(self.next_refresh - now);
            return;
        }
        let (net, profile, _) = self.paths();
        let address = self.address.clone();
        let (tx, result) = mpsc::sync_channel(1);
        self.background_view = Some(BackgroundView {
            network: self.network,
            profile: profile.clone(),
            address: address.clone(),
            revision: self.refresh_revision,
            result,
        });
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(Overview::load(net, &profile, address));
            ctx.request_repaint();
        });
    }
    fn apply_path(&mut self, ctx: &egui::Context, kind: Picker, path: PathBuf) {
        match kind {
            Picker::OpenWallet | Picker::NewWallet => {
                self.select_wallet(path);
                self.open_wallet_page();
                let message = if matches!(kind, Picker::NewWallet) {
                    "Restore location selected. Enter the backup password, then choose Restore backup."
                } else {
                    "Wallet selected. Enter its password to unlock it."
                };
                self.notify(Notice::Info(message.into()));
            }
            Picker::CreateLocation => {
                if let Some(creation) = &mut self.creation {
                    creation.path.set(path);
                    creation.error.clear();
                }
            }
            Picker::NodeFolder => {
                self.profile.set(path);
                self.clear_node_view();
                self.refresh(ctx, Refresh::NodeFolder);
            }
            Picker::SaveBackup => {
                if self.address.is_empty() {
                    self.notify(Notice::Info("Unlock your wallet to save a backup.".into()));
                    return;
                }
                let (net, _, file) = self.paths();
                let expected = self.address.clone();
                self.start(ctx, move || {
                    check_open_wallet(&file, net, &expected)?;
                    wallet::backup(&file, &path, net)?;
                    Ok(Update::Notice(Notice::Success(
                        "Encrypted backup saved.".into(),
                    )))
                });
            }
            Picker::RestoreBackup => {
                let (net, directory, file) = self.paths();
                let settings = self.wallet_settings();
                self.wallet_password_visible = false;
                let password =
                    Zeroizing::new(std::mem::take(&mut self.wallet_password).into_bytes());
                self.start(ctx, move || {
                    if file.try_exists()? {
                        return Err("Choose a new wallet file above before restoring.".into());
                    }
                    if let Some(parent) = file
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty())
                    {
                        cairn_rust::store::private_directory(parent)?;
                    }
                    let address = wallet::restore(&path, &file, net, &password)?;
                    drop(password);
                    Ok(finish_wallet(
                        net,
                        &directory,
                        &settings,
                        &file,
                        address,
                        "Wallet restored from backup.",
                    ))
                });
            }
        }
    }
    fn refresh(&mut self, ctx: &egui::Context, reason: Refresh) {
        let (net, directory, _) = self.paths();
        let address = self.address.clone();
        self.start(ctx, move || {
            let overview = Overview::load(net, &directory, address);
            let notice = overview.notice(reason);
            Ok(Update::Overview(overview, notice))
        });
    }
    fn unlock_selected(&mut self, ctx: &egui::Context) {
        if self.wallet_password.is_empty() {
            self.notify(Notice::Info(
                "Enter the wallet password to unlock it.".into(),
            ));
            return;
        }
        let (net, directory, file) = self.paths();
        let settings = self.wallet_settings();
        self.wallet_password_visible = false;
        let password = Zeroizing::new(std::mem::take(&mut self.wallet_password).into_bytes());
        self.clear_wallet_view();
        self.start(ctx, move || {
            let key = wallet::unlock(&file, net, &password).map_err(|error| {
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                {
                    return "Wallet file not found. Use Browse wallets to locate it.".into();
                }
                match error.to_string().as_str() {
                    "wallet-authentication-failed" | "password-length-12-to-1024" => {
                        "Incorrect wallet password.".into()
                    }
                    "wallet-format-network-kdf" => {
                        "This wallet file does not match the selected network or wallet format."
                            .into()
                    }
                    _ => error,
                }
            })?;
            let address = wallet::address(net, key.verifying_key().to_bytes())?;
            drop(key);
            drop(password);
            Ok(finish_wallet(
                net,
                &directory,
                &settings,
                &file,
                address,
                "Wallet unlocked.",
            ))
        });
    }
    fn wallet_view(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = Theme::new(self.dark);
        theme::card(ui, t, |ui| {
            ui.label(theme::title("Wallet on this device", 22.0));
            if theme::action(ui, t, "Create wallet…", false).clicked() {
                self.begin_wallet_creation();
            }
            if !self.saved_wallets.is_empty() {
                let current = self.wallet.path();
                let mut selected = None;
                ui.label(theme::title("Saved wallets", 15.0));
                egui::ComboBox::from_id_salt("saved_wallets")
                    .width(ui.available_width().min(440.0))
                    .selected_text(if self.saved_wallets.contains(&current) {
                        wallet_name(&current)
                    } else {
                        "Choose a saved wallet".into()
                    })
                    .show_ui(ui, |ui| {
                        for path in &self.saved_wallets {
                            if ui
                                .selectable_label(path == &current, wallet_name(path))
                                .on_hover_text(path.to_string_lossy().into_owned())
                                .clicked()
                                && path != &current
                            {
                                selected = Some(path.clone());
                            }
                        }
                    });
                if let Some(path) = selected {
                    self.select_wallet(path);
                }
            } else {
                theme::caption(ui, t, "Wallets you unlock appear in Saved wallets.");
            }
            if self.wallet.show(
                ui,
                "wallet_file",
                "Wallet file",
                "Path to your .wallet file",
            ) {
                self.clear_wallet_view();
                self.notice = None;
            }
            ui.horizontal_wrapped(|ui| {
                if theme::action(ui, t, "Browse wallets…", false).clicked() {
                    self.picker = Some(Picker::OpenWallet);
                }
                let path = self.wallet.path();
                if self.saved_wallets.contains(&path)
                    && theme::action(ui, t, "Remove shortcut", false)
                        .on_hover_text("Remove from Saved wallets")
                        .clicked()
                {
                    let directory = self.wallet_settings();
                    self.start(&ctx, move || {
                        Ok(Update::SavedWallets(saved_wallets::forget(
                            &directory, &path,
                        )?))
                    });
                }
            });
            if !self.address.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::title("Wallet unlocked", 15.0).color(t.green));
                    if theme::action(ui, t, "Lock wallet", false).clicked() {
                        self.clear_wallet_view();
                        self.notify(Notice::Success("Wallet locked.".into()));
                    }
                });
                return;
            }
            let password = password_field(
                ui,
                t,
                &mut self.wallet_password,
                &mut self.wallet_password_visible,
                "Wallet password",
            );
            if std::mem::take(&mut self.focus_wallet_password) {
                password.request_focus();
            }
            let enter =
                password.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                if theme::action(ui, t, "Unlock wallet", true).clicked() || enter {
                    self.unlock_selected(&ctx);
                }
            });
        });
        ui.add_space(7.0);
        theme::card(ui, t, |ui| {
            ui.label(theme::title("Encrypted backup", 22.0));
            theme::caption(
                ui,
                t,
                "To restore a backup, set a restore location and enter its backup password above.",
            );
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                if theme::action(ui, t, "Set restore location…", false).clicked() {
                    self.picker = Some(Picker::NewWallet);
                }
                if ui
                    .add_enabled_ui(!self.address.is_empty(), |ui| {
                        theme::action(ui, t, "Save backup…", true)
                    })
                    .inner
                    .clicked()
                {
                    self.picker = Some(Picker::SaveBackup);
                }
                if theme::action(ui, t, "Restore backup…", false).clicked() {
                    self.picker = Some(Picker::RestoreBackup);
                }
            });
        });
    }
    fn send(&mut self, ui: &mut Ui) {
        let t = Theme::new(self.dark);
        if self.pending.is_none() && ui.available_width() >= 690.0 {
            let available = ui.available_width() - ui.spacing().item_spacing.x;
            ui.horizontal_top(|ui| {
                let lead = (available * 0.65).floor();
                theme::column(ui, lead, |ui| self.send_form(ui, t, false));
                theme::column(ui, available - lead, |ui| {
                    theme::accent_card(ui, t, t.green, t.surface, |ui| {
                        theme::badge(ui, Icon::Wallet, t.green_soft, t.green);
                        ui.label(theme::title("Total spendable", 21.0));
                        self.balance_number(ui, t, "spendable", 30.0);
                        theme::caption(ui, t, "Across all available outputs in this wallet.");
                    });
                });
            });
        } else {
            self.send_form(ui, t, true);
        }
    }

    fn send_form(&mut self, ui: &mut Ui, t: Theme, show_balance: bool) {
        if self.address.is_empty() {
            theme::card(ui, t, |ui| {
                theme::caption(ui, t, "Unlock a wallet to send CRN.");
                if theme::action(ui, t, "Go to wallet setup", true).clicked() {
                    self.view = View::Wallet;
                }
            });
            return;
        }
        let ctx = ui.ctx().clone();
        theme::card(ui, t, |ui| {
            if let Some(p) = &self.pending {
                ui.label(theme::title("Review transfer", 23.0));
                ui.label(theme::title(crn(p.amount), 32.0));
                theme::caption(
                    ui,
                    t,
                    format!("{} network  ·  Fee {}", p.net.name(), crn(p.fee)),
                );
                ui.label(theme::title("Recipient address", 15.0));
                theme::readonly(ui, &p.destination);
                password_field(
                    ui,
                    t,
                    &mut self.send_password,
                    &mut self.send_password_visible,
                    "Wallet password",
                );
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    if theme::action(ui, t, "Sign and broadcast", true).clicked() {
                        let p = self.pending.take().expect("prepared transfer");
                        self.send_password_visible = false;
                        let password =
                            Zeroizing::new(std::mem::take(&mut self.send_password).into_bytes());
                        self.start(&ctx, move || {
                            p.endpoint.check_input_proofs(&p.unsigned, p.fee)?;
                            let key = wallet::unlock(&p.wallet, p.net, &password)?;
                            let raw = wallet::sign(&p.unsigned, p.net, &key)?;
                            drop(key);
                            let id = p.intents.record(&raw)?;
                            match p
                                .endpoint
                                .call("submit-tx", json!({"raw":hex::encode(raw)}))
                            {
                                Ok(_) => Ok(Update::Notice(Notice::Success(format!(
                                    "Transaction broadcast. ID {}",
                                    hex::encode(id)
                                )))),
                                Err(e) => Err(format!(
                                    "Broadcast outcome uncertain. Saved transaction {}. {e}",
                                    hex::encode(id)
                                )
                                .into()),
                            }
                        });
                    }
                    if theme::action(ui, t, "Cancel", false).clicked() {
                        self.pending = None;
                        self.send_password.zeroize();
                        self.send_password_visible = false;
                    }
                });
            } else {
                ui.label(theme::title("Payment details", 23.0));
                let recipient_changed = theme::field(
                    ui,
                    "send_destination",
                    "Recipient address",
                    &mut self.destination,
                    "Paste a Cairn address",
                )
                .changed();
                let amounts_changed = if ui.available_width() >= 365.0 {
                    let mut changed = false;
                    ui.columns(2, |cols| {
                        changed |= theme::field(
                            &mut cols[0],
                            "send_amount",
                            "Amount in CRN",
                            &mut self.amount,
                            "0.00",
                        )
                        .changed();
                        changed |= theme::field(
                            &mut cols[1],
                            "send_fee",
                            "Fee in grains",
                            &mut self.fee,
                            "1000",
                        )
                        .changed();
                    });
                    changed
                } else {
                    let amount =
                        theme::field(ui, "send_amount", "Amount in CRN", &mut self.amount, "0.00");
                    let fee = theme::field(ui, "send_fee", "Fee in grains", &mut self.fee, "1000");
                    amount.changed() || fee.changed()
                };
                if recipient_changed || amounts_changed {
                    self.funding_error = None;
                }
                if show_balance {
                    theme::caption(
                        ui,
                        t,
                        format!("Total spendable  {} CRN", self.private_balance("spendable")),
                    );
                }
                if let Some(funding) = self.funding_error {
                    let limit = cairn_rust::codec::MAX_TX_INPUTS;
                    let (heading, message, ink, fill) = if let Some(combined) = funding.input_limit
                    {
                        let message = if self.hide {
                            format!(
                                "One payment can combine up to {limit} outputs. Enter a smaller amount and let it confirm before sending the rest."
                            )
                        } else {
                            format!(
                                "One payment can combine up to {limit} outputs. That covers {} including the fee. Enter a smaller amount and let it confirm before sending the rest.",
                                crn(combined)
                            )
                        };
                        ("Split this payment", message, t.amber, t.amber_soft)
                    } else {
                        let message = if self.hide {
                            "Enter a smaller amount or wait for pending funds to become available."
                                .into()
                        } else {
                            format!(
                                "This payment needs {} including the fee. {} is available for this payment.",
                                crn(funding.required),
                                crn(funding.available)
                            )
                        };
                        (
                            "Too little available for this payment",
                            message,
                            t.error,
                            t.error_soft,
                        )
                    };
                    theme::accent_card(ui, t, ink, fill, |ui| {
                        ui.label(theme::title(heading, 16.0).color(ink));
                        ui.label(message);
                    });
                }
                ui.add_space(5.0);
                if theme::action(ui, t, "Review transfer", true).clicked() {
                    self.funding_error = None;
                    let (net, profile, wallet) = self.paths();
                    let to = self.destination.trim().to_owned();
                    let qty = self.amount.clone();
                    let fee = self.fee.clone();
                    let address = self.address.clone();
                    self.start(&ctx, move || {
                        let amount = amount(&qty)?;
                        let fee = fee.parse::<u64>()?;
                        let endpoint = Endpoint::for_profile(&profile, net)?;
                        let public = check_open_wallet(&wallet, net, &address)?;
                        let intents = Intents::open(&wallet)?;
                        let mut unresolved = Vec::new();
                        for id in intents.ids()? {
                            let state =
                                endpoint.call("transaction", json!({"txid":hex::encode(id)}))?;
                            if !matches!(
                                state["state"].as_str(),
                                Some("confirmed" | "confirmed-pruned")
                            ) {
                                unresolved.push(id);
                            }
                        }
                        let (unsigned, fee) = endpoint.prepare(
                            public,
                            &to,
                            amount,
                            fee,
                            &intents.reserved(&unresolved)?,
                        )?;
                        Ok(Update::Prepared(Box::new(Payment {
                            fee,
                            amount,
                            destination: to,
                            unsigned,
                            net,
                            wallet,
                            endpoint,
                            intents,
                        })))
                    });
                }
            }
        });
    }
    fn node_view(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = Theme::new(self.dark);
        theme::card(ui, t, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::title("Full node", 22.0));
                self.connection_status(ui, t);
            });
            ui.label(format!(
                "Height  {}    Peers  {}",
                self.status["height"]
                    .as_u64()
                    .map_or("—".into(), |n| n.to_string()),
                self.status["connections"]
                    .as_u64()
                    .map_or("—".into(), |n| n.to_string())
            ));
            if self.profile.show(
                ui,
                "node_folder",
                "Node data folder",
                "Path to a node profile",
            ) {
                self.clear_node_view();
                self.notice = None;
            }
            if theme::action(ui, t, "Browse…", false).clicked() {
                self.picker = Some(Picker::NodeFolder);
            }
            ui.collapsing("Network and storage options", |ui| {
                for (id, label, hint, edit) in [
                    ("node_bind", "P2P bind address", "127.0.0.1", &mut self.bind),
                    ("node_port", "P2P port", "Network default", &mut self.port),
                    (
                        "node_api",
                        "Local API port",
                        "Network default",
                        &mut self.rpc_port,
                    ),
                    (
                        "node_peers",
                        "Peer addresses",
                        "host:port, host:port",
                        &mut self.seeds,
                    ),
                    (
                        "node_prune",
                        "Blocks to retain",
                        "Archival mode",
                        &mut self.prune,
                    ),
                    (
                        "node_disk",
                        "Disk limit in MiB",
                        "Network default",
                        &mut self.disk,
                    ),
                ] {
                    theme::field(ui, id, label, edit, hint);
                }
                ui.checkbox(&mut self.allow_local, "Allow LAN discovery");
                ui.checkbox(&mut self.connect_only, "Connect only to these peers");
            });
            ui.horizontal_wrapped(|ui| {
                if theme::action(ui, t, "Start node", true).clicked() {
                    let (net, dir, _) = self.paths();
                    let bind = self.bind.clone();
                    let arguments = [
                        ("port", self.port.clone()),
                        ("rpc-port", self.rpc_port.clone()),
                        ("prune-keep", self.prune.clone()),
                        ("max-disk-mib", self.disk.clone()),
                    ];
                    let peers = self.seeds.clone();
                    let local = self.allow_local;
                    let only = self.connect_only;
                    self.start(&ctx, move || {
                        if let Ok(endpoint) = Endpoint::for_profile(&dir, net)
                            && let Ok(status) = endpoint.call("status", json!({}))
                        {
                            return Ok(Update::NodeStatus(
                                status,
                                Notice::Success("Connected to the running node.".into()),
                            ));
                        }
                        let phone_ip = node_launch::phone_ip(&bind);
                        node_launch::start(net, &dir, phone_ip, node_launch::PHONE_PORT, || {
                            let mut cmd = process()?;
                            cmd.args(["node", "start", "--network", net.name(), "--dir"])
                                .arg(&dir);
                            if !bind.trim().is_empty() {
                                cmd.arg("--bind").arg(bind.trim());
                            }
                            for (key, value) in &arguments {
                                if !value.trim().is_empty() {
                                    cmd.arg(format!("--{key}")).arg(value.trim());
                                }
                            }
                            for peer in peers
                                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                                .filter(|p| !p.is_empty())
                            {
                                cmd.args(["--peer", peer]);
                            }
                            if local {
                                cmd.arg("--allow-local");
                            }
                            if only {
                                cmd.arg("--connect-only");
                            }
                            Ok(cmd)
                        })
                    });
                }
                if theme::action(ui, t, "Check connection", false).clicked() {
                    self.refresh(&ctx, Refresh::Node);
                }
                if theme::action(ui, t, "Stop node", false).clicked() {
                    let (net, dir, _) = self.paths();
                    self.start(&ctx, move || {
                        Endpoint::for_profile(&dir, net)?.call("shutdown", json!({}))?;
                        Ok(Update::NodeStatus(
                            Value::Null,
                            Notice::Success("Node shutdown requested.".into()),
                        ))
                    });
                }
            });
        });
        ui.add_space(7.0);
        theme::card(ui, t, |ui| {
            ui.horizontal(|ui| {
                theme::badge(ui, Icon::Reward, t.amber_soft, t.amber);
                ui.label(theme::title("Mining", 22.0));
            });
            if self.address.is_empty() {
                theme::caption(
                    ui,
                    t,
                    "Unlock a wallet to choose where your mining rewards go.",
                );
                if theme::action(ui, t, "Open wallet setup", false).clicked() {
                    self.view = View::Wallet;
                }
                return;
            }
            ui.add_space(5.0);
            ui.label(theme::title("Reward address", 15.0));
            theme::readonly(ui, &self.address);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::title("Mining device", 15.0));
                for engine in [mining::Engine::Cpu, mining::Engine::Gpu] {
                    ui.selectable_value(&mut self.miner, engine, engine.label());
                }
                ui.separator();
                let label = ui.label(theme::title("Blocks", 15.0));
                ui.add(egui::DragValue::new(&mut self.count).range(1..=mining::MAX_BLOCKS))
                    .labelled_by(label.id);
            });
            theme::caption(
                ui,
                t,
                if self.miner == mining::Engine::Gpu {
                    "GPU mining requires a compatible graphics driver. Cairn verifies each result on the CPU."
                } else {
                    "CPU mining works without a dedicated graphics device."
                },
            );
            theme::caption(
                ui,
                t,
                "New mining rewards must mature before you can spend them.",
            );
            if let Some(job) = &self.mining {
                if job.waiting_for_time() {
                    theme::caption(ui, t, "Waiting for the next valid block time.");
                }
                theme::caption(
                    ui,
                    t,
                    format!(
                        "{} templates checked · {} unselected solutions",
                        job.templates(),
                        job.stale()
                    ),
                );
            }
            ui.add_space(6.0);
            let unit = if self.count == 1 { "block" } else { "blocks" };
            if theme::action(ui, t, &format!("Mine {} {unit}", self.count), true).clicked() {
                let (net, dir, file) = self.paths();
                let count = self.count;
                let engine = self.miner;
                let reward_address = self.address.clone();
                let job = Arc::new(mining::Job::default());
                self.mining = Some(job.clone());
                self.start(&ctx, move || {
                    check_open_wallet(&file, net, &reward_address)?;
                    let endpoint = Endpoint::for_profile(&dir, net)?;
                    let result = job.run(&endpoint, net, &reward_address, count, engine);
                    let completed = job.completed();
                    let blocks = if completed == 1 { "block" } else { "blocks" };
                    let notice = match result {
                        Err(error) if completed > 0 => Notice::Error(format!(
                            "Mining stopped after {completed} {blocks}. {error}"
                        )),
                        Err(error) => return Err(error),
                        Ok(()) if job.stopping() => {
                            Notice::Info(format!("Mining stopped. {completed} {blocks} added."))
                        }
                        Ok(()) => Notice::Success(format!(
                            "{completed} {blocks} added to the selected chain."
                        )),
                    };
                    Ok(Update::Notice(notice))
                });
            }
        });
    }

    fn history_view(&mut self, ui: &mut Ui) {
        if self.address.is_empty() {
            let t = Theme::new(self.dark);
            theme::card(ui, t, |ui| {
                theme::caption(ui, t, "Unlock a wallet to see its activity.");
                if theme::action(ui, t, "Go to wallet setup", true).clicked() {
                    self.view = View::Wallet;
                }
            });
            return;
        }
        let ctx = ui.ctx().clone();
        let mut choice = None;
        let t = Theme::new(self.dark);
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::title("Confirmed transactions", 21.0));
            if (self.older_history || self.history.is_null())
                && theme::action(ui, t, "Latest activity", false).clicked()
            {
                choice = Some((None, None));
            }
        });
        if let Some(rows) = self.history["entries"]
            .as_array()
            .filter(|rows| !rows.is_empty())
        {
            self.activity_rows(ui, t, rows, true);
        } else {
            theme::card(ui, t, |ui| {
                theme::caption(
                    ui,
                    t,
                    if self.history.is_null() {
                        "Load activity from your node."
                    } else {
                        "No confirmed activity for this wallet."
                    },
                );
            });
        }
        if let Some(cursor) = self.history["cursor"].as_str()
            && theme::action(ui, t, "Older activity", false).clicked()
        {
            choice = Some((
                Some(cursor.to_owned()),
                self.history["tip"].as_str().map(str::to_owned),
            ));
        }
        if let Some((cursor, tip)) = choice {
            let (net, dir, _) = self.paths();
            let address = self.address.clone();
            self.start(&ctx, move || {
                let page = Endpoint::for_profile(&dir, net)?.history(
                    &address,
                    cursor.as_deref(),
                    tip.as_deref(),
                )?;
                Ok(Update::History(page, cursor.is_some()))
            });
        }
    }

    fn activity_rows(&self, ui: &mut Ui, t: Theme, rows: &[Value], detailed: bool) {
        if detailed && ui.available_width() >= 780.0 {
            for (row, pair) in rows.chunks(2).enumerate() {
                ui.push_id(row, |ui| {
                    ui.columns(2, |columns| {
                        for (item, column) in pair.iter().zip(columns) {
                            self.activity_card(column, t, item, true);
                        }
                    });
                });
            }
        } else {
            for (row, item) in rows.iter().enumerate() {
                ui.push_id(row, |ui| self.activity_card(ui, t, item, detailed));
            }
        }
    }

    fn activity_card(&self, ui: &mut Ui, t: Theme, item: &Value, detailed: bool) {
        let net = item["net"]
            .as_str()
            .and_then(|amount| amount.parse::<i64>().ok());
        let (kind, icon, value_ink, badge_ink, badge_fill) = if item["coinbase"] == true {
            (
                "Mining reward",
                Icon::Reward,
                t.green,
                t.amber,
                t.amber_soft,
            )
        } else if net.is_some_and(|amount| amount < 0) {
            ("Sent", Icon::Send, t.error, t.error, t.error_soft)
        } else {
            ("Received", Icon::Receive, t.green, t.green, t.green_soft)
        };
        let amount = if self.hide {
            "••••••".into()
        } else {
            net.map_or_else(
                || "—".into(),
                |value| {
                    let sign = if value < 0 { "−" } else { "+" };
                    format!("{sign}{}", crn(value.unsigned_abs()))
                },
            )
        };
        theme::accent_card(ui, t, badge_ink, t.surface, |ui| {
            ui.horizontal_wrapped(|ui| {
                theme::badge(ui, icon, badge_fill, badge_ink);
                ui.label(theme::title(kind, 17.0));
                ui.add(egui::Label::new(
                    theme::title(amount, if detailed { 24.0 } else { 18.0 }).color(value_ink),
                ));
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(height) = item["height"].as_u64() {
                    theme::caption(ui, t, format!("Block #{height}"));
                }
                if let Some(count) = item["confirmations"].as_u64() {
                    theme::caption(
                        ui,
                        t,
                        if count == 1 {
                            "1 confirmation".into()
                        } else {
                            format!("{count} confirmations")
                        },
                    );
                }
            });
            if detailed && let Some(txid) = item["txid"].as_str() {
                let short = txid
                    .get(..10)
                    .zip(txid.get(txid.len().saturating_sub(8)..))
                    .map_or_else(
                        || txid.to_owned(),
                        |(first, last)| format!("{first}…{last}"),
                    );
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(short).monospace().color(t.muted))
                        .on_hover_text(txid);
                    let copy = theme::action(ui, t, "Copy transaction ID", false);
                    if copy.clicked() {
                        ui.ctx().copy_text(txid.to_owned());
                    }
                });
            }
        });
    }
}

impl Drop for Cairn {
    fn drop(&mut self) {
        self.wallet_password.zeroize();
        self.send_password.zeroize();
        if let Some(job) = &self.mining {
            job.stop();
        }
    }
}

impl eframe::App for Cairn {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.render(ui);
        self.refresh_in_background(ui.ctx());
        if let Some(kind) = self.picker.take() {
            let dialog = rfd::FileDialog::new().set_parent(frame);
            let (network, current) = match kind {
                Picker::NodeFolder => (self.network, self.profile.path()),
                Picker::CreateLocation => {
                    let Some(creation) = &self.creation else {
                        return;
                    };
                    (creation.network, creation.path.path())
                }
                _ => (self.network, self.wallet.path()),
            };
            self.start(ui.ctx(), move || {
                Ok(Update::Picked(kind, kind.choose(dialog, &current, network)))
            });
        }
    }
}

fn main() -> eframe::Result<()> {
    if mining::gpu_worker_entry() {
        return Ok(());
    }
    let release: Value = serde_json::from_str(include_str!("../../wallet-release.json"))
        .expect("wallet release metadata");
    let version = release["version"].as_str().expect("wallet release version");
    eframe::run_native(
        &format!("Cairn Wallet {version}"),
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(egui::IconData {
                    rgba: include_bytes!("../assets/cairn-window.rgba").to_vec(),
                    width: 64,
                    height: 64,
                })
                .with_inner_size([1180.0, 680.0])
                .with_min_inner_size([340.0, 540.0]),
            ..Default::default()
        },
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            let mut app = Cairn::new(profile_root());
            app.refresh(&cc.egui_ctx, Refresh::Background);
            Ok(Box::new(app))
        }),
    )
}

fn draw_address_code(ui: &mut Ui, code: &QrCode, max_width: f32, label: &str) {
    let scale = ui.pixels_per_point();
    let units = (code.width() + 8) as f32;
    let pixels = (ui.available_width().min(max_width) * scale / units).floor();
    if pixels < 1.0 {
        return;
    }
    let step = pixels / scale;
    let size = egui::Vec2::splat(step * units);
    let (allocated, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Image, true, label));
    let rect = egui::Rect::from_min_size(
        egui::pos2(
            (allocated.min.x * scale).round() / scale,
            (allocated.min.y * scale).round() / scale,
        ),
        size,
    );
    ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == Color::Dark {
                let corner = rect.min + egui::vec2((x + 4) as f32 * step, (y + 4) as f32 * step);
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(corner, egui::Vec2::splat(step)),
                    0.0,
                    Color32::BLACK,
                );
            }
        }
    }
}

fn password_field(
    ui: &mut Ui,
    t: Theme,
    password: &mut String,
    visible: &mut bool,
    title: &str,
) -> egui::Response {
    if !ui.input(|input| input.focused) {
        *visible = false;
    }
    let label = ui.label(theme::title(title, 15.0));
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 38.0 - ui.spacing().item_spacing.x).max(30.0);
        let mut edit = egui::TextEdit::singleline(password)
            .password(!*visible)
            .char_limit(1024)
            .desired_width(width)
            .min_size(egui::vec2(0.0, 35.0))
            .show(ui);
        edit.state.clear_undoer();
        edit.state.store(ui.ctx(), edit.response.id);
        let (icon, action) = if *visible {
            (Icon::Eye, "Hide password")
        } else {
            (Icon::EyeOff, "Show password")
        };
        if theme::control(ui, t, icon, action).clicked() {
            *visible = !*visible;
        }
        egui::Response::clone(&edit.response).labelled_by(label.id)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app() -> Cairn {
        Cairn::new(std::env::temp_dir().join(format!(
            "cairn-desktop-view-{}",
            hex::encode(wallet::random::<16>().unwrap())
        )))
    }

    fn frame(ctx: &egui::Context, app: &mut Cairn, width: f32) -> egui::FullOutput {
        frame_with_events(ctx, app, width, Vec::new())
    }

    fn frame_with_events(
        ctx: &egui::Context,
        app: &mut Cairn,
        width: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 760.0),
            )),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| app.render(ui))
    }

    #[test]
    fn password_reveal_is_local_and_resets_on_window_focus_loss() {
        fn contains_clear_text(output: &egui::FullOutput, secret: &str) -> bool {
            fn matches(shape: &egui::Shape, secret: &str) -> bool {
                match shape {
                    egui::Shape::Text(text) => text.galley.text() == secret,
                    egui::Shape::Vec(shapes) => shapes.iter().any(|shape| matches(shape, secret)),
                    _ => false,
                }
            }
            output
                .shapes
                .iter()
                .any(|shape| matches(&shape.shape, secret))
        }

        let ctx = egui::Context::default();
        let secret = "Display test only";
        let mut value = String::from(secret);
        let mut visible = false;
        let mut render = |visible: &mut bool, focused| {
            ctx.run_ui(
                egui::RawInput {
                    focused,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        password_field(
                            ui,
                            Theme::new(false),
                            &mut value,
                            visible,
                            "Wallet password",
                        );
                    });
                },
            )
        };
        assert!(!contains_clear_text(&render(&mut visible, true), secret));
        visible = true;
        assert!(contains_clear_text(&render(&mut visible, true), secret));
        assert!(!contains_clear_text(&render(&mut visible, false), secret));
        assert!(!visible);
        assert_eq!(value, secret);
    }

    #[test]
    fn wallet_header_opens_saved_create_and_restore_choices() {
        fn label_center(output: &egui::FullOutput, text: &str) -> egui::Pos2 {
            fn find(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
                match shape {
                    egui::Shape::Text(label) if label.galley.text() == text => {
                        Some(label.pos + label.galley.size() * 0.5)
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, text)),
                    _ => None,
                }
            }
            output
                .shapes
                .iter()
                .find_map(|shape| find(&shape.shape, text))
                .unwrap_or_else(|| panic!("missing label {text}"))
        }
        fn click(ctx: &egui::Context, app: &mut Cairn, width: f32, pos: egui::Pos2) {
            for pressed in [true, false] {
                frame_with_events(
                    ctx,
                    app,
                    width,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
        }

        for (width, action) in [
            (1180.0, "Weekend.wallet"),
            (340.0, "Create wallet…"),
            (1180.0, "Restore backup…"),
        ] {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            let mut app = test_app();
            let saved = app.wallet_settings().join("Weekend.wallet");
            app.saved_wallets.push(saved.clone());
            app.address = wallet::address(Network::named("regtest").unwrap(), [42; 32]).unwrap();
            let _ = frame(&ctx, &mut app, width);
            let initial = frame(&ctx, &mut app, width);
            let control = label_center(&initial, "Your wallet");
            click(&ctx, &mut app, width, control);
            assert!(app.wallet_picker, "wallet control did not open at {width}");
            let _ = frame(&ctx, &mut app, width);
            let picker = frame(&ctx, &mut app, width);
            for label in [
                "Saved wallets",
                "Weekend.wallet",
                "Create wallet…",
                "Restore backup…",
            ] {
                let _ = label_center(&picker, label);
            }
            click(&ctx, &mut app, width, label_center(&picker, action));
            assert!(
                !app.wallet_picker,
                "wallet picker stayed open after {action}"
            );
            match action {
                "Weekend.wallet" => {
                    assert_eq!(app.view, View::Wallet);
                    assert_eq!(app.wallet.path(), saved);
                    assert!(app.address.is_empty());
                }
                "Create wallet…" => assert!(app.creation.is_some()),
                _ => assert!(matches!(app.picker, Some(Picker::NewWallet))),
            }
        }
    }

    fn visible_text(shape: &egui::Shape, text: &mut String) {
        match shape {
            egui::Shape::Text(label) => {
                text.push_str(label.galley.text());
                text.push('\n');
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    visible_text(shape, text);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn decimal_conversion_does_not_round() {
        assert_eq!(amount("123.00000001").unwrap(), 12_300_000_001);
        assert_eq!(crn(12_300_000_001), "123.00000001 CRN");
        for bad in ["1e5", "1.000000001", "-1", ".2", "184467440738"] {
            assert!(amount(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn background_reads_cannot_restore_a_locked_wallet() {
        let ctx = egui::Context::default();
        let mut app = test_app();
        app.next_refresh = Instant::now() + Duration::from_secs(10);
        let address = wallet::address(Network::named("regtest").unwrap(), [42; 32]).unwrap();
        app.address = address.clone();
        let (send, result) = mpsc::sync_channel(1);
        app.background_view = Some(BackgroundView {
            network: app.network,
            profile: app.profile.path(),
            address: address.clone(),
            revision: app.refresh_revision,
            result,
        });
        app.clear_wallet_view();
        send.send(Overview {
            address,
            balance: json!({"spendable":"100000000"}),
            ..Overview::default()
        })
        .unwrap();
        app.refresh_in_background(&ctx);
        assert!(app.address.is_empty());
        assert!(app.balance.is_null());
        assert!(app.background_view.is_none());
    }

    #[test]
    fn views_render_at_compact_and_desktop_widths() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut app = test_app();
        app.address = wallet::address(Network::named("regtest").unwrap(), [42; 32]).unwrap();
        for (width, dark) in [
            (340.0, true),
            (740.0, false),
            (810.0, true),
            (1180.0, false),
        ] {
            app.dark = dark;
            for view in [
                View::Overview,
                View::History,
                View::Send,
                View::Receive,
                View::Wallet,
                View::Node,
            ] {
                app.view = view;
                let output = frame(&ctx, &mut app, width);
                assert!(!output.shapes.is_empty());
                if width == 1180.0 && view == View::Overview {
                    let mut text = String::new();
                    for shape in output.shapes {
                        visible_text(&shape.shape, &mut text);
                    }
                    assert!(
                        text.contains("Pair a phone") && text.contains("Wallet & backup"),
                        "{text:?}"
                    );
                    assert!(text.contains("Funds breakdown"), "{text:?}");
                    assert!(text.contains("Reserved"), "{text:?}");
                }
            }
        }
    }

    #[test]
    fn activity_cards_and_funding_message_render_in_both_layouts() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut app = test_app();
        app.address = wallet::address(Network::named("regtest").unwrap(), [42; 32]).unwrap();
        app.history = json!({"entries": [
            {"net":"5000000000","coinbase":true,"height":13,"confirmations":4,"txid":"a".repeat(64)},
            {"net":"-400000000","coinbase":false,"height":12,"confirmations":5,"txid":"b".repeat(64)}
        ]});
        for (width, dark) in [(340.0, true), (1180.0, false)] {
            app.dark = dark;
            app.view = View::History;
            let mut text = String::new();
            for shape in frame(&ctx, &mut app, width).shapes {
                visible_text(&shape.shape, &mut text);
            }
            for expected in [
                "Mining reward",
                "Block #13",
                "4 confirmations",
                "Copy transaction ID",
                "Sent",
            ] {
                assert!(
                    text.contains(expected),
                    "{expected} missing at {width}: {text:?}"
                );
            }
            app.view = View::Send;
            app.funding_error = Some(wallet::FundingError {
                required: 645_000_001_000,
                available: 650_000_000_000,
                input_limit: Some(640_000_000_000),
            });
            for hide in [false, true] {
                app.hide = hide;
                let mut text = String::new();
                for shape in frame(&ctx, &mut app, width).shapes {
                    visible_text(&shape.shape, &mut text);
                }
                assert!(text.contains("Split this payment"), "{text:?}");
                assert_eq!(text.contains("6400"), !hide, "{text:?}");
            }
            app.hide = false;
        }
    }

    #[test]
    fn private_values_stay_hidden_on_overview_send_and_activity() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut app = test_app();
        app.address = wallet::address(Network::named("regtest").unwrap(), [42; 32]).unwrap();
        app.hide = true;
        app.balance = json!({"spendable":"987650000000","confirmed":"554040000000"});
        app.history = json!({"entries":[{"net":"123450000000","confirmations":42}]});
        for view in [View::Overview, View::Send, View::History] {
            app.view = view;
            let output = frame(&ctx, &mut app, 1180.0);
            let mut text = String::new();
            for shape in output.shapes {
                visible_text(&shape.shape, &mut text);
            }
            assert!(text.contains("••••••"), "{view:?} was rendered as {text:?}");
            for amount in ["9876.5", "5540.4", "1234.5"] {
                assert!(!text.contains(amount), "{amount} appeared in a hidden view");
            }
        }
    }

    #[test]
    fn selected_backup_paths_save_and_restore_an_encrypted_wallet() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        fn await_update(app: &mut Cairn, ctx: &egui::Context) {
            let timeout = Instant::now() + Duration::from_secs(20);
            while app.task.is_some() {
                assert!(Instant::now() < timeout, "wallet task timed out");
                app.collect(ctx);
                thread::sleep(Duration::from_millis(10));
            }
            assert!(
                !matches!(app.notice_content(), Some(Notice::Error(_))),
                "{:?}",
                app.notice
            );
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("cairn-path-test-{}-{now}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let dir = Scratch(dir);
        let mut app = Cairn::new(dir.0.clone());
        app.profile.set(dir.0.join("unused-profile"));
        let ctx = egui::Context::default();
        let source = dir.0.join("source.wallet");
        let backup = dir.0.join("Backup copy.wallet");
        let recovered = dir.0.join("Recovered wallet.wallet");
        let test_password = "disposable-regtest-fixture";
        let (net, _, _) = app.paths();
        let expected = wallet::create(&source, net, test_password.as_bytes()).unwrap();

        app.apply_path(&ctx, Picker::OpenWallet, source.clone());
        assert!(app.address.is_empty());
        app.refresh(&ctx, Refresh::Wallet);
        await_update(&mut app, &ctx);
        assert!(app.address.is_empty());
        app.unlock_selected(&ctx);
        assert!(app.task.is_none());
        assert!(app.saved_wallets.is_empty());

        app.wallet_password = "deliberately incorrect".into();
        app.unlock_selected(&ctx);
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.task.is_some() {
            assert!(Instant::now() < deadline);
            app.collect(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            matches!(app.notice_content(), Some(Notice::Error(text)) if text == "Incorrect wallet password.")
        );
        assert!(app.address.is_empty());
        assert!(app.saved_wallets.is_empty());
        assert!(app.wallet_password.is_empty());

        app.wallet_password = test_password.into();
        app.unlock_selected(&ctx);
        await_update(&mut app, &ctx);
        assert_eq!(app.address, expected);
        assert!(
            matches!(app.notice_content(), Some(Notice::Success(text)) if text == "Wallet unlocked.")
        );
        app.apply_path(&ctx, Picker::SaveBackup, backup.clone());
        await_update(&mut app, &ctx);
        assert!(backup.is_file());
        assert!(
            matches!(app.notice_content(), Some(Notice::Success(text)) if text == "Encrypted backup saved.")
        );

        app.apply_path(&ctx, Picker::NewWallet, recovered.clone());
        assert!(app.address.is_empty());
        app.wallet_password = test_password.into();
        app.apply_path(&ctx, Picker::RestoreBackup, backup);
        await_update(&mut app, &ctx);
        assert_eq!(app.address, expected);
        assert!(recovered.is_file());
        assert!(app.wallet_password.is_empty());
        assert!(
            matches!(app.notice_content(), Some(Notice::Success(text)) if text == "Wallet restored from backup.")
        );
        assert_eq!(app.saved_wallets, [recovered.clone(), source.clone()]);

        let mut reopened = Cairn::new(dir.0.clone());
        assert_eq!(reopened.saved_wallets, [recovered.clone(), source.clone()]);
        assert_eq!(reopened.wallet.path(), recovered);
        reopened.refresh(&ctx, Refresh::Background);
        await_update(&mut reopened, &ctx);
        assert!(reopened.address.is_empty());
        assert!(reopened.balance.is_null());
        assert!(reopened.history.is_null());
        assert!(reopened.notice.is_none());

        reopened.network = "testnet";
        reopened.select_network();
        assert!(reopened.saved_wallets.is_empty());

        app.clear_wallet_view();
        app.refresh(&ctx, Refresh::Wallet);
        await_update(&mut app, &ctx);
        assert!(app.address.is_empty());
        assert!(app.history.is_null());

        assert_eq!(
            saved_wallets::remember(&app.wallet_settings(), &source).unwrap(),
            [source.clone(), recovered.clone()]
        );
        assert_eq!(
            saved_wallets::forget(&app.wallet_settings(), &source).unwrap(),
            [recovered]
        );
        assert!(source.is_file());
    }

    #[test]
    fn wallet_creation_uses_the_network_chosen_in_its_dialog() -> RunResult<()> {
        let directory = std::env::temp_dir().join(format!(
            "cairn-create-test-{}",
            hex::encode(wallet::random::<16>()?)
        ));
        let ctx = egui::Context::default();
        let mut app = Cairn::new(directory.clone());
        let mut creation = NewWallet::new(&directory, "testnet");
        let path = creation.path.path();
        assert!(
            path.starts_with(directory.join(Network::named("testnet").unwrap().storage_name()))
        );
        creation.password = Zeroizing::new("disposable-testnet-wallet".into());
        creation.confirmation = Zeroizing::new("different confirmation".into());
        app.creation = Some(creation);
        app.submit_new_wallet(&ctx);
        assert!(app.task.is_none());
        assert_eq!(app.network, "regtest");
        assert!(!path.exists());
        let creation = app.creation.as_mut().unwrap();
        assert_eq!(creation.error, "The passwords do not match.");
        creation.confirmation = creation.password.clone();

        app.submit_new_wallet(&ctx);
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.task.is_some() {
            assert!(Instant::now() < deadline, "wallet creation timed out");
            app.collect(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(app.creation.is_none(), "{:?}", app.notice);
        assert_eq!(app.network, "testnet");
        assert_eq!(app.profile.path(), directory.join("testnet-37m/node-v2"));
        assert_eq!(app.saved_wallets.as_slice(), std::slice::from_ref(&path));
        let testnet = Network::named("testnet")?;
        let key = wallet::unlock(&path, testnet, b"disposable-testnet-wallet")?;
        assert_eq!(
            app.address,
            wallet::address(testnet, key.verifying_key().to_bytes())?
        );
        assert!(wallet::public(&path, Network::named("regtest")?).is_err());
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn node_feedback_distinguishes_a_connection_from_a_selected_folder() -> RunResult<()> {
        use cairn_rust::{
            node::Engine,
            rpc::Admin,
            store::{DEFAULT_DISK, Store},
        };
        use std::sync::{Arc, atomic::Ordering};

        let offline = Overview::default();
        assert!(offline.notice(Refresh::Background).is_none());
        assert!(matches!(
            offline.notice(Refresh::Node),
            Some(Notice::Warning(_))
        ));
        assert!(
            matches!(offline.notice(Refresh::NodeFolder), Some(Notice::Warning(text)) if text.contains("Node folder selected"))
        );
        let directory = std::env::temp_dir().join(format!(
            "cairn-notice-test-{}",
            hex::encode(wallet::random::<16>()?)
        ));
        std::fs::create_dir(&directory)?;
        let net = Network::named("regtest")?;
        let online = (|| -> RunResult<Overview> {
            let engine = Arc::new(Engine::new(Store::open(
                &directory,
                net,
                None,
                DEFAULT_DISK,
            )?));
            let admin = Admin::bind(&directory, net, 0)?;
            let server_engine = engine.clone();
            let server = thread::spawn(move || admin.serve(server_engine));
            let overview = Overview::load(net, &directory, String::new());
            engine.stop.store(true, Ordering::Release);
            server.join().map_err(|_| "test-node-worker")??;
            Ok(overview)
        })();
        std::fs::remove_dir_all(directory)?;
        let online = online?;
        assert_eq!(online.status["height"], 0);
        for action in [Refresh::Node, Refresh::NodeFolder] {
            assert!(
                matches!(online.notice(action), Some(Notice::Success(text)) if text == "Node connected.")
            );
        }
        Ok(())
    }

    #[test]
    fn bank_header_and_primary_actions_stay_inside_resized_windows() {
        for width in [340.0, 420.0, 660.0, 889.0, 890.0, 1180.0, 1710.0] {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            let mut app = test_app();
            let near_cap = "36999999.99999999";
            app.balance = json!({"spendable": "3699999999999999", "confirmed": "3699999999999999"});
            app.address = wallet::address(Network::named("regtest").unwrap(), [42; 32]).unwrap();
            let _ = frame(&ctx, &mut app, width);
            let output = frame(&ctx, &mut app, width);
            let visible_text = |label: &str| {
                output.shapes.iter().find_map(|shape| {
                    let egui::Shape::Text(text) = &shape.shape else {
                        return None;
                    };
                    if text.galley.text() != label {
                        return None;
                    }
                    let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                    (rect.left() >= shape.clip_rect.left() - 0.5
                        && rect.right() <= shape.clip_rect.right() + 0.5
                        && rect.left() >= 0.0
                        && rect.right() <= width)
                        .then_some(rect)
                })
            };
            for name in [
                "Cairn",
                "Your wallet",
                "Regtest",
                "Spendable balance",
                near_cap,
                "CRN",
            ] {
                assert!(visible_text(name).is_some(), "{name} clipped at {width}");
            }
            let wallet = visible_text("Your wallet").unwrap();
            let network = visible_text("Regtest").unwrap();
            assert!(
                !wallet.intersects(network),
                "overlapping controls at {width}"
            );
            if width < 890.0 {
                assert!(visible_text("Cairn").unwrap().bottom() < wallet.top());
            }
        }
    }

    #[test]
    fn compact_toast_stays_at_the_bottom_without_moving_the_page() {
        fn label_y(output: &egui::FullOutput, text: &str) -> f32 {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(label) = &shape.shape
                        && label.galley.text() == text
                    {
                        Some(label.pos.y)
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| panic!("missing label {text}"))
        }

        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut app = test_app();
        for (view, heading) in [
            (View::Wallet, "Wallet & backup"),
            (View::Node, "Node & mining"),
            (View::Overview, "Spendable balance"),
        ] {
            app.view = view;
            app.notice = None;
            let normal = frame(&ctx, &mut app, 340.0);
            app.notify(Notice::Success("Wallet unlocked.".into()));
            let _ = frame(&ctx, &mut app, 340.0);
            let shown = frame(&ctx, &mut app, 340.0);
            assert!(label_y(&shown, "Wallet unlocked.") > 600.0);
            assert_eq!(label_y(&normal, heading), label_y(&shown, heading));
        }
    }

    #[test]
    fn notifications_expire_without_dismissal() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let mut app = test_app();
        for (notice, seconds) in [
            (Notice::Success("Wallet opened.".into()), 5),
            (Notice::Info("Choose a new wallet location.".into()), 8),
            (Notice::Error("Wallet file not found.".into()), 12),
        ] {
            app.notice = Some(Notification::new(notice, now));
            assert_eq!(
                app.notification_opacity(&ctx, now + Duration::from_secs(seconds - 1)),
                1.0
            );
            assert!(app.notice_content().is_some());
            let near_end = now + Duration::from_secs(seconds) - Duration::from_millis(150);
            assert!(app.notification_opacity(&ctx, near_end) < 0.5);
            assert!(app.notice_content().is_some());
            app.notification_opacity(&ctx, now + Duration::from_secs(seconds));
            assert!(app.notice_content().is_none());
        }
    }

    #[test]
    fn qr_keeps_a_white_quiet_zone_at_fractional_scaling() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.25);
        let code = QrCode::new(b"cairn receiving address").unwrap();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            draw_address_code(ui, &code, 230.0, "QR test");
        });
        let rects: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|entry| {
                if let egui::Shape::Rect(rect) = &entry.shape {
                    Some(rect)
                } else {
                    None
                }
            })
            .collect();
        let module = rects
            .iter()
            .find(|rect| rect.fill == Color32::BLACK)
            .unwrap();
        let white = rects
            .iter()
            .find(|rect| rect.fill == Color32::WHITE)
            .unwrap();
        let quiet = module.rect.width() * 4.0 - 0.01;
        let inset = white.rect.shrink(quiet);
        assert!(
            rects
                .iter()
                .filter(|rect| rect.fill == Color32::BLACK)
                .all(|rect| inset.contains_rect(rect.rect))
        );
        let physical_width = module.rect.width() * output.pixels_per_point;
        assert!((physical_width - physical_width.round()).abs() < 0.01);
    }
}
