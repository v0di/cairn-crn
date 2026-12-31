#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod dialogs;
mod local_profiles;
mod model;
mod node_view;
mod operator;
use cairn_wallet_desktop::preferences;
mod qr;
mod routes;
mod statement;
use cairn_wallet_desktop::style;

use dialogs::AuthDialog;
use eframe::egui::{
    self, Align, FontId, Layout, Margin, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2,
};
use model::{Command, Service, WatchScope, date, format_amount, network_name, str_field};
use operator::{MiningForm, NodeOptions, OperatorDialog};
use routes::{Forms, NetworkSetup};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use style::{Icon, Theme, action, card, heading, icon, rgb};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Activity,
    Network,
    #[cfg(feature = "visual-fixtures")]
    Mining,
    Settings,
    Details,
    Review,
    Authorize,
    Result,
    Receive,
}

impl Page {
    fn wallet_required(self) -> bool {
        match self {
            Self::Network | Self::Settings => false,
            #[cfg(feature = "visual-fixtures")]
            Self::Mining => false,
            _ => true,
        }
    }

    fn payment_back(self) -> Option<Self> {
        match self {
            Self::Review => Some(Self::Details),
            Self::Authorize => Some(Self::Review),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Activity => "Activity",
            Self::Network => "Network",
            #[cfg(feature = "visual-fixtures")]
            Self::Mining => "Mining",
            Self::Settings => "Settings",
            Self::Details => "Send CRN",
            Self::Review => "Review payment",
            Self::Authorize => "Authorize payment",
            Self::Result => "Payment status",
            Self::Receive => "Receive CRN",
        }
    }
}

const ACTIVITY_WIDE_ROW_HEIGHT: f32 = 44.;

const NAVIGATION: [(Page, Icon); 4] = [
    (Page::Overview, Icon::Dashboard),
    (Page::Activity, Icon::Activity),
    (Page::Network, Icon::Network),
    (Page::Settings, Icon::Settings),
];
const TOOLBAR_ICON_SIZE: egui::Vec2 = vec2(34., 37.);

struct ActivityFilter {
    source_len: usize,
    direction: usize,
    query: String,
    matches: Vec<usize>,
}

struct Wallet {
    root: PathBuf,
    service: Option<Service>,
    forms: Forms,
    generation: u64,
    busy: Option<&'static str>,
    refresh_pending: bool,
    lock_pending: bool,
    identity_ready: bool,
    smoke_frames: u8,
    watch_scope: Option<WatchScope>,
    watch_pending: bool,
    watch_after: Instant,
    wallet_revision: Option<String>,
    auth: Option<AuthDialog>,
    phone_details: bool,
    phone_target: Option<(String, String)>,
    phone_address: String,
    phone_fingerprint: String,
    phone_code: String,
    phone_qr: Option<egui::TextureHandle>,
    remote_form: Option<dialogs::RemoteNodeForm>,
    local_node_picker: bool,
    receive_qr: Option<(String, egui::TextureHandle)>,
    node_options: Option<NodeOptions>,
    mining_form: MiningForm,
    closing_for_mining: bool,
    operator_dialog: Option<OperatorDialog>,
    notice: Option<(Instant, String, bool)>,
    idle_minutes: u64,
    last_input: Instant,
    #[cfg(feature = "visual-fixtures")]
    start: Instant,
    next_refresh: Instant,
    next_wallet_scan: Instant,
    wallet_scan_pending: bool,
    network: String,
    directory_network: Option<String>,
    directory_profile: Value,
    pending_network: Option<NetworkSetup>,
    appearance: String,
    profile: Value,
    balance: Value,
    showing_snapshot: bool,
    balance_height: Option<u64>,
    activity: Value,
    activity_filter: Option<ActivityFilter>,
    activity_selection: Option<usize>,
    history_paged: bool,
    history_retry: bool,
    node: Value,
    saved_nodes: Value,
    node_filters: node_view::NodeFilters,
    traffic_open: bool,
    sync_open: bool,
    node_page: usize,
    node_detail: Option<Value>,
    node_rename: Option<routes::NodeRename>,
    reviewed: Value,
    page: Page,
    hidden: bool,
    reveal: bool,
    password: String,
    focus_password: bool,
    error: String,
    contact: Option<u64>,
    mark: egui::TextureHandle,
    #[cfg(feature = "visual-fixtures")]
    fixture: Option<Fixture>,
}

#[cfg(feature = "visual-fixtures")]
struct Fixture {
    path: PathBuf,
    requested: bool,
    hover_at: Option<egui::Pos2>,
}

impl Wallet {
    fn new(ctx: &egui::Context, root: PathBuf) -> Self {
        style::fonts(ctx);
        let load = |label, bytes: &[u8]| {
            let image = image::load_from_memory(bytes)
                .expect("Bundled Cairn wallet artwork")
                .into_rgba8();
            ctx.load_texture(
                label,
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        };
        let mark = load(
            "official Cairn mountain",
            include_bytes!("../../assets/cairn-mark.png"),
        );
        Self {
            root,
            service: None,
            forms: Forms::default(),
            generation: 0,
            busy: None,
            refresh_pending: false,
            lock_pending: false,
            identity_ready: false,
            smoke_frames: 0,
            watch_scope: None,
            watch_pending: false,
            watch_after: Instant::now(),
            wallet_revision: None,
            auth: None,
            phone_details: false,
            phone_target: None,
            phone_address: String::new(),
            phone_fingerprint: String::new(),
            phone_code: String::new(),
            phone_qr: None,
            remote_form: None,
            local_node_picker: false,
            receive_qr: None,
            node_options: None,
            mining_form: MiningForm::default(),
            closing_for_mining: false,
            operator_dialog: None,
            notice: None,
            idle_minutes: 5,
            last_input: Instant::now(),
            #[cfg(feature = "visual-fixtures")]
            start: Instant::now(),
            next_refresh: Instant::now() + Duration::from_secs(1),
            next_wallet_scan: Instant::now() + Duration::from_secs(3),
            wallet_scan_pending: false,
            network: "testnet".into(),
            directory_network: None,
            directory_profile: Value::Null,
            pending_network: None,
            appearance: "system".into(),
            profile: Value::Null,
            balance: Value::Null,
            showing_snapshot: false,
            balance_height: None,
            activity: Value::Null,
            activity_filter: None,
            activity_selection: None,
            history_paged: false,
            history_retry: false,
            node: Value::Null,
            saved_nodes: Value::Null,
            node_filters: node_view::NodeFilters::default(),
            traffic_open: false,
            sync_open: false,
            node_page: 0,
            node_detail: None,
            node_rename: None,
            reviewed: Value::Null,
            page: Page::Overview,
            hidden: false,
            reveal: false,
            password: String::new(),
            focus_password: false,
            error: String::new(),
            contact: None,
            mark,
            #[cfg(feature = "visual-fixtures")]
            fixture: None,
        }
    }

    fn live(ctx: &egui::Context, root: PathBuf, network: cairn::Network, smoke_test: bool) -> Self {
        let mut app = Self::new(ctx, root);
        app.network = network.name().into();
        app.smoke_frames = if smoke_test { 24 } else { 0 };
        app.appearance = preferences::appearance(&app.root).into();
        app.idle_minutes = preferences::Preferences::load(&app.root).idle_minutes;
        app.service = Some(Service::start(app.root.clone(), ctx.clone()));
        app.send("open", Command::Open(app.network.clone()));
        app
    }

    fn send(&mut self, kind: &'static str, job: Command) {
        if self.lock_pending && kind != "lock" {
            return;
        }
        if self.busy.is_none()
            && self
                .service
                .as_ref()
                .is_some_and(|service| service.post(kind, self.generation, job))
        {
            self.busy = Some(kind);
            self.error.clear();
        }
    }

    fn call(&mut self, kind: &'static str, value: Value) {
        self.send(kind, Command::Call(value, Zeroizing::default()));
    }

    fn authorize(&mut self, kind: &'static str, value: Value) {
        if self.busy.is_some() {
            return;
        }
        let password = Zeroizing::new(self.password.as_bytes().to_vec());
        self.password.zeroize();
        self.reveal = false;
        self.send(kind, Command::Call(value, password));
    }

    fn locked(&self) -> bool {
        self.profile["hasWallet"] == true && self.profile["locked"] != false
    }

    fn page_needs_unlock(&self) -> bool {
        self.locked() && self.page.wallet_required()
    }

    fn clear_private(&mut self) {
        self.forms.clear_private();

        self.pending_network = None;
        self.password.zeroize();
        self.reveal = false;
        self.focus_password = false;
        self.balance = Value::Null;
        self.showing_snapshot = false;
        self.balance_height = None;
        self.reset_activity(Value::Null);
        self.reviewed = Value::Null;
        self.contact = None;
        self.receive_qr = None;
        self.reset_operator();
        self.node_detail = None;
        self.node_rename = None;
        self.close_phone_details();
        self.remote_form = None;
        self.local_node_picker = false;
        self.profile["address"] = Value::Null;
        self.profile["recipients"] = Value::Null;
        self.profile["uncertain"] = Value::Null;
        self.profile["locked"] = json!(true);
    }

    fn lock_wallet(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.busy = None;
        self.clear_private();
        self.refresh_pending = false;
        self.open_auth(AuthDialog::Unlock);
        self.lock_pending = true;
        self.post_pending_lock();
    }

    fn post_pending_lock(&mut self) {
        if self.lock_pending && self.busy != Some("lock") {
            self.call("lock", json!({"op":"lock"}));
        }
    }

    fn process(&mut self, ctx: &egui::Context) {
        while let Some(reply) = self
            .service
            .as_ref()
            .and_then(|service| service.replies.try_recv().ok())
        {
            if reply.kind == "stop-mining" {
                self.mining_stopped();
                if let Err(error) = reply.value {
                    self.fail(&error);
                }
                continue;
            }
            if reply.kind == "wallet-discovery" {
                self.wallet_scan_pending = false;
                if reply.context == self.generation
                    && self.busy.is_none()
                    && let Ok(value) = reply.value
                {
                    self.update_wallet_catalog(value);
                }
                continue;
            }
            if reply.context != self.generation {
                continue;
            }
            if reply.kind == "fee-preview" {
                self.apply_fee_preview(reply.value);
                continue;
            }
            if matches!(reply.kind, "node-status" | "wallet-view" | "payment-status") {
                self.refresh_pending = false;
            } else {
                self.busy = None;
            }
            match reply.value {
                Ok(value) => match reply.kind {
                    "open" | "lock" | "select-wallet" | "create-wallet" | "restore-wallet"
                    | "remove-wallet" => {
                        if reply.kind == "lock" {
                            self.lock_pending = false;
                        }
                        if reply.kind != "lock" {
                            self.clear_private();
                        }
                        // An auto-lock can be queued behind creation on a different network.
                        // Read the network from the workspace that actually handled the lock.
                        if let Some(network) = value["network"].as_str()
                            && network != self.network
                        {
                            self.identity_ready = false;
                            self.network = network.into();
                            self.node = Value::Null;
                            self.saved_nodes = Value::Null;
                        }
                        if let Some(catalog) = value.get("savedCatalog") {
                            self.saved_nodes = catalog.clone();
                        }
                        let keep_unlock = reply.kind == "lock"
                            && self.auth == Some(AuthDialog::Unlock)
                            && self.profile["walletId"] == value["walletId"]
                            && self.profile["network"] == value["network"];
                        self.profile = value;
                        self.forms.reset_setup();
                        self.forms.add_wallet = false;
                        if reply.kind == "remove-wallet" {
                            self.auth = Some(AuthDialog::Switch);
                            self.feedback("Wallet file deleted");
                        } else if !self.locked() {
                            self.auth = None;
                        } else if !keep_unlock {
                            self.open_auth(AuthDialog::Unlock);
                        }
                        self.next_refresh = Instant::now();
                    }
                    "wallet-directory" | "wallet-directory-read" => {
                        self.apply_directory_reply(value);
                        if reply.kind == "wallet-directory" {
                            self.feedback("Wallet directory saved");
                        }
                    }
                    "unlock" => {
                        let mut value = value;
                        self.apply_cached_balance(&mut value);
                        self.profile = value;
                        self.auth = None;
                        self.last_input = Instant::now();
                        self.feedback("Wallet unlocked");
                        self.next_refresh = Instant::now();
                    }
                    "node-status" | "reconnect" => {
                        let mut status = value;
                        if let Some(catalog) = status
                            .as_object_mut()
                            .and_then(|row| row.remove("savedCatalog"))
                        {
                            self.saved_nodes = catalog;
                        }
                        self.apply_mining_status(&status["mining"]);
                        update_node(&mut self.node, status);
                    }
                    "phone-info" => {
                        if self.phone_details {
                            self.phone_address = str_field(&value, "address").to_owned();
                            self.phone_fingerprint = str_field(&value, "fingerprint").to_owned();
                            self.phone_code = str_field(&value, "code").to_owned();
                        }
                    }
                    "wallet-view" => {
                        let mut value = value;
                        self.refresh_activity(value["history"].take());
                        self.showing_snapshot = false;
                        self.balance = value["balance"].take();
                        self.balance_height = value["height"].as_u64();
                        self.contact = Some(cairn::now());
                    }
                    _ => self.apply_route_reply(reply.kind, value),
                },
                Err(error) => {
                    if reply.kind == "lock" {
                        self.lock_pending = false;
                        self.identity_ready = false;
                        self.service = None;
                        self.profile = Value::Null;
                    }
                    if reply.kind == "wallet-view" {
                        self.wallet_revision = None;
                        self.watch_after = Instant::now() + Duration::from_secs(2);
                    }
                    if error == "wallet-saved-node-unavailable" {
                        self.pending_network = None;
                        self.forms.reset_setup();
                        self.forms.add_wallet = false;
                    }
                    if reply.kind == "history" {
                        self.history_retry = true;
                        if error == "tip-changed-retry" {
                            self.next_refresh = Instant::now();
                        }
                    }
                    if reply.kind == "transaction-sender" {
                        self.forms.detail["sender"] = json!("Unavailable");
                    } else if !matches!(
                        reply.kind,
                        "node-status" | "wallet-view" | "payment-status"
                    ) {
                        if reply.kind == "send" && self.page == Page::Authorize {
                            self.reviewed = Value::Null;
                            self.page = Page::Details;
                        }
                        self.fail(&error);
                        if reply.kind == "start-mining" {
                            self.mining_did_not_start();
                        }
                        self.focus_password = matches!(
                            reply.kind,
                            "unlock"
                                | "create-wallet"
                                | "restore-wallet"
                                | "save-node-wallet"
                                | "send"
                                | "backup"
                                | "remove-wallet"
                        );
                    }
                }
            }
        }
        self.post_pending_lock();
        if self.profile["locked"] == false
            && (ctx.input(|i| i.viewport().minimized == Some(true))
                || self.last_input.elapsed() >= Duration::from_secs(self.idle_minutes * 60))
        {
            self.lock_wallet();
        } else if ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { .. }
                        | egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Touch { .. }
                )
            })
        }) {
            self.last_input = Instant::now();
        }
        self.watch_wallet_state(ctx);
        let payment_status = (self.page == Page::Result && !self.locked())
            .then(|| self.forms.outgoing["txid"].as_str())
            .flatten();
        if self.service.is_some()
            && !self.lock_pending
            && (payment_status.is_some() || (self.watch_scope.is_none() && !self.watch_pending))
            && self.busy.is_none()
            && !self.refresh_pending
            && Instant::now() >= self.next_refresh
            && !self.profile.is_null()
        {
            self.next_refresh = Instant::now() + Duration::from_secs(6);

            let (kind, command) = if let Some(id) = payment_status {
                (
                    "payment-status",
                    Command::Call(
                        json!({"op":"payment-status","txid":id}),
                        Zeroizing::default(),
                    ),
                )
            } else {
                (
                    "node-status",
                    Command::NodeStatus {
                        catalog: self.page == Page::Network,
                    },
                )
            };
            self.refresh_pending = self
                .service
                .as_ref()
                .is_some_and(|service| service.post(kind, self.generation, command));
        }
        if self.busy.is_none()
            && !self.lock_pending
            && !self.wallet_scan_pending
            && !self.profile.is_null()
            && Instant::now() >= self.next_wallet_scan
        {
            self.next_wallet_scan = Instant::now() + Duration::from_secs(3);
            self.wallet_scan_pending = self.service.as_ref().is_some_and(|service| {
                service.post(
                    "wallet-discovery",
                    self.generation,
                    Command::Call(json!({"op":"workspace"}), Zeroizing::default()),
                )
            });
        }
        if self.busy.is_some() || self.refresh_pending {
            ctx.request_repaint_after(Duration::from_millis(48));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn watch_wallet_state(&mut self, ctx: &egui::Context) {
        let public = matches!(
            self.profile["mode"]
                .as_str()
                .or_else(|| self.node["mode"].as_str()),
            Some("public" | "trusted")
        );
        let locked = self.profile["locked"] != false;
        let eligible = !self.lock_pending
            && self.busy.is_none()
            && (self.profile["walletId"].is_string()
                || public
                    && self.profile["syncAllWallets"] == true
                    && self.profile["wallets"]
                        .as_array()
                        .is_some_and(|rows| rows.iter().any(|row| row["address"].is_string())))
            && !self.phone_details
            && (public
                || !locked
                    && self.node["state"] == "connected"
                    && matches!(self.page, Page::Overview | Page::Activity | Page::Details))
            && (public && self.profile["syncAllWallets"] == true
                || ctx.input(|input| input.viewport().minimized != Some(true)));
        let scope = if eligible {
            self.active_node().map(|node| WatchScope {
                generation: self.generation,
                network: self.network.clone(),
                wallet: str_field(&self.profile, "walletId").into(),
                node: str_field(node, "id").into(),
                locked,
            })
        } else {
            None
        };
        if scope != self.watch_scope {
            self.watch_scope = scope;
            self.wallet_revision = None;
            self.watch_after = Instant::now();
        }
        if let Some((scope, reply)) = self
            .service
            .as_ref()
            .and_then(|service| service.changes.try_recv().ok())
        {
            self.watch_pending = false;
            if self.watch_scope.as_ref() == Some(&scope) {
                match reply {
                    Ok(value) => {
                        self.apply_mining_status(&value["node"]["mining"]);
                        update_node(&mut self.node, value["node"].clone());
                        self.wallet_revision = value["revision"].as_str().map(str::to_owned);
                        if !scope.locked && value["view"].is_object() {
                            self.refresh_activity(value["view"]["history"].clone());
                            self.balance = value["view"]["balance"].clone();
                            self.balance_height = value["view"]["height"].as_u64();
                            self.showing_snapshot = false;
                            self.contact = Some(cairn::now());
                        } else if !scope.locked && value["unchanged"] == true {
                            self.showing_snapshot = false;
                            self.contact = Some(cairn::now());
                        } else if !scope.locked && value["syncing"] == true {
                            self.showing_snapshot = self.balance.is_object();
                        }
                        let delay = if value["catchingUp"] == true {
                            Duration::from_millis(40)
                        } else if value["node"]["walletSync"]["complete"] == true
                            && value["node"]["walletSync"]["liveUpdates"] == true
                        {
                            Duration::from_millis(300)
                        } else {
                            Duration::from_secs(3)
                        };
                        self.watch_after = Instant::now() + delay;
                    }
                    Err(error) => {
                        self.wallet_revision = None;
                        self.watch_after = Instant::now()
                            + if matches!(error.as_str(), "rpc-method" | "phone-method") {
                                Duration::from_secs(60)
                            } else {
                                Duration::from_secs(3)
                            };
                    }
                }
            }
        }

        if !self.watch_pending
            && Instant::now() >= self.watch_after
            && let Some(scope) = &self.watch_scope
            && let Some(service) = &self.service
        {
            self.watch_pending = service.watch(scope.clone(), self.wallet_revision.clone());
        }
        if self.watch_scope.is_some() && !self.watch_pending {
            ctx.request_repaint_after(self.watch_after.saturating_duration_since(Instant::now()));
        }
    }

    fn update_wallet_catalog(&mut self, mut value: Value) {
        if self.profile["walletId"] != value["walletId"]
            || (self.profile["locked"] == false && value["locked"] != false)
        {
            self.clear_private();
            self.next_refresh = Instant::now();
        }
        if value["savedCatalog"].is_object() {
            self.saved_nodes = value["savedCatalog"].clone();
        } else if value["localConnection"] == true {
            value["nodes"] = self.profile["nodes"].clone();
        }
        self.profile = value;
    }

    fn mark(&self, ui: &mut Ui, width: f32) {
        ui.add(
            egui::Image::new((self.mark.id(), vec2(width, width * 0.5625)))
                .alt_text("CAIRN mountain"),
        );
    }

    fn brand(&self, ui: &mut Ui, theme: Theme, compact: bool) {
        ui.horizontal(|ui| {
            egui::Frame::new()
                .fill(rgb(0xf2f6fd))
                .corner_radius(style::CONTROL_RADIUS)
                .inner_margin(6)
                .show(ui, |ui| self.mark(ui, if compact { 25. } else { 32. }));
            if !compact {
                ui.label(heading("CAIRN", 21., theme.ink));
            }
        });
    }

    fn nav(&mut self, ui: &mut Ui, theme: Theme, compact: bool) {
        self.brand(ui, theme, compact);
        ui.add_space(18.);
        for (page, glyph) in NAVIGATION {
            if page == Page::Network {
                ui.add_space(15.);
                ui.separator();
                ui.add_space(9.);
            }
            let selected_page = match self.page {
                Page::Details | Page::Review | Page::Authorize | Page::Result | Page::Receive => {
                    Page::Overview
                }
                page => page,
            };
            let active = page == selected_page;
            let ink = if active { theme.teal } else { theme.quiet };
            let width = ui.available_width().max(42.);
            let (bounds, response) = ui.allocate_exact_size(vec2(width, 44.), egui::Sense::click());
            if response.hovered() || response.is_pointer_button_down_on() {
                let base = if active { theme.selected } else { theme.fill };
                ui.painter()
                    .rect_filled(bounds, style::CONTROL_RADIUS, theme.hover_fill(base));
            } else if active {
                ui.painter()
                    .rect_filled(bounds, style::CONTROL_RADIUS, theme.selected);
            }
            if response.has_focus() {
                ui.painter().rect_stroke(
                    bounds,
                    style::CONTROL_RADIUS,
                    Stroke::new(2., theme.teal),
                    egui::StrokeKind::Inside,
                );
            }
            let center = if compact {
                bounds.center()
            } else {
                pos2(bounds.left() + 21., bounds.center().y)
            };
            icon(ui.painter(), center, 21., glyph, ink);
            if !compact {
                ui.painter().text(
                    pos2(bounds.left() + 40., center.y),
                    egui::Align2::LEFT_CENTER,
                    page.name(),
                    FontId::new(14., egui::FontFamily::Name("heading".into())),
                    ink,
                );
            }
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, page.name()));
            if response.on_hover_text(page.name()).clicked() {
                self.nav_to(page);
            }
            ui.add_space(2.);
        }
    }

    fn header(&mut self, ui: &mut Ui, theme: Theme, compact: bool) {
        ui.horizontal(|ui| {
            let previous = self.page.payment_back();
            if self.page == Page::Authorize
                && let Some(previous) = previous
                && ui
                    .add_enabled_ui(self.busy.is_none(), |ui| {
                        action(ui, theme, "Back", None, false, vec2(0., 32.))
                    })
                    .inner
                    .on_hover_text(previous.name())
                    .clicked()
            {
                self.nav_to(previous);
            }
            let title = match self.page {
                Page::Receive if compact => "Receive",
                Page::Details | Page::Review | Page::Authorize | Page::Result => "Payments",
                page => page.name(),
            };
            if !compact {
                ui.allocate_ui_with_layout(
                    vec2(175., 34.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.add(egui::Label::new(heading(title, 21., theme.ink)).truncate());
                    },
                );
            }
            let title_start = ui.next_widget_position();
            let controls_start = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let glyph = if self.hidden { Icon::EyeOff } else { Icon::Eye };
                    let hint = if self.hidden {
                        "Show amounts"
                    } else {
                        "Hide amounts"
                    };
                    if self.toolbar_icon(ui, theme, glyph, hint).clicked() {
                        self.hidden = !self.hidden;
                    }
                    if ui
                        .add_enabled_ui(self.profile["hasWallet"] == true, |ui| {
                            self.toolbar_icon(
                                ui,
                                theme,
                                if self.locked() {
                                    Icon::Lock
                                } else {
                                    Icon::LockOpen
                                },
                                if self.locked() {
                                    "Unlock wallet"
                                } else {
                                    "Lock wallet"
                                },
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.open_auth(if self.locked() {
                            AuthDialog::Unlock
                        } else {
                            AuthDialog::Lock
                        });
                    }
                    let (status, color) = match self.node["state"].as_str() {
                        Some("connected") if wallet_syncing(&self.node) => (
                            match self.node["walletSync"]["problem"].as_str() {
                                Some("wallet-filter-quorum-unavailable") => "Waiting for nodes",
                                Some("wallet-node-behind") => "Node catching up",
                                Some("wallet-checkpoint-locked") => "Unlock to resume",
                                Some("wallet-history-pruned") => "Archival node needed",
                                Some(_) => "Scan paused",
                                None => "Wallet syncing",
                            },
                            if self.node["walletSync"]["problem"].is_null() {
                                theme.green
                            } else {
                                theme.amber
                            },
                        ),
                        Some("connected") => (
                            node_view::sync_label(&self.node)
                                .filter(|label| *label != "Peers checked")
                                .unwrap_or("Connected"),
                            theme.green,
                        ),
                        Some("behind") => ("Node behind", theme.green),
                        Some("disconnected") => ("Offline", theme.red),
                        _ if self.active_node().is_some() => ("Checking", theme.amber),
                        _ => ("No node", theme.quiet),
                    };
                    let kind = self.active_node().map(|row| {
                        if row["local"] == false {
                            "wallet"
                        } else if let Some(kind) = self.node["nodeType"].as_str() {
                            kind
                        } else {
                            self.saved_nodes["nodes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .find(|entry| entry["active"] == true && entry["id"] == row["id"])
                                .and_then(|entry| entry["nodeType"].as_str())
                                .unwrap_or("unknown")
                        }
                    });
                    let (bounds, info) =
                        ui.allocate_exact_size(vec2(109., 46.), egui::Sense::click());
                    let network = network_name(&self.network);
                    info.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            kind.map_or_else(
                                || format!("{network}, {status}"),
                                |value| {
                                    format!(
                                        "{network}, {status}, {}",
                                        node_view::node_type(value).0
                                    )
                                },
                            ),
                        )
                    });
                    if info.hovered() || info.has_focus() {
                        ui.painter().rect_filled(
                            bounds,
                            style::CONTROL_RADIUS,
                            theme.hover_fill(theme.fill),
                        );
                    }
                    let details = wallet_sync_details(&self.node);
                    if info.on_hover_text(details).clicked() {
                        self.sync_open = true;
                    }
                    let left = bounds.left() + 4.;
                    let indicator = left + 6.;
                    let label_left = left + 16.;
                    let middle = bounds.center().y;
                    ui.painter().text(
                        pos2(left, middle - 14.),
                        egui::Align2::LEFT_CENTER,
                        network,
                        FontId::new(12., egui::FontFamily::Name("heading".into())),
                        theme.ink,
                    );
                    ui.painter()
                        .circle_filled(pos2(indicator, middle), 3.2, color);
                    ui.painter().text(
                        pos2(label_left, middle),
                        egui::Align2::LEFT_CENTER,
                        status,
                        FontId::proportional(11.),
                        theme.ink,
                    );
                    if let Some(kind) = kind {
                        let (label, glyph) = node_view::node_type(kind);
                        icon(
                            ui.painter(),
                            pos2(indicator, middle + 14.),
                            12.,
                            glyph,
                            theme.quiet,
                        );
                        ui.painter().text(
                            pos2(label_left, middle + 14.),
                            egui::Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(10.5),
                            theme.quiet,
                        );
                    }
                    self.header_traffic(ui, theme, compact);
                    let name = str_field(&self.profile, "name").to_owned();
                    let wallet = if compact {
                        self.toolbar_icon(ui, theme, Icon::Wallet, "Choose wallet")
                    } else {
                        let summary = if name.is_empty() {
                            "Choose wallet".into()
                        } else if name.chars().count() > 18 {
                            format!("{}…", name.chars().take(17).collect::<String>())
                        } else {
                            name.clone()
                        };
                        action(
                            ui,
                            theme,
                            &summary,
                            Some(Icon::Wallet),
                            false,
                            vec2(142., 37.),
                        )
                        .on_hover_text(name)
                    };
                    if wallet.clicked() {
                        self.open_auth(AuthDialog::Switch);
                    }
                    wallet.rect.left()
                })
                .inner;
            let title_width = (controls_start - title_start.x - 6.).min(95.);
            if compact && title_width >= 28. {
                let bounds = Rect::from_center_size(
                    pos2(title_start.x + title_width * 0.5, title_start.y),
                    vec2(title_width, 34.),
                );
                let mut title_ui = ui.new_child(
                    UiBuilder::new()
                        .id_salt("compact-page-title")
                        .max_rect(bounds)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                title_ui.shrink_clip_rect(bounds);
                title_ui.add(egui::Label::new(heading(title, 15., theme.ink)).truncate());
            }
        });
    }

    fn header_traffic(&mut self, ui: &mut Ui, theme: Theme, compact: bool) {
        let (bounds, response) = ui.allocate_exact_size(
            vec2(if compact { 28. } else { 90. }, 43.),
            egui::Sense::click(),
        );
        let summary = node_view::traffic_status(&self.node);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &summary));
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(bounds, style::CONTROL_RADIUS, theme.hover_fill(theme.fill));
        }
        for (offset, glyph, field) in [
            (-9., Icon::Download, "downRate"),
            (9., Icon::Upload, "upRate"),
        ] {
            let x = bounds.left() + 13.;
            let y = bounds.center().y + offset;
            icon(ui.painter(), pos2(x, y), 13., glyph, theme.quiet);
            if !compact {
                let label = self.node["traffic"][field].as_u64().map_or_else(
                    || "—".into(),
                    |rate| format!("{}/s", node_view::traffic_amount(rate)),
                );
                ui.painter().text(
                    pos2(x + 12., y),
                    egui::Align2::LEFT_CENTER,
                    label,
                    FontId::monospace(10.5),
                    theme.ink,
                );
            }
        }
        if response.on_hover_text(summary).clicked() {
            self.traffic_open = true;
        }
    }

    fn toolbar_icon(&self, ui: &mut Ui, theme: Theme, glyph: Icon, label: &str) -> egui::Response {
        self.toolbar_icon_with_ink(ui, theme, glyph, label, theme.ink)
    }

    fn toolbar_icon_with_ink(
        &self,
        ui: &mut Ui,
        theme: Theme,
        glyph: Icon,
        label: &str,
        ink: egui::Color32,
    ) -> egui::Response {
        let borderless = matches!(glyph, Icon::Eye | Icon::EyeOff);
        let (bounds, response) = ui.allocate_exact_size(TOOLBAR_ICON_SIZE, egui::Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(bounds, style::CONTROL_RADIUS, theme.hover_fill(theme.fill));
        } else if !borderless {
            ui.painter()
                .rect_filled(bounds, style::CONTROL_RADIUS, theme.fill);
        }
        icon(ui.painter(), bounds.center(), 21., glyph, ink);
        if response.has_focus() {
            ui.painter().rect_stroke(
                bounds,
                style::CONTROL_RADIUS,
                Stroke::new(2., theme.teal),
                egui::StrokeKind::Inside,
            );
        }
        response.on_hover_text(label)
    }

    fn money(&self, value: &Value, key: &str) -> String {
        if self.hidden {
            "•••••".into()
        } else {
            format_amount(value[key].as_str())
        }
    }

    fn active_node(&self) -> Option<&Value> {
        self.profile["nodes"]
            .as_array()?
            .iter()
            .find(|row| row["active"] == true)
    }

    fn connection_details(&self, ui: &mut Ui, theme: Theme) {
        let state = str_field(&self.node, "state");
        if state == "connected"
            && let Some(traffic) = self.node["traffic"].as_object()
        {
            ui.label(node_view::traffic_status(&self.node));
            if let Some(endpoints) = traffic.get("endpoints").and_then(Value::as_array)
                && !endpoints.is_empty()
            {
                ui.collapsing("Endpoint transfers", |ui| {
                    for endpoint in endpoints {
                        ui.label(str_field(endpoint, "endpoint"));
                        for (name, key, total_key) in [
                            ("Download", "downRate", "downloaded"),
                            ("Upload", "upRate", "uploaded"),
                        ] {
                            let rate = endpoint[key].as_u64().map_or_else(
                                || "Measuring…".into(),
                                |rate| format!("{}/s", node_view::traffic_amount(rate)),
                            );
                            let total = endpoint[total_key]
                                .as_u64()
                                .map_or_else(|| "—".into(), node_view::traffic_amount);
                            self.data_row(
                                ui,
                                theme,
                                name,
                                &format!("{rate} · {total} total"),
                                false,
                            );
                        }
                    }
                    ui.label(
                        RichText::new("Encrypted TCP bytes for this wallet session")
                            .color(theme.quiet),
                    );
                });
            }
        }
        let active = self.active_node();
        let label = active
            .map(|node| str_field(node, "name"))
            .filter(|name| !name.is_empty())
            .unwrap_or("No active node");
        if self.node["usingFallback"] == true {
            let endpoint = str_field(&self.node, "endpoint");
            self.data_row(ui, theme, "Using backup node", endpoint, false);
            self.data_row(ui, theme, "Preferred node", label, false);
        } else {
            self.data_row(ui, theme, "Active node", label, false);
        }
        if self.node["problem"] == "wallet-fallback-behind" {
            style::signal(
                ui,
                theme,
                "The backup node is behind. Waiting for it to catch up.",
                theme.amber,
                13.,
            );
        }
        if let Some(node) = active {
            self.data_row(
                ui,
                theme,
                "Connection",
                if node["local"] == true {
                    "Local node"
                } else {
                    "Wallet endpoint"
                },
                false,
            );
        }
        self.data_row(
            ui,
            theme,
            if state == "disconnected" {
                "Last known height"
            } else {
                "Node chain height"
            },
            &self.node["chain"]["height"]
                .as_u64()
                .map(|height| height.to_string())
                .unwrap_or_else(|| "—".into()),
            true,
        );
        self.data_row(
            ui,
            theme,
            "Last contact",
            &model::last_contact(self.node["lastContact"].as_u64()),
            false,
        );
        if let Some(sync) = self.node["walletSync"].as_object() {
            for (label, key) in [
                ("Wallet verified height", "verifiedHeight"),
                ("Wallet scanned height", "scannedHeight"),
                ("Previously verified height", "previousVerifiedHeight"),
            ] {
                if let Some(height) = sync.get(key).and_then(Value::as_u64) {
                    self.data_row(ui, theme, label, &height.to_string(), true);
                }
            }
            if sync.get("complete") != Some(&Value::Bool(true)) {
                let label = match sync.get("problem").and_then(Value::as_str) {
                    Some("wallet-filter-quorum-unavailable") => {
                        "Waiting for a second wallet-sync node"
                    }
                    Some("wallet-node-behind") => {
                        "Waiting for a node with the previously verified chain work. Payments are paused."
                    }
                    Some("wallet-history-pruned") => {
                        "A historical block was pruned. Add an archival wallet-sync node to continue."
                    }
                    Some("wallet-checkpoint-locked") => {
                        "Unlock to resume from the encrypted checkpoint."
                    }
                    Some(_) => "Wallet scan interrupted. Retrying.",
                    None => "Verifying headers and scanning filters",
                };
                style::signal(ui, theme, label, theme.amber, 13.);
            }
        }
        {
            let chain = &self.node["chain"];
            if let Some(peers) = chain["sync"]["peers"]
                .as_u64()
                .or_else(|| chain["connections"].as_u64())
            {
                let label = if state == "connected" {
                    "Connected peers"
                } else {
                    "Last known peer count"
                };
                self.data_row(ui, theme, label, &peers.to_string(), true);
            }
            if let Some(phase) = node_view::sync_label(&self.node) {
                self.data_row(ui, theme, "Synchronization", phase, false);
                if let Some(blocks) = chain["sync"]["pendingBlocks"]
                    .as_u64()
                    .filter(|count| *count != 0)
                {
                    self.data_row(ui, theme, "Blocks requested", &blocks.to_string(), true);
                }
            }
            if let Some(bytes) = chain["bytes"].as_u64() {
                self.data_row(
                    ui,
                    theme,
                    "Database size",
                    &format!("{} KiB", bytes.div_ceil(1024)),
                    true,
                );
            }
            if state == "connected"
                && let Some(work) = chain["nextBlockWork"].as_str()
            {
                self.data_row(ui, theme, "Next block work", work, true);
            }
            if let Some(endpoint) = active
                .and_then(|node| node["endpoint"].as_str())
                .filter(|endpoint| *endpoint != "Local node")
            {
                ui.label(RichText::new(endpoint).color(theme.quiet).small());
            }
        }
        if state == "disconnected"
            && let Some(code) = self.node["problem"].as_str()
        {
            ui.label(
                RichText::new(public_error(code))
                    .color(theme.quiet)
                    .size(13.),
            );
        }
    }

    fn data_row(&self, ui: &mut Ui, theme: Theme, title: &str, value: &str, numeric: bool) {
        let currency = value.ends_with(" CRN");
        let value = RichText::new(value.replace(" CRN", "\u{a0}CRN"))
            .color(theme.ink)
            .size(13.);
        ui.columns(2, |columns| {
            columns[0]
                .add(egui::Label::new(RichText::new(title).color(theme.quiet).size(13.)).wrap());
            columns[1].with_layout(Layout::top_down(Align::Max), |ui| {
                let value = if currency {
                    value.family(egui::FontFamily::Name("heading".into()))
                } else if numeric {
                    value.monospace()
                } else {
                    value
                };
                ui.add(egui::Label::new(value).wrap());
            });
        });
    }

    fn reset_activity(&mut self, history: Value) {
        self.activity_selection = self.activity_selection.and_then(|index| {
            let id = self.activity["entries"][index]["txid"].as_str()?;
            history["entries"]
                .as_array()?
                .iter()
                .position(|row| row["txid"] == id)
        });
        self.activity = history;
        self.activity_filter = None;
        self.history_paged = false;
        self.history_retry = false;
    }

    fn refresh_activity(&mut self, latest: Value) {
        if latest.is_null() {
            return;
        }
        if self.showing_snapshot || self.activity["tip"] != latest["tip"] || !self.history_paged {
            if self.activity != latest {
                self.reset_activity(latest);
            }
            return;
        }
        let Some(entries) = self.activity["entries"].as_array_mut() else {
            self.reset_activity(latest);
            return;
        };
        let pending = latest["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| row["confirmations"].as_u64() == Some(0));
        let count = entries
            .iter()
            .take_while(|row| row["confirmations"].as_u64() == Some(0))
            .count();
        if !pending.clone().eq(&entries[..count]) {
            let selected = self
                .activity_selection
                .and_then(|index| entries.get(index))
                .map(|row| row["txid"].clone());
            entries.splice(..count, pending.cloned());
            self.activity_selection =
                selected.and_then(|id| entries.iter().position(|row| row["txid"] == id));
            self.activity_filter = None;
        }
        self.activity["pendingSupported"] = latest["pendingSupported"].clone();
    }

    fn apply_cached_balance(&mut self, profile: &mut Value) {
        let cached = profile.as_object_mut().and_then(|p| p.remove("cachedView"));
        if profile["locked"] == false
            && let Some(snapshot) = cached
        {
            self.balance = snapshot["balance"].clone();
            self.balance_height = snapshot["height"].as_u64();
            self.contact = snapshot["cachedAt"].as_u64();
            self.showing_snapshot = true;
        }
    }

    fn invalidate_node_balance(&mut self, profile: &Value) {
        self.reset_activity(Value::Null);
        let same_wallet = profile["locked"] == false
            && self.profile["locked"] == false
            && self.profile["walletId"].is_string()
            && self.profile["walletId"] == profile["walletId"]
            && self.profile["network"] == profile["network"];
        if same_wallet {
            self.showing_snapshot = self.balance.is_object();
        } else {
            self.balance = Value::Null;
            self.balance_height = None;
            self.showing_snapshot = false;
            self.contact = None;
        }
    }

    fn append_activity(&mut self, mut next: Value) {
        if self.activity["tip"] != next["tip"]
            || !self.activity["cursor"].is_string()
            || self.activity["cursor"] == next["cursor"]
        {
            self.history_retry = true;
            return;
        }
        let Value::Array(older) = next["entries"].take() else {
            self.history_retry = true;
            return;
        };
        let Some(entries) = self.activity["entries"].as_array_mut() else {
            self.history_retry = true;
            return;
        };
        let mut seen = entries
            .iter()
            .filter_map(|row| row["txid"].as_str().map(str::to_owned))
            .collect::<std::collections::HashSet<_>>();
        entries.extend(older.into_iter().filter(|row| {
            row["confirmations"].as_u64().is_some_and(|count| count > 0)
                && row["txid"]
                    .as_str()
                    .is_some_and(|txid| seen.insert(txid.to_owned()))
        }));
        self.activity["cursor"] = next["cursor"].take();
        self.activity_filter = None;
        self.history_paged = true;
        self.history_retry = false;
    }

    fn update_activity_filter(&mut self, source_len: usize) {
        let query = self.forms.search.trim();
        let direction = self.forms.direction;
        if direction == 0 && query.is_empty() {
            self.activity_filter = None;
            return;
        }
        if self.activity_filter.as_ref().is_some_and(|cache| {
            cache.source_len == source_len && cache.direction == direction && cache.query == query
        }) {
            return;
        }
        let normalized = query.to_ascii_lowercase();
        let matches: Vec<usize> = self.activity["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(index, row)| {
                let sent = row["sent"] == true || str_field(row, "net").starts_with('-');
                ((direction == 0 || (direction == 1) == sent)
                    && (normalized.is_empty() || str_field(row, "txid").contains(&normalized)))
                .then_some(index)
            })
            .collect();
        if self
            .activity_selection
            .is_some_and(|index| !matches.contains(&index))
        {
            self.activity_selection = None;
        }
        self.activity_filter = Some(ActivityFilter {
            source_len,
            direction,
            query: query.into(),
            matches,
        });
    }

    fn open_transaction(&mut self, row: Value) {
        self.forms.detail = row;
        self.forms.detail_open = true;
        let row = &self.forms.detail;
        if row["coinbase"] != true && row["txid"].is_string() {
            self.call(
                "transaction-sender",
                json!({"op":"transaction-sender","txid":row["txid"],"height":row["height"]}),
            );
        }
    }

    fn activity_summary(&mut self, ui: &mut Ui, theme: Theme) {
        let Some(index) = self.activity_selection else {
            return;
        };
        let row = &self.activity["entries"][index];
        let kind = if row["coinbase"] == true {
            "Mining reward"
        } else if row["sent"] == true || str_field(row, "net").starts_with('-') {
            "Sent CRN"
        } else {
            "Received CRN"
        };
        let amount = self.money(row, "net");
        let count = row["confirmations"].as_u64().unwrap_or_default();
        let height = row["height"].as_u64().filter(|v| *v > 0).map_or_else(
            || {
                if count == 0 {
                    "Unconfirmed".into()
                } else {
                    "Height unavailable".into()
                }
            },
            |h| format!("Block {h}"),
        );
        let status = activity_status(row);
        let status = if status == "Confirmed" {
            format!("{count} confirmation{}", if count == 1 { "" } else { "s" })
        } else {
            status.to_owned()
        };
        let mut open = false;
        let mut copied = false;
        card(ui, theme, 12, |ui| {
            let narrow = ui.available_width() < 540.;
            ui.spacing_mut().interact_size.y = 22.;
            ui.horizontal(|ui| {
                if !narrow {
                    ui.label(heading(kind, 15., theme.ink));
                }
                ui.label(RichText::new(&status).color(theme.quiet));
                ui.label(RichText::new(&height).color(theme.quiet));
                if !narrow {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(heading(format!("{amount} CRN"), 15., theme.ink))
                                .truncate(),
                        );
                    });
                }
            });
            ui.separator();
            let mut controls = |ui: &mut Ui| {
                copied = style::identity(ui, theme, "Transaction ID", str_field(row, "txid"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    open =
                        action(ui, theme, "Full details", None, false, vec2(110., 32.)).clicked();
                });
            };
            if narrow {
                controls(ui);
            } else {
                ui.horizontal(controls);
            }
        });
        if open {
            self.open_transaction(row.clone());
        }
        if copied {
            self.feedback("Transaction ID copied");
        }
    }

    fn history(&mut self, ui: &mut Ui, theme: Theme, recent: bool) {
        if recent {
            ui.horizontal(|ui| {
                ui.label(heading("Recent activity", 17., theme.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, theme, "View all activity", None, false, vec2(104., 32.))
                        .clicked()
                    {
                        self.nav_to(Page::Activity);
                    }
                });
            });
        }
        if !recent {
            style::panel(ui, theme, theme.paper, 8, |ui| {
                style::control_row(ui, |ui| {
                    for (index, label) in ["All", "Sent", "Received"].into_iter().enumerate() {
                        if action(
                            ui,
                            theme,
                            label,
                            None,
                            self.forms.direction == index,
                            vec2(79., 34.),
                        )
                        .clicked()
                        {
                            self.forms.direction = index;
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.forms.search)
                            .hint_text("Search transaction ID")
                            .align(egui::Align2::CENTER_CENTER)
                            .desired_width((ui.available_width() - 18.).max(170.)),
                    );
                });
            });
        }
        if !recent && self.activity["pendingSupported"] == false {
            style::signal(
                ui,
                theme,
                "This node reports confirmed activity and locally known sends. Connect to a current node to see incoming pending transfers.",
                theme.amber,
                13.,
            );
        }
        let len = self.activity["entries"].as_array().map_or(0, Vec::len);
        if !recent {
            self.update_activity_filter(len);
        }
        let is_filtered = !recent && self.activity_filter.is_some();
        let filtered = if recent {
            None
        } else {
            self.activity_filter.as_ref()
        };
        let visible_len = if recent {
            len.min(4)
        } else {
            filtered.map_or(len, |filter| filter.matches.len())
        };
        let mut receiving = false;
        let mut detail = None;
        let selected_row = if recent {
            None
        } else {
            self.activity_selection.and_then(|source| {
                filtered.map_or(Some(source), |filter| {
                    filter.matches.binary_search(&source).ok()
                })
            })
        };
        let mut summary = None;
        card(ui, theme, if recent { 9 } else { 16 }, |ui| {
            if visible_len == 0 {
                ui.label(
                    RichText::new(if self.activity.is_null() {
                        "Activity is unavailable until the wallet refreshes."
                    } else if is_filtered {
                        "No matches in the loaded activity."
                    } else {
                        "Your transactions will appear here."
                    })
                    .color(theme.quiet),
                );
                if len == 0
                    && action(ui, theme, "Receive CRN", None, false, vec2(94., 36.)).clicked()
                {
                    receiving = true;
                }
                return;
            }
            let Some(rows) = self.activity["entries"].as_array() else {
                return;
            };
            let width = ui.available_width();
            let wide = width > 670.;
            if wide && !recent {
                self.table_cells(
                    ui,
                    theme,
                    &["Date", "Type", "Amount", "Status"],
                    width,
                    None,
                );
                ui.separator();
            }
            let row_height = if wide && recent {
                40.
            } else if wide {
                ACTIVITY_WIDE_ROW_HEIGHT
            } else {
                56.
            };
            let extra = if selected_row.is_some() {
                if width >= 565. { 108. } else { 135. }
            } else {
                0.
            };
            let (_, list_rect) =
                ui.allocate_space(vec2(width, row_height * visible_len as f32 + extra));
            if let Some(index) = selected_row {
                summary = Some(Rect::from_min_size(
                    pos2(
                        list_rect.left(),
                        list_rect.top() + (index + 1) as f32 * row_height,
                    ),
                    vec2(width, extra),
                ));
            }
            let clip = ui.clip_rect();
            let visible_index = |y: f32| {
                let gap = summary.map_or(0., |rect| (y - rect.top()).clamp(0., extra));
                (y - list_rect.top() - gap) / row_height
            };
            let first = (visible_index(clip.top()).floor() as usize).min(visible_len);
            let end = (visible_index(clip.bottom()).ceil() as usize).min(visible_len);
            for index in first..end {
                let source_index = filtered.map_or(index, |filter| filter.matches[index]);
                let row = &rows[source_index];
                let bounds = Rect::from_min_size(
                    pos2(
                        list_rect.left(),
                        list_rect.top()
                            + index as f32 * row_height
                            + if selected_row.is_some_and(|i| index > i) {
                                extra
                            } else {
                                0.
                            },
                    ),
                    vec2(width, row_height),
                );
                if index > 0 {
                    ui.painter()
                        .hline(bounds.x_range(), bounds.top(), Stroke::new(1., theme.line));
                }
                let delta = str_field(row, "net");
                let incoming = row["sent"] != true && !delta.starts_with('-');
                let (kind, glyph) = if row["coinbase"] == true {
                    ("Mining reward", Icon::Reward)
                } else if incoming {
                    ("Received CRN", Icon::Receive)
                } else {
                    ("Sent CRN", Icon::Send)
                };
                let id = str_field(row, "txid");
                let hit = ui.interact(
                    bounds,
                    ui.scope_id().with(("transaction", id, index)),
                    egui::Sense::click(),
                );
                if !id.is_empty() {
                    hit.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Details for {kind}"),
                        )
                    });
                    let selected = !recent && self.activity_selection == Some(source_index);
                    if hit.hovered() || hit.has_focus() || selected {
                        ui.painter().rect_filled(
                            bounds,
                            style::CONTROL_RADIUS,
                            if selected {
                                theme.selected
                            } else {
                                theme.hover_fill(theme.paper)
                            },
                        );
                    }
                }
                let mut row_ui = ui.new_child(
                    UiBuilder::new()
                        .id_salt(("history row", id, index))
                        .max_rect(bounds.shrink2(vec2(
                            0.,
                            if wide && recent {
                                2.
                            } else if wide {
                                4.
                            } else {
                                7.
                            },
                        )))
                        .layout(Layout::top_down(Align::Min)),
                );
                row_ui.set_clip_rect(bounds.intersect(clip));
                let ui = &mut row_ui;
                let date = date(row["time"].as_u64(), true).unwrap_or_else(|| {
                    row["height"]
                        .as_u64()
                        .filter(|height| *height > 0)
                        .map(|v| format!("Block {v}"))
                        .unwrap_or_else(|| "—".into())
                });
                let money = self.money(row, "net");
                let amount = if incoming && !self.hidden {
                    format!("+{money} CRN")
                } else {
                    format!("{money} CRN")
                };
                let status =
                    if recent && row["status"] != "immature" && activity_status(row) == "Confirmed"
                    {
                        let count = row["confirmations"].as_u64().unwrap_or_default();
                        if count == 1 {
                            "1 confirmation".to_owned()
                        } else {
                            format!("{count} confirmations")
                        }
                    } else {
                        activity_status(row).to_owned()
                    };
                if wide {
                    self.table_cells(
                        ui,
                        theme,
                        &[&date, kind, &amount, &status],
                        width,
                        Some(glyph),
                    );
                } else {
                    ui.horizontal(|ui| {
                        self.direction_icon(ui, theme, glyph);
                        ui.vertical(|ui| {
                            ui.label(heading(kind, 14., theme.ink));
                            ui.label(RichText::new(date).color(theme.quiet).size(12.));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                                ui.add(
                                    egui::Label::new(heading(&amount, 13., theme.ink)).truncate(),
                                );
                                ui.label(RichText::new(status).size(12.).color(theme.quiet));
                            });
                        });
                    });
                }
                if !id.is_empty() && hit.clicked() {
                    detail = Some(source_index);
                }
            }
        });
        if receiving {
            self.page = Page::Receive;
        }
        if let Some(index) = detail {
            if recent {
                self.open_transaction(self.activity["entries"][index].clone());
            } else {
                self.activity_selection = (self.activity_selection != Some(index)).then_some(index);
                ui.ctx().request_repaint();
            }
        } else if let Some(rect) = summary
            && ui.is_rect_visible(rect)
        {
            let mut panel = ui.new_child(
                UiBuilder::new()
                    .id_salt("activity-summary")
                    .max_rect(rect.shrink2(vec2(0., 4.)))
                    .layout(Layout::top_down(Align::Min)),
            );
            self.activity_summary(&mut panel, theme);
        }
        if !recent && self.activity["cursor"].is_string() && !self.showing_snapshot {
            if self.busy == Some("history") {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading transactions…");
                });
            } else {
                let button = action(
                    ui,
                    theme,
                    if self.history_retry {
                        "Retry loading older transactions"
                    } else {
                        "Load older transactions"
                    },
                    None,
                    false,
                    vec2(195., 37.),
                );
                let near_end = !self.history_retry
                    && visible_len >= 10
                    && ui.is_rect_visible(button.rect.expand(72.));
                if (button.clicked() || near_end)
                    && !self.refresh_pending
                    && self.node["state"] == "connected"
                {
                    self.call("history", json!({"op":"history","cursor":self.activity["cursor"],"tip":self.activity["tip"]}));
                }
            }
        }
    }

    fn direction_icon(&self, ui: &mut Ui, theme: Theme, glyph: Icon) {
        let (r, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
        let color = match glyph {
            Icon::Reward => theme.amber,
            Icon::Receive => theme.green,
            _ => theme.red,
        };
        ui.painter()
            .rect_filled(r, 7, theme.paper.lerp_to_gamma(color, 0.13));
        icon(ui.painter(), r.center(), 16., glyph, color);
    }

    fn table_cells(
        &self,
        ui: &mut Ui,
        theme: Theme,
        cells: &[&str; 4],
        width: f32,
        dir: Option<Icon>,
    ) {
        let space = ui.spacing().item_spacing.x;
        let width = width - 3. * space;
        let columns = [0.24, 0.27, 0.30, 0.19];
        ui.horizontal(|ui| {
            for ((i, text), fraction) in cells.iter().enumerate().zip(columns) {
                let align = if i >= 2 {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let cell_size = vec2(width * fraction, if dir.is_some() { 36. } else { 23. });
                let (bounds, _) = ui.allocate_exact_size(cell_size, egui::Sense::hover());
                let mut cell = ui.new_child(UiBuilder::new().max_rect(bounds).layout(align));
                cell.set_clip_rect(ui.clip_rect().intersect(bounds));
                {
                    let ui = &mut cell;
                    if i == 1
                        && let Some(glyph) = dir
                    {
                        self.direction_icon(ui, theme, glyph);
                    }
                    let color = if dir.is_none() {
                        theme.quiet
                    } else {
                        theme.ink
                    };
                    let mut text = RichText::new(*text).color(color).size(if dir.is_some() {
                        13.
                    } else {
                        12.
                    });
                    if dir.is_some() && i == 2 {
                        text = text.family(egui::FontFamily::Name("heading".into()));
                    }
                    ui.add(egui::Label::new(text).truncate());
                }
            }
        });
    }

    fn password_field(&mut self, ui: &mut Ui, theme: Theme, centered: bool) -> bool {
        let label = ui.label(heading("Wallet password", 13., theme.ink));
        let (bounds, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 44.), egui::Sense::hover());
        let input_box = Rect::from_min_max(
            pos2(
                bounds.left() + if centered { 43. } else { 12. },
                bounds.top(),
            ),
            pos2(bounds.right() - 43., bounds.bottom()),
        );
        let mut input = ui.new_child(
            UiBuilder::new()
                .id_salt("wallet password")
                .max_rect(input_box)
                .layout(Layout::top_down(Align::Center)),
        );
        let background = ui.painter().add(egui::Shape::Noop);
        let field = input
            .add_sized(
                input_box.size(),
                egui::TextEdit::singleline(&mut self.password)
                    .password(!self.reveal)
                    .hint_text("Enter your password")
                    .char_limit(1024)
                    .align(if centered {
                        egui::Align2::CENTER_CENTER
                    } else {
                        egui::Align2::LEFT_CENTER
                    })
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO),
            )
            .labelled_by(label.id);
        clear_password_undo(ui, field.id);
        if std::mem::take(&mut self.focus_password) {
            field.request_focus();
        }
        ui.painter().set(
            background,
            egui::Shape::rect_filled(
                bounds,
                style::CONTROL_RADIUS,
                if ui.rect_contains_pointer(bounds) {
                    theme.hover_fill(theme.canvas)
                } else {
                    theme.canvas
                },
            ),
        );
        ui.painter().rect_stroke(
            bounds,
            style::CONTROL_RADIUS,
            Stroke::new(
                if field.has_focus() { 1.6 } else { 1. },
                if field.has_focus() {
                    theme.teal
                } else {
                    theme.line
                },
            ),
            egui::StrokeKind::Inside,
        );
        let eye = Rect::from_min_max(pos2(bounds.right() - 43., bounds.top()), bounds.max);
        let toggle = ui.interact(
            eye,
            ui.scope_id().with("password eye"),
            egui::Sense::click(),
        );
        let hint = if self.reveal {
            "Hide password"
        } else {
            "Show password"
        };
        toggle.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
        icon(
            ui.painter(),
            eye.center(),
            18.,
            if self.reveal { Icon::EyeOff } else { Icon::Eye },
            if toggle.hovered() || toggle.has_focus() {
                theme.teal
            } else {
                theme.ink
            },
        );
        if toggle.on_hover_text(hint).clicked() {
            self.reveal = !self.reveal;
        }
        field.lost_focus() && ui.input(|keys| keys.key_pressed(egui::Key::Enter))
    }

    fn secret_field(&mut self, ui: &mut Ui, theme: Theme) -> bool {
        self.password_field(ui, theme, false)
    }

    fn content(&mut self, ui: &mut Ui, theme: Theme) {
        if self.profile.is_null() {
            self.brand(ui, theme, false);
            ui.spinner();
            ui.label(if self.error.is_empty() {
                "Loading wallet"
            } else {
                "Couldn’t open wallet storage"
            });
            if !self.error.is_empty()
                && action(ui, theme, "Retry", None, true, vec2(90., 40.)).clicked()
            {
                if self.service.is_none() {
                    self.service = Some(Service::start(self.root.clone(), ui.ctx().clone()));
                }
                self.send("open", Command::Open(self.network.clone()));
            }
            return;
        }
        if self.page_needs_unlock() {
            if self.page == Page::Activity {
                self.history(ui, theme, false);
            } else {
                self.overview(ui, theme);
            }
            return;
        }
        if self.profile["hasWallet"] != true && self.page.wallet_required() {
            style::headline(ui, theme, self.page.name());
            style::panel(ui, theme, theme.paper, 22, |ui| {
                ui.label(heading("No wallet open", 20., theme.ink));
                ui.label("Use the wallet picker in the header to open or add a wallet.");
            });
            return;
        }
        match self.page {
            Page::Overview => self.overview(ui, theme),
            Page::Activity => self.history(ui, theme, false),
            Page::Review => self.review(ui, theme),
            Page::Network => self.nodes(ui, theme),
            #[cfg(feature = "visual-fixtures")]
            Page::Mining => self.mining_page(ui, theme),
            Page::Settings => self.settings(ui, theme),
            Page::Details => self.send_details(ui, theme),
            Page::Authorize => self.confirm_send(ui, theme),
            Page::Result => self.result(ui, theme),
            Page::Receive => self.receive(ui, theme),
        }
    }
}

impl eframe::App for Wallet {
    #[cfg(feature = "visual-fixtures")]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if let Some(point) = self.fixture.as_ref().and_then(|fixture| fixture.hover_at) {
            input.events.push(egui::Event::PointerMoved(point));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process(&ctx);
        if self.smoke_frames > 0
            && self.profile["network"] == "regtest"
            && self.profile["locked"] == true
        {
            if self.smoke_frames.is_multiple_of(2) {
                self.open_auth(AuthDialog::Unlock);
            } else {
                self.dismiss_auth();
            }
            if self.smoke_frames.is_multiple_of(6) {
                let narrow = self.smoke_frames.is_multiple_of(12);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if narrow {
                    vec2(440., 610.)
                } else {
                    vec2(1280., 800.)
                }));
            }
            self.smoke_frames -= 1;
            if self.smoke_frames == 0 {
                if model::write_new(
                    &self.root.join("startup-verified"),
                    b"regtest locked; 12 dialog cycles",
                )
                .is_err()
                {
                    self.fail("smoke-marker");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(45));
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.mining_active() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing_for_mining = true;
            self.cancel_mining();
        }
        if self.closing_for_mining {
            if self.mining_active() {
                ctx.request_repaint_after(Duration::from_millis(80));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.closing_for_mining = false;
            }
        }
        let theme = Theme::new(match self.appearance.as_str() {
            "dark" => true,
            "light" => false,
            _ => ctx.system_theme() == Some(egui::Theme::Dark),
        });
        theme.apply(ui);
        ui.painter().rect_filled(ui.max_rect(), 0, theme.canvas);
        let compact = ui.available_width() < 960.;
        let compact_header = ui.available_width() < 900.;
        if self.auth == Some(AuthDialog::Unlock) {
            ui.disable();
        }
        {
            egui::Panel::left("navigation")
                .exact_size(if compact { 60. } else { 196. })
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(theme.paper)
                        .stroke(Stroke::new(1., theme.line))
                        .inner_margin(Margin::symmetric(if compact { 10 } else { 20 }, 20)),
                )
                .show(ui, |ui| self.nav(ui, theme, compact));
            egui::Panel::top("wallet header")
                .exact_size(59.)
                .frame(
                    egui::Frame::new()
                        .fill(theme.paper)
                        .stroke(Stroke::new(1., theme.line))
                        .inner_margin(Margin::symmetric(if compact { 14 } else { 32 }, 10)),
                )
                .show(ui, |ui| self.header(ui, theme, compact_header));
            if self.mining_active() {
                egui::Panel::top("mining session")
                    .frame(
                        egui::Frame::new()
                            .fill(theme.paper)
                            .inner_margin(Margin::symmetric(16, 5)),
                    )
                    .show(ui, |ui| self.mining_banner(ui, theme));
            }
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("wallet-screen", self.page.name()))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(1250.);
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(width, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(width);
                                egui::Frame::new()
                                    .inner_margin(Margin::symmetric(
                                        if compact { 14 } else { 32 },
                                        18,
                                    ))
                                    .show(ui, |ui| self.content(ui, theme));
                            },
                        );
                    });
                });
        });
        self.dialogs(&ctx, theme);
        self.toast(&ctx, theme);
        #[cfg(feature = "visual-fixtures")]
        self.capture(&ctx);
    }
}

fn wallet_syncing(node: &Value) -> bool {
    node["walletSync"]["complete"] == false
}

fn wallet_sync_details(node: &Value) -> String {
    if node["walletSync"]["problem"] == "wallet-checkpoint-locked" {
        return "Unlock to resume from the encrypted checkpoint.".into();
    }
    if node["state"] == "connected"
        && node["walletSync"]["problem"] == "wallet-node-behind"
        && let (Some(height), Some(verified)) = (
            node["chain"]["height"].as_u64(),
            node["walletSync"]["previousVerifiedHeight"]
                .as_u64()
                .or_else(|| node["walletSync"]["verifiedHeight"].as_u64()),
        )
    {
        return format!(
            "Node height {height} · Previously verified {verified}\nOpen synchronization details"
        );
    }
    if node["state"] == "connected"
        && wallet_syncing(node)
        && let (Some(scanned), Some(verified)) = (
            node["walletSync"]["scannedHeight"].as_u64(),
            node["walletSync"]["verifiedHeight"].as_u64(),
        )
    {
        return format!(
            "Wallet sync · Scanned {scanned} / {verified} verified\nOpen synchronization details"
        );
    }
    "Chain synchronization details".into()
}

fn activity_status(row: &Value) -> &'static str {
    match row["status"].as_str() {
        Some("immature") => "Immature",
        Some("replaced") => "Replaced",
        Some("conflicting") => "Conflicting",
        Some("unknown") => "Unknown",
        _ if row["confirmations"].as_u64().unwrap_or_default() > 0 => "Confirmed",
        _ => "Pending",
    }
}

fn clear_password_undo(ui: &Ui, id: egui::Id) {
    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
        state.clear_undoer();
        state.store(ui.ctx(), id);
    }
}

fn public_error(code: &str) -> &str {
    match code {
        "wallet-scan-incomplete" => "Wait for the wallet to verify and scan the chain.",
        "payment-limit" => {
            "This wallet has 128 unresolved payments. Check Activity before sending again."
        }
        "payment-storage" => "The saved payments could not be checked. Review the wallet storage.",
        "payment-in-progress" => "Another payment is being processed. Try again shortly.",
        "mining-reward-address" => "Enter a valid reward address for the selected network.",
        "fee-rate-range" | "fee-rate-format" => {
            "Enter 0.00000001 to 1 CRN per kB with up to eight decimal places."
        }
        "fee-rate-below-policy" => "This fee is below the connected node’s relay minimum.",
        "fee-quote-invalid" => "The connected node returned an invalid fee estimate.",
        "mining-worker" => "The mining worker stopped unexpectedly.",
        "mining-resources" => "Choose fewer threads or increase the mining memory limit.",
        "mining-stop-queue" => "Cairn is finishing another operation. Try stopping again.",
        "node-options" => {
            "Check the listener, peer addresses, and authorized identity fingerprints."
        }
        "node-stopped" => "Start this local node before connecting.",
        "wallet-authentication" => "That password didn’t unlock the wallet or identity.",
        "connection-identity-locked" => "Unlock your wallet connection identity first.",
        "connection-pin" | "node-identity" | "identity-pin" => {
            "The node identity changed. Verify the fingerprint with its operator."
        }
        "connection-denied" | "identity-denied" => {
            "Ask the node operator to authorize your wallet connection identity."
        }
        "payment-recipients" => {
            "Use a distinct address and fixed positive amount for each recipient."
        }
        "input-limit-or-insufficient-funds" => {
            "The largest 256 spendable inputs cannot cover this amount and fee."
        }
        "mining-settings" => "Review the mining settings and try again.",
        "mining-stopped" => "Mining was stopped.",
        "local-node-required" | "phone-listener-disabled" => {
            "Launch or select a local node with a wallet listener."
        }
        "node-folder-not-empty" => {
            "Choose an empty folder to create a node, or start an existing saved profile."
        }
        "node-shutdown-timeout" => {
            "The node has not released its database. Its saved profile is still available."
        }
        "node-start-registration" => {
            "The node stopped because Cairn could not save its profile or settings."
        }
        "mining-block-count" => "Enter a block count between 1 and 100.",
        "node-launch-profile" => "Enter a node name and choose an absolute data folder.",
        "node-launch-binary" => "Place cairn-rust beside the desktop wallet executable.",
        "node-already-running" => {
            "A node is already running in this folder. Choose that local profile in Network."
        }
        "node-started-not-attached" => {
            "The node started. Choose its data folder in Network to connect."
        }
        "node-launch-settings" => {
            "The node could not start. Check the ports, folder, and advanced settings."
        }
        "node-launch-timeout" => "Startup timed out. Check the node settings and try again.",
        "auto-lock-save" => "The auto-lock preference could not be saved.",
        "recipient-already-saved" => "This address is already saved. Rename it instead.",
        "recipient-not-found" => {
            "The recipient is no longer saved. Reopen the wallet to refresh the list."
        }
        "name-length-or-character" => {
            "Enter a name up to 48 characters without control characters."
        }
        "wallet-saved-node-unavailable" => {
            "The destination wallet was saved. The node was unavailable. Try connecting again from Network."
        }
        "node-profile-format" => "Cairn could not read the selected node’s chain database.",
        "node-profile-busy" => "The node is changing state. Try choosing its folder again shortly.",
        "node-profile-missing" => {
            "Choose the data folder containing the node’s chain.redb database."
        }
        "node-local-unavailable" => "Connect to a running local node to use this control.",
        "address-format" | "address-length" => {
            "Enter a valid reward or recipient address for this network."
        }
        "wallet-authentication-failed" => "That password didn’t unlock this wallet.",
        "password-length-12-to-1024" => "Use a password between 12 and 1,024 bytes.",
        "wallet-file-missing" => {
            "Put the encrypted wallet in your wallet directory or restore a backup."
        }
        "wallet-directory-path" => "Choose an absolute wallet directory.",
        "wallet-directory-unwritable" => {
            "Cairn couldn’t write to the wallet directory. Check permissions or choose another folder."
        }
        "wallet-already-listed" => {
            "A wallet with this address is already in your wallet directory."
        }
        "wallet-directory-unreadable" => {
            "Cairn couldn’t read the wallet directory. Check access or choose another folder."
        }
        "wallet-saved-registration-failed" => {
            "The encrypted wallet was saved. Reopen Choose wallet to find it before trying again."
        }
        "wallet-directory-unavailable" => "Check access to your wallet directory in Settings.",
        "wallet-list-limit" | "wallet-directory-limit" => {
            "The wallet directory is too large. Choose a folder with fewer files."
        }
        "wallet-file-changed" => {
            "The wallet file changed. Reopen Choose wallet and confirm the current entry."
        }
        "wallet-delete-duplicate" => {
            "More than one copy of this wallet is in the folder. Move backups to another folder before deleting."
        }
        "wallet-delete-filesystem" => {
            "Cairn couldn’t delete the wallet file. Check folder permissions and close apps using it."
        }
        "wallet-delete-recovery-required" => {
            "A deletion was interrupted. Inspect the .cairn-delete- folder in your wallet directory before retrying."
        }
        "phone-connect"
        | "phone-connect-timeout"
        | "phone-timeout"
        | "rpc-connect"
        | "rpc-timeout" => "The node didn’t answer. Check the address and try again.",
        "rpc-profile-not-running" => "Start this local node, then select Reconnect.",
        "phone-identity" => {
            "The node’s identity could not be verified. Check its address and fingerprint."
        }
        "phone-protocol" => "The address does not serve the current Cairn wallet protocol.",
        "phone-endpoint"
        | "phone-endpoint-ip"
        | "phone-endpoint-hostname"
        | "phone-endpoint-port" => {
            "Enter a hostname or IP and a wallet port, such as node.example:39491."
        }
        "phone-fingerprint" => {
            "Enter the 64-character certificate fingerprint from the node operator."
        }
        "phone-resolve" => "Cairn couldn’t resolve the node’s hostname.",
        "phone-port-refused" => {
            "The node refused the connection. Check that its wallet listener is running."
        }
        "node-trust-confirmation" => "Review the node’s identity before connecting.",
        "node-trust-review-expired" => {
            "The identity review expired or the connection details changed. Try connecting again."
        }
        "connection-server-pin" => "The node key changed. Cairn kept the saved identity.",
        "connection-network" | "connection-genesis" => {
            "The endpoint belongs to a different Cairn network."
        }
        "connection-service-unavailable" => "The node does not offer this connection service.",
        "connection-address-version" => "This node must be upgraded for address-only connections.",
        "node-trust-selection" => "The saved node changed. Review your connection details again.",
        "node-connection-record" | "phone-connection-upgrade" => {
            "Re-enter connection details from the node operator."
        }
        "wallet-input-limit" => {
            "This payment needs more inputs than one transaction permits. Try a smaller amount."
        }
        "insufficient-funds" => "The available outputs cannot cover the amount and fee.",
        "amount-precision" | "amount-range" => {
            "Enter a positive amount with at most eight decimal places."
        }
        "address-network"
        | "phone-invitation-network"
        | "phone-network"
        | "node-network"
        | "rpc-network-version" => "Choose the network that matches the address or node.",
        "phone-invitation-expired-or-clock" => "Request a fresh invitation from your node.",
        "image-format" | "image-dimensions" | "image-invalid" => {
            "Choose a valid PNG or JPEG under 2,048 pixels on either side."
        }
        "qr-empty" | "qr-ambiguous" | "qr-invalid" => {
            "Choose an image with one readable Cairn QR code."
        }
        "choose-wallet-file" => "Choose the encrypted wallet file before continuing.",
        "payment-review-expired" | "payment-review-changed" => {
            "Return to your payment and review it again."
        }
        _ => "Cairn couldn’t finish this action. Check the wallet and network, then retry.",
    }
}

fn node_label(node: &Value, configured: bool) -> &'static str {
    match node["state"].as_str() {
        Some("connected") => "Connected",
        Some("behind") => "Node is behind",
        Some("disconnected") if node["problem"] == "rpc-profile-not-running" => {
            "Local node is stopped"
        }
        Some("disconnected") => "Connection lost",
        _ if configured => "Checking connection",
        _ => "No node configured",
    }
}

fn update_node(previous: &mut Value, mut next: Value) {
    if next["state"] == "disconnected" && next["nodeId"] == previous["nodeId"] {
        if next["nodeType"].is_null() {
            next["nodeType"] = previous["nodeType"].take();
        }
        if next["chain"].is_null() {
            next["chain"] = previous["chain"].take();
        }
        if next["lastContact"].is_null() {
            next["lastContact"] = previous["lastContact"].take();
        }
    }
    *previous = next;
}

#[cfg(feature = "visual-fixtures")]
impl Wallet {
    fn fixture(
        ctx: &egui::Context,
        view: &str,
        theme: &str,
        output: PathBuf,
        hover_at: Option<egui::Pos2>,
    ) -> Self {
        use cairn::{Network, crypto};
        let mut app = Self::new(ctx, PathBuf::new());
        app.appearance = theme.into();
        let network = Network::named("testnet").unwrap();
        let address = crypto::address(network, &[21; 64]);
        let name = "Harbor Reserve and Long-term Savings";
        app.profile = json!({
            "hasWallet":true,"locked":false,"name":name,"address":address,
            "walletId":"fixture","wallets":[{"id":"fixture","name":name,"active":true},
                {"id":"fixture-2","name":"Shared expenses","active":false}],
            "nodes":[{"active":true,"local":true,"name":"Harbor Test Node"}]
        });
        app.balance = json!({"spendable":"42507318649275","confirmed":"42791818649275","unconfirmed":"286501000000","immature":"5000000000","reserved":"75000000000"});
        app.node = json!({"state":"connected","nodeType":"local","chain":{"height":1248460,"bytes":2341580,"connections":5,"nextBlockWork":"256"},"lastContact":cairn::now()-180,
            "traffic":{"scope":"p2p","downRate":428000,"upRate":62000,"downloaded":182000000,"uploaded":25000000}});
        app.saved_nodes = json!({"nodes":[
            {"id":"fixture-node","name":"Harbor Test Node","network":"testnet","state":"running","active":true,
                "bytes":2341580,"folder":"C:/CAIRN/testnet/harbor","local":true,"nodeType":"local"},
            {"id":"fixture-mainnet","name":"Mainnet relay","network":"mainnet","state":"running","active":false,
                "bytes":5024000,"folder":"C:/CAIRN/mainnet/relay","local":true,"nodeType":"local"},
            {"id":"fixture-stopped","name":"Regtest Sandbox","network":"regtest","state":"stopped","active":false,
                "bytes":450560,"folder":"C:/CAIRN/regtest/sandbox","local":true,"nodeType":"local"},
            {"id":"fixture-external","name":"Remote test relay","network":"testnet","local":false,
                "state":"external","active":false,"nodeType":"wallet","mode":"public","endpoint":"192.0.2.2:39491"},
            {"id":"fixture-spare","name":"External backup","network":"regtest","local":false,
                "state":"external","active":false,"nodeType":"wallet","mode":"trusted","endpoint":"192.0.2.3:39492"}
        ]});
        app.profile["nodes"] = json!([
            {"id":"fixture-node","active":true,"local":true,"name":"Harbor Test Node"},
            {"id":"fixture-stopped","active":false,"local":true,"name":"Backup Test Node"}
        ]);
        app.contact = Some(cairn::now() - 180);
        app.node["walletSync"] = json!({"verifiedHeight":1248460,"scannedHeight":1248460,"complete":true,"backgroundSynced":1,"backgroundTotal":1});
        app.activity = json!({"entries":[
            {"time":1795342080u64,"net":"185000000000","status":"pending","confirmations":0,
             "txid":"8b2eac33769a9ee50b1b6592beae47511e6c4d2686beabd4214e878728d7ab92"},
            {"time":1795332900u64,"net":"-64725100365","height":1248435,"confirmations":26,"fee":"1000",
             "txid":"74d0dc33769a9ee50b1b6592beae47511e6c4d2686beabd4214e878728d7ab91"},
            {"time":1795220100u64,"net":"1500000000000","confirmations":58,"coinbase":true,
             "txid":"71cddc33769a9ee50b1b6592beae47511e6c4d2686beabd4214e878728d7ab93"}
        ]});
        app.profile["endpoint"] = json!("127.0.0.1:49371");
        app.profile["network"] = json!("testnet");
        app.profile["walletDirectory"] = json!("Wallets / Testnet");
        app.profile["wallets"][0]["address"] = json!(address);
        app.profile["wallets"][1]["address"] = json!(crypto::address(network, &[43; 64]));
        app.forms.recipient = crypto::address(network, &[94; 64]);
        app.forms.amount = "maximum".into();
        app.balance["spendable"] = json!("1248099500000");
        app.payment_fixture(ctx);
        app.reviewed = json!({"amount":"1248099499985","maximum":true,"fee":"15","total":"1248099500000","inputs":1,"address":app.forms.recipient});
        if matches!(view, "batch-review" | "batch-authorize" | "batch-send") {
            let second = crypto::address(network, &[43; 64]);
            app.forms.amount = "12.50".into();
            app.forms.additional.push((second.clone(), "7.50".into()));
            app.payment_fixture(ctx);
            app.reviewed = json!({"amount":"2000000000","fee":"15","total":"2000000015","inputs":1,"address":app.forms.recipient,
                "recipients":[{"address":app.forms.recipient,"amount":"1250000000"},{"address":second,"amount":"750000000"}]});
        }
        app.page = match view {
            "review" | "batch-review" => Page::Review,
            "authorize" | "batch-authorize" => Page::Authorize,
            "result" => {
                app.forms.outgoing =
                    json!({"txid":"afbe".repeat(32),"uncertain":true,"state":"unknown"});
                Page::Result
            }
            "send" | "batch-send" => Page::Details,
            "receive" => Page::Receive,
            "activity" | "transaction" => Page::Activity,
            "network"
            | "network-external"
            | "network-external-offline"
            | "local-node-picker"
            | "transfer-details"
            | "network-wallet-setup"
            | "phone_details"
            | "connection-qr"
            | "remote-connection"
            | "launch"
            | "node-detail" => Page::Network,
            "mining" => Page::Mining,
            "settings" => Page::Settings,
            _ => Page::Overview,
        };
        match view {
            "network" | "network-external" | "network-external-offline" | "transfer-details" => {
                app.saved_nodes["nodes"][0]["active"] = json!(false);
                app.saved_nodes["nodes"][3]["active"] = json!(true);
                app.profile["nodes"] = json!([app.saved_nodes["nodes"][3].clone()]);
                app.node["nodeType"] = json!("wallet");
                app.node["chain"] = json!({"height":1248460});
                app.node["endpoint"] = app.saved_nodes["nodes"][3]["endpoint"].clone();
                app.node["traffic"]["scope"] = json!("wallet");
                if view == "network-external-offline" {
                    app.node["state"] = json!("disconnected");
                    app.node["traffic"] = Value::Null;
                }
                app.traffic_open = view == "transfer-details";
            }
            "local-node-picker" => app.local_node_picker = true,
            "password" => app.begin_wallet_dialog(&json!({"id":"fixture","name":name}), false),
            "locked" | "unlock" => {
                app.clear_private();
                app.open_auth(AuthDialog::Unlock);
            }
            "wallets" => app.open_auth(AuthDialog::Switch),
            "wallet-setup" => {
                app.profile = json!({"hasWallet":false});
                app.forms.add_wallet = true;
            }
            "activity" => app.activity_selection = Some(1),
            "transaction" => {
                app.forms.detail = app.activity["entries"][1].clone();
                app.forms.detail["height"] = json!(1248435);
                app.forms.detail["sender"] = json!(crypto::address(network, &[94; 64]));
                app.forms.detail_open = true;
            }
            "send" => {
                app.profile["endpoint"] = json!("127.0.0.1:49371");
                app.forms.recipient = crypto::address(network, &[94; 64]);
                app.profile["recipients"] =
                    json!([{"name":"Shared expenses","address":app.forms.recipient}]);
            }
            "network-wallet-setup" => {
                app.pending_network = Some(NetworkSetup {
                    network: "mainnet".into(),
                    node: None,
                    wallets: vec![json!({"id":"sample","name":"Mainnet savings"})],
                    for_local_node: false,
                });
                app.forms.add_wallet = true;
            }
            "remote-connection" => app.open_remote_form(),
            "phone_details" | "connection-qr" => {
                app.phone_details = true;
                app.phone_address = "192.0.2.1:39491".into();
                app.phone_fingerprint = "4c3a".repeat(32);
                app.phone_target = Some(("fixture-node".into(), "testnet".into()));
                if view == "connection-qr" {
                    app.phone_qr = Some(ctx.load_texture(
                        "Fixture connection QR",
                        qr::encode(&app.phone_address).unwrap(),
                        egui::TextureOptions::NEAREST,
                    ));
                }
            }
            "node-detail" => {
                let mut detail = app.saved_nodes["nodes"][0].clone();
                detail["chain"] = app.node["chain"].clone();
                detail["chain"]["mempool"] = json!(2);
                detail["lastPorts"] = json!({"peer":40467,"phone":39491});
                app.node_detail = Some(detail);
            }
            "launch" => {
                let sample = PathBuf::from(if cfg!(windows) { "C:/CAIRN" } else { "/CAIRN" });
                app.node_options = Some(NodeOptions::new(&sample, &app.network));
            }
            _ => {}
        }
        app.fixture = Some(Fixture {
            path: output,
            requested: false,
            hover_at,
        });
        app
    }

    fn capture(&mut self, ctx: &egui::Context) {
        let Some(fixture) = self.fixture.as_mut() else {
            return;
        };
        if !fixture.requested && self.start.elapsed() >= Duration::from_millis(700) {
            fixture.requested = true;
            let path = fixture.path.clone();
            let ui = ctx.clone();
            ctx.request_screenshot(move |image| {
                let bytes = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect::<Vec<_>>();
                image::save_buffer(
                    path,
                    &bytes,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .expect("Save the visual fixture");
                ui.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
    }
}

fn data_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("Cairn")
}

fn app_icon() -> egui::IconData {
    let tile = image::load_from_memory(include_bytes!("../assets/cairn-wallet.png"))
        .expect("Bundled Cairn Wallet icon")
        .into_rgba8();
    let (width, height) = tile.dimensions();
    egui::IconData {
        rgba: tile.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(feature = "visual-fixtures")]
    if let [flag, screen, theme, width, height, output, scale_args @ ..] = args.as_slice()
        && flag == "--fixture"
    {
        let sizes =
            [width, height].map(|s| s.to_string_lossy().parse::<f32>().expect("fixture size"));
        let screen = screen.to_string_lossy().into_owned();
        let theme = theme.to_string_lossy().into_owned();
        let output = PathBuf::from(output);
        let scale = scale_args.first().map_or(1., |value| {
            value
                .to_string_lossy()
                .parse::<f32>()
                .expect("fixture scale")
        });
        let hover_at = match scale_args {
            [_, x, y] => {
                let [x, y] = [x, y].map(|value| {
                    value
                        .to_string_lossy()
                        .parse::<f32>()
                        .expect("fixture pointer")
                });
                Some(pos2(x, y))
            }
            _ => None,
        };
        return eframe::run_native(
            "CAIRN visual fixture",
            eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_icon(app_icon())
                    .with_inner_size(sizes)
                    .with_clamp_size_to_monitor_size(false),
                ..Default::default()
            },
            Box::new(move |cc| {
                cc.egui_ctx.set_zoom_factor(scale);
                Ok(Box::new(Wallet::fixture(
                    &cc.egui_ctx,
                    &screen,
                    &theme,
                    output,
                    hover_at,
                )))
            }),
        );
    }
    let mut root = None;
    let mut network = cairn::Network::Mainnet;
    let mut smoke_test = false;
    let mut entries = args.iter();
    while let Some(flag) = entries.next() {
        match flag.to_str() {
            Some("--data-dir") if root.is_none() => {
                root = entries
                    .next()
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute());
                if root.is_none() {
                    return Err(launch_error());
                }
            }
            Some("--network") => {
                network = entries
                    .next()
                    .and_then(|name| name.to_str())
                    .and_then(|name| cairn::Network::named(name).ok())
                    .ok_or_else(launch_error)?;
            }
            Some("--smoke-test") => smoke_test = true,
            _ => return Err(launch_error()),
        }
    }
    if smoke_test
        && (network != cairn::Network::Regtest || root.as_ref().is_none_or(|path| path.exists()))
    {
        return Err(eframe::Error::AppCreation(
            "Smoke test requires Regtest and an unused data directory".into(),
        ));
    }
    let root = root.unwrap_or_else(data_root);
    eframe::run_native(
        "CAIRN Wallet",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(app_icon())
                .with_inner_size([1440., 900.])
                .with_min_inner_size([420., 580.]),
            ..Default::default()
        },
        Box::new(move |cc| {
            Ok(Box::new(Wallet::live(
                &cc.egui_ctx,
                root,
                network,
                smoke_test,
            )))
        }),
    )
}

fn launch_error() -> eframe::Error {
    eframe::Error::AppCreation("Usage: cairn-wallet-desktop [--network mainnet|testnet|regtest] [--data-dir ABSOLUTE_PATH]".into())
}

#[cfg(test)]
static KDF_FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
use cairn_wallet_desktop::headless_frame;

#[cfg(test)]
mod interface_tests {
    #[test]
    fn sender_lookup_is_bound_to_the_current_transaction_and_height() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.forms.detail_open = true;
        app.forms.detail = json!({"txid":"active","height":7});
        for reply in [
            json!({"txid":"stale","height":7,"sender":"old"}),
            json!({"txid":"active","height":5,"sender":"old"}),
        ] {
            app.apply_route_reply("transaction-sender", reply);
            assert!(app.forms.detail["sender"].is_null());
        }
        app.apply_route_reply(
            "transaction-sender",
            json!({"txid":"active","height":7,"sender":"Multiple senders"}),
        );
        assert_eq!(app.forms.detail["sender"], "Multiple senders");
        app.profile["recipients"] = json!([{"name":"Private"}]);
        app.clear_private();
        assert!(app.profile["recipients"].is_null());
    }

    #[test]
    fn transaction_detail_distinguishes_an_unconfirmed_payment_from_a_block() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        for (height, label) in [(0, "Unconfirmed"), (143, "143")] {
            app.forms.detail = json!({"txid":"fixture","net":"100","height":height,"confirmations":u32::from(height>0)});
            let output = crate::headless_frame(&ctx, egui::RawInput::default(), |ui| {
                app.transaction(ui, Theme::new(false))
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
                labels.contains(&"Block height") && labels.contains(&label),
                "{labels:?}"
            );
        }
    }

    #[test]
    fn multiple_pending_payments_do_not_redirect_a_new_send() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile = json!({"locked":false,"pendingPayments":["one","two"],"uncertain":"one"});
        app.page = Page::Details;
        let _ = crate::headless_frame(&ctx, egui::RawInput::default(), |ui| {
            app.send_details(ui, Theme::new(false))
        });
        assert!(app.page == Page::Details);
        assert!(app.forms.outgoing.is_null());
    }

    #[test]
    fn restored_payment_offers_retry_before_a_status_reply() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let theme = Theme::new(false);
        app.profile = json!({"uncertain":"saved-payment","locked":false});
        app.forms.outgoing = json!({"txid":"earlier-payment","state":"confirmed"});
        app.page = Page::Details;
        let _ = crate::headless_frame(&ctx, egui::RawInput::default(), |ui| {
            app.send_details(ui, theme);
        });
        assert!(app.page == Page::Result);
        assert_eq!(app.forms.outgoing["txid"], "saved-payment");
        assert_eq!(app.forms.outgoing["state"], "unknown");
        assert_eq!(app.forms.outgoing["uncertain"], true);

        let shows_retry = |app: &mut Wallet| {
            crate::headless_frame(&ctx, egui::RawInput::default(), |ui| {
                app.result(ui, theme);
            })
            .shapes
            .iter()
            .any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text)
                    if text.galley.text() == "Retry same transaction")
            })
        };
        assert!(shows_retry(&mut app));
        app.apply_route_reply(
            "payment-status",
            json!({"txid":"earlier-payment","state":"confirmed","confirmations":4}),
        );
        assert!(shows_retry(&mut app));
        app.apply_route_reply(
            "payment-status",
            json!({"txid":"saved-payment","state":"unknown","retryable":false}),
        );
        assert!(!shows_retry(&mut app));
        app.apply_route_reply(
            "payment-status",
            json!({"txid":"saved-payment","state":"unknown","retryable":true}),
        );
        assert!(shows_retry(&mut app));
        app.apply_route_reply(
            "payment-status",
            json!({"txid":"saved-payment","state":"confirmed","confirmations":1}),
        );
        assert!(!shows_retry(&mut app));
        assert!(app.profile["uncertain"].is_null());
    }

    #[test]
    #[ignore = "local render measurement"]
    fn activity_render_measurement() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let theme = Theme::new(false);
        for count in [50, 100, 1000] {
            app.activity = json!({"tip":"fixture","entries":(0..count).map(|i| json!({
                "txid": format!("{i:064x}"), "height": 1250 - i,
                "time": 1795332900u64 - 60*i as u64, "net": "185000000000", "confirmations": i+1,
            })).collect::<Vec<_>>()});
            let mut samples = Vec::new();
            let mut shapes = 0;
            for frame in 0..120 {
                let start = Instant::now();
                let output = crate::headless_frame(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1024., 720.))),
                        ..Default::default()
                    },
                    |ui| {
                        theme.apply(ui);
                        egui::ScrollArea::vertical().show(ui, |ui| app.history(ui, theme, false));
                    },
                );
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.);
                    shapes = output.shapes.len();
                }
            }
            samples.sort_by(f64::total_cmp);
            println!(
                "activity-render rows={count} iterations=100 p50_ms={:.3} p95_ms={:.3} shapes={shapes}",
                samples[49], samples[94]
            );
        }
    }

    use super::*;

    #[test]
    fn inline_activity_follows_the_transaction_across_updates_and_clears_on_lock() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let selected = json!({"txid":"selected","net":"-125000000","height":0,"confirmations":0});
        app.reset_activity(json!({"tip":"a","entries":[selected]}));
        app.activity_selection = Some(0);
        app.refresh_activity(json!({"tip":"b","entries":[{"txid":"other","net":"500"},
            {"txid":"selected","net":"-125000000","height":12,"confirmations":1}]}));
        assert_eq!(app.activity_selection, Some(1));
        for width in [350., 800.] {
            let output = crate::headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 640.))),
                    ..Default::default()
                },
                |ui| app.history(ui, Theme::new(false), false),
            );
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == "Full details")));
            assert!(!app.forms.detail_open);
        }
        app.refresh_activity(json!({"tip":"c","entries":[]}));
        assert_eq!(app.activity_selection, None);
        app.reset_activity(json!({"entries":[selected]}));
        app.activity_selection = Some(0);
        app.clear_private();
        assert_eq!(app.activity_selection, None);
    }

    #[test]
    fn activity_appends_cursor_pages_and_refreshes_pending_without_duplicates() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.reset_activity(
            json!({"tip":"a","cursor":"50","pendingSupported":true,"entries":[
                {"txid":"first pending","confirmations":0,"net":"500"},
                {"txid":"first confirmed","confirmations":1,"net":"100"}
            ]}),
        );
        app.append_activity(json!({"tip":"a","cursor":"100","entries":[
            {"txid":"first pending","confirmations":0,"net":"500"},
            {"txid":"first confirmed","confirmations":1,"net":"100"},
            {"txid":"second confirmed","confirmations":2,"net":"-50"}
        ]}));
        assert_eq!(app.activity["cursor"], "100");
        app.refresh_activity(
            json!({"tip":"a","cursor":"50","pendingSupported":true,"entries":[
                {"txid":"replacement pending","confirmations":0,"net":"10"},
                {"txid":"first confirmed","confirmations":1,"net":"100"}
            ]}),
        );
        let ids = app.activity["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["txid"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            ["replacement pending", "first confirmed", "second confirmed"]
        );
        assert_eq!(app.activity["cursor"], "100");
        app.forms.direction = 1;
        app.update_activity_filter(3);
        assert_eq!(app.activity_filter.as_ref().unwrap().matches, [2]);
        app.append_activity(json!({"tip":"a","cursor":null,"entries":[
            {"txid":"last confirmed","confirmations":10,"net":"50"}
        ]}));
        assert!(app.activity["cursor"].is_null());
        assert_eq!(app.activity["entries"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn activity_deep_scroll_renders_later_rows_with_bounded_paint_work() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let theme = Theme::new(false);
        app.profile = json!({"hasWallet":true,"locked":false});
        app.reset_activity(json!({"entries": (0..5000).map(|i| json!({
            "txid":format!("{i:08x}{i:056x}"), "height":5000+i,
            "net":"185000000000","confirmations":i+1
        })).collect::<Vec<_>>() }));
        let render = |app: &mut Wallet, recent, offset| {
            crate::headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1024., 720.))),
                    ..Default::default()
                },
                |ui| {
                    theme.apply(ui);
                    egui::ScrollArea::vertical()
                        .vertical_scroll_offset(offset)
                        .show(ui, |ui| app.history(ui, theme, recent));
                },
            )
        };
        let _ = render(&mut app, false, 0.);
        let output = render(&mut app, false, 250. * ACTIVITY_WIDE_ROW_HEIGHT);
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.text().contains("Block 5250"),
            _ => false,
        }));
        assert!(
            output.shapes.len() < 400,
            "only visible rows should be painted"
        );

        if std::env::var_os("CAIRN_ACTIVITY_STRESS").is_some() {
            for cycle in 0..12 {
                for frame in 0..250 {
                    let recent = frame % 2 == 0;
                    app.nav_to(if recent {
                        Page::Overview
                    } else {
                        Page::Activity
                    });
                    let output = render(
                        &mut app,
                        recent,
                        if recent {
                            0.
                        } else {
                            ((cycle * 377 + frame * 11) % 4500) as f32 * ACTIVITY_WIDE_ROW_HEIGHT
                        },
                    );
                    assert!(output.shapes.len() < 400);
                }
                println!(
                    "activity-stress cycle={} cumulative_frames={}",
                    cycle + 1,
                    (cycle + 1) * 250
                );
                std::thread::sleep(Duration::from_millis(550));
            }
        }
    }

    #[test]
    fn activity_rejects_repeated_cursors_and_discards_history_from_old_tips() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let original = json!({"tip":"a","cursor":"50","entries":[{"txid":"x","confirmations":1}]});
        app.reset_activity(original.clone());
        app.append_activity(
            json!({"tip":"a","cursor":"50","entries":[{"txid":"y","confirmations":1}]}),
        );
        assert!(app.history_retry);
        assert_eq!(app.activity, original);
        app.refresh_activity(
            json!({"tip":"b","cursor":"20","entries":[{"txid":"z","confirmations":1}]}),
        );
        assert!(!app.history_retry);
        app.append_activity(
            json!({"tip":"a","cursor":"100","entries":[{"txid":"y","confirmations":1}]}),
        );
        assert_eq!(
            app.activity["entries"],
            json!([{"txid":"z","confirmations":1}])
        );
        app.clear_private();
        assert!(app.activity.is_null() && app.activity_filter.is_none());
    }

    #[test]
    fn a_transient_disconnect_preserves_only_the_selected_nodes_snapshot() {
        let mut node = json!({"state":"connected","lastContact":123,"chain":{"height":52}});
        update_node(
            &mut node,
            json!({"state":"disconnected","lastContact":null}),
        );
        assert_eq!(node["state"], "disconnected");
        assert_eq!(node["lastContact"], 123);
        assert_eq!(node["chain"]["height"], 52);
        update_node(&mut node, json!({"state":"unconfigured"}));
        assert!(node["chain"].is_null());
    }

    #[test]
    fn external_selection_is_visible_to_connection_and_wallet_updates() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile["nodes"] = json!([
            {"id":"local","active":false,"local":true},
            {"id":"external","active":true,"local":false}
        ]);
        assert_eq!(app.active_node().unwrap()["id"], "external");
    }

    #[test]
    fn wallet_sync_tooltip_uses_verified_and_scanned_heights_only_when_active() {
        let locked = json!({"state":"connected","walletSync":{"complete":false,"problem":"wallet-checkpoint-locked"}});
        assert!(wallet_sync_details(&locked).contains("Unlock to resume"));
        let mut node = json!({"state":"connected","walletSync":{
            "complete":false,"scannedHeight":42,"verifiedHeight":61
        }});
        assert!(wallet_syncing(&node));
        assert!(wallet_sync_details(&node).contains("Scanned 42 / 61 verified"));
        node["chain"]["height"] = json!(0);
        node["walletSync"]["problem"] = json!("wallet-node-behind");
        node["walletSync"]["verifiedHeight"] = json!(0);
        node["walletSync"]["previousVerifiedHeight"] = json!(61);
        assert!(wallet_sync_details(&node).contains("Node height 0 · Previously verified 61"));
        node["state"] = json!("disconnected");
        assert_eq!(wallet_sync_details(&node), "Chain synchronization details");
        node["walletSync"]["complete"] = json!(true);
        assert!(!wallet_syncing(&node));
    }

    #[test]
    fn empty_overview_leaves_wallet_setup_in_the_header() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile = json!({"hasWallet":false});
        let theme = Theme::new(false);
        let rendered =
            crate::headless_frame(&ctx, egui::RawInput::default(), |ui| app.content(ui, theme));
        let has_label = |label| {
            rendered.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label)
            })
        };
        assert!(has_label("No wallet open"));
        assert!(!has_label("Create wallet"));
        assert!(!has_label("Manage wallets"));
    }

    #[test]
    fn compact_header_clips_a_long_title_before_the_controls() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.page = Page::Receive;
        let frame = crate::headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(340., 100.))),
                ..Default::default()
            },
            |ui| app.header(ui, Theme::new(false), true),
        );
        let title = frame.shapes.iter().find(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().starts_with("Receive"))
        });
        assert!(title.is_some_and(|shape| shape.clip_rect.width() <= 95.));
    }

    #[test]
    fn lock_renders_the_real_overview_without_private_values() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile = json!({"hasWallet":true,"locked":false,"name":"Fixture wallet","address":"private-address"});
        app.balance = json!({"spendable":"92713000"});
        app.activity = json!({"entries":[{"txid":"private-transaction","net":"59032"}]});
        app.reviewed = json!({"address":"private-recipient"});
        app.lock_wallet();
        assert_eq!(app.auth, Some(AuthDialog::Unlock));
        assert!(app.profile["address"].is_null());
        assert!(app.balance.is_null() && app.activity.is_null() && app.reviewed.is_null());
        let rendered = crate::headless_frame(&ctx, egui::RawInput::default(), |ui| {
            ui.disable();
            app.content(ui, Theme::new(false));
        });
        let labels = rendered
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&"Available balance"));
        assert!(labels.contains(&"Send CRN"));
        assert!(
            labels
                .iter()
                .all(|text| !text.contains("private-") && !text.contains("0.92713"))
        );
    }
    #[test]
    fn reselecting_the_active_wallet_preserves_the_session_and_page() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.page = Page::Activity;
        app.profile = json!({"hasWallet":true,"locked":false,"walletId":"selected"});
        app.balance = json!({"spendable":"52"});
        app.open_auth(AuthDialog::Switch);
        app.select_saved_wallet("selected");
        assert!(app.auth.is_none());
        assert!(!app.locked());
        assert!(app.page == Page::Activity);
        assert_eq!(app.balance["spendable"], "52");
        app.last_input = Instant::now() - Duration::from_secs(app.idle_minutes * 60 + 1);
        app.process(&ctx);
        assert!(app.locked());
        assert!(app.page == Page::Activity);
        assert!(app.balance.is_null());
        assert_eq!(app.auth, Some(AuthDialog::Unlock));
        app.select_saved_wallet("selected");
        assert!(matches!(app.auth, Some(AuthDialog::Unlock)));
    }

    #[test]
    fn local_node_wallet_setup_keeps_the_active_wallet_and_catalog() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile =
            json!({"network":"testnet","hasWallet":true,"locked":false,"walletId":"original"});
        let node = json!({"id":"different","network":"mainnet","state":"running"});
        let offer = json!({"network":"mainnet","setupRequired":true,"wallets":[]});
        for kind in ["save-local-profile", "start-local-node"] {
            app.apply_route_reply(kind, json!({"nodes":[node],"walletSetup":offer}));
            assert!(app.forms.add_wallet);
            let target = app.pending_network.as_ref().unwrap();
            assert!(target.for_local_node);
            assert_eq!(target.network, "mainnet");
            assert_eq!(app.saved_nodes["nodes"][0], node);
            app.apply_route_reply("save-node-wallet", json!({"network":"mainnet"}));
            assert!(!app.forms.add_wallet);
            assert!(app.pending_network.is_none());
            assert_eq!(app.network, "testnet");
            assert_eq!(app.profile["walletId"], "original");
            assert!(!app.locked());
        }
    }

    #[test]
    fn overview_displays_the_full_balance_breakdown_without_disclosure() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let mut profile = json!({"hasWallet":true,"locked":false,"cachedView":{
            "height":42,"cachedAt":cairn::now(),"balance":{"spendable":"100","confirmed":"300",
            "unconfirmed":null,"immature":"500","reserved":"200"}}});
        app.apply_cached_balance(&mut profile);
        assert!(profile.get("cachedView").is_none());
        app.profile = profile;
        let rendered = crate::headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1440., 900.))),
                ..Default::default()
            },
            |ui| {
                let theme = Theme::new(false);
                theme.apply(ui);
                app.overview(ui, theme);
            },
        );
        let labels: Vec<_> = rendered
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        for label in [
            "Last known available",
            "Balance breakdown",
            "Confirmed",
            "Pending",
            "Waiting for maturity",
            "Reserved",
        ] {
            assert!(labels.contains(&label), "Missing {label}");
        }
        assert!(
            labels
                .iter()
                .any(|label| label.starts_with("Cached balance · Height 42"))
        );
        app.clear_private();
        assert!(app.balance.is_null());
    }

    #[test]
    fn delayed_payment_review_does_not_change_a_different_screen() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.page = Page::Network;
        app.apply_route_reply("prepare", json!({"amount":"1200","approval":"fixture"}));
        assert!(app.page == Page::Network && app.reviewed.is_null());
        app.page = Page::Details;
        app.apply_route_reply("prepare", json!({"amount":"1200","approval":"fixture"}));
        assert!(app.page == Page::Review);
        assert!(app.page.payment_back() == Some(Page::Details));
        assert!(Page::Authorize.payment_back() == Some(Page::Review));
        assert!(Page::Activity.payment_back().is_none());
    }

    #[test]
    fn startup_with_a_saved_wallet_goes_straight_to_unlock() -> cairn::RunResult<()> {
        use cairn::wallet_client::Workspace;

        let _kdf = KDF_FIXTURE.lock().unwrap();
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("cairn-unlock-ui-{id}"));
        let mut workspace = Workspace::open(&root, "testnet")?;
        workspace.execute(
            json!({"op":"create-wallet","name":"Isolated UI fixture"}),
            b"Isolated encrypted UI test",
        )?;
        drop(workspace);

        let ctx = egui::Context::default();
        let mut app = Wallet::live(&ctx, root.clone(), cairn::Network::Testnet, false);
        let deadline = Instant::now() + Duration::from_secs(5);
        while (app.busy == Some("open") || app.refresh_pending) && Instant::now() < deadline {
            app.process(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.locked());
        assert_eq!(app.auth, Some(AuthDialog::Unlock));
        assert!(app.focus_password);

        app.dismiss_auth();
        assert!(app.page == Page::Network && app.auth.is_none());
        app.nav_to(Page::Overview);
        assert_eq!(app.auth, Some(AuthDialog::Unlock));

        drop(app);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
