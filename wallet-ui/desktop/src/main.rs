#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod dialogs;
#[path = "../../../desktop-shared/mining.rs"]
mod mining;
mod model;
mod operator;
mod qr;
mod routes;
mod style;

use dialogs::AuthDialog;
use eframe::egui::{
    self, Align, FontId, Layout, Margin, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2,
};
use model::{Command, Service, date, format_amount, network_name, str_field};
use operator::{MiningForm, NodeOptions, OperatorDialog};
use routes::Forms;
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
    Wallets,
    Network,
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
        !matches!(
            self,
            Self::Wallets | Self::Network | Self::Mining | Self::Settings
        )
    }

    fn name(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Activity => "Activity",
            Self::Wallets => "Wallets",
            Self::Network => "Network",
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

const NAVIGATION: [(Page, Icon); 6] = [
    (Page::Overview, Icon::Dashboard),
    (Page::Activity, Icon::Activity),
    (Page::Wallets, Icon::Wallet),
    (Page::Network, Icon::Network),
    (Page::Mining, Icon::Cpu),
    (Page::Settings, Icon::Settings),
];

struct Wallet {
    root: PathBuf,
    service: Option<Service>,
    forms: Forms,
    generation: u64,
    busy: Option<&'static str>,
    refresh_pending: bool,
    auth: Option<AuthDialog>,
    pairing: bool,
    pairing_target: Option<(String, String)>,
    pairing_address: String,
    pairing_qr: Option<egui::TextureHandle>,
    pairing_expires: u64,
    receive_qr: Option<egui::TextureHandle>,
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
    refresh_node: bool,
    network: String,
    appearance: String,
    profile: Value,
    balance: Value,
    showing_snapshot: bool,
    activity: Value,
    node: Value,
    saved_nodes: Value,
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
            auth: None,
            pairing: false,
            pairing_target: None,
            pairing_address: String::new(),
            pairing_qr: None,
            pairing_expires: 0,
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
            refresh_node: true,
            network: "testnet".into(),
            appearance: "system".into(),
            profile: Value::Null,
            balance: Value::Null,
            showing_snapshot: false,
            activity: Value::Null,
            node: Value::Null,
            saved_nodes: Value::Null,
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

    fn live(ctx: &egui::Context, root: PathBuf) -> Self {
        let mut app = Self::new(ctx, root);
        app.appearance = cairn_rust::wallet_client::appearance(&app.root).into();
        app.idle_minutes = cairn_rust::wallet_client::auto_lock_minutes(&app.root);
        app.service = Some(Service::start(app.root.clone(), ctx.clone()));
        app.send("open", Command::Open(app.network.clone()));
        app
    }

    fn send(&mut self, kind: &'static str, job: Command) {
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

    fn clear_private(&mut self) {
        self.forms.clear_private();
        self.password.zeroize();
        self.reveal = false;
        self.focus_password = false;
        self.balance = Value::Null;
        self.showing_snapshot = false;
        self.activity = Value::Null;
        self.reviewed = Value::Null;
        self.contact = None;
        self.receive_qr = None;
        self.reset_operator();
        self.node_detail = None;
        self.node_rename = None;
        self.close_pairing();
        self.profile["address"] = Value::Null;
        self.profile["uncertain"] = Value::Null;
        self.profile["locked"] = json!(true);
    }

    fn lock_wallet(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.busy = None;
        self.clear_private();
        self.refresh_pending = false;
        self.auth = None;
        self.call("lock", json!({"op":"lock"}));
    }

    fn process(&mut self, ctx: &egui::Context) {
        while let Some(reply) = self
            .service
            .as_ref()
            .and_then(|service| service.replies.try_recv().ok())
        {
            if reply.context != self.generation {
                continue;
            }
            if matches!(reply.kind, "node-status" | "wallet-view") {
                self.refresh_pending = false;
            } else {
                self.busy = None;
            }
            match reply.value {
                Ok(value) => match reply.kind {
                    "open" | "lock" | "select-wallet" | "create-wallet" | "restore-wallet"
                    | "open-file" | "remove-wallet" => {
                        self.clear_private();
                        // An auto-lock can be queued behind creation on a different network.
                        // Read the network from the workspace that actually handled the lock.
                        if let Some(network) = value["network"].as_str()
                            && network != self.network
                        {
                            self.network = network.into();
                            self.node = Value::Null;
                            self.saved_nodes = Value::Null;
                        }
                        if let Some(catalog) = value.get("savedCatalog") {
                            self.saved_nodes = catalog.clone();
                        }
                        self.profile = value;
                        self.forms.reset_setup();
                        self.forms.add_wallet = false;
                        if self.locked() && reply.kind == "select-wallet" {
                            self.open_auth(AuthDialog::Unlock);
                        } else {
                            self.auth = None;
                        }
                        self.next_refresh = Instant::now();
                        self.refresh_node = true;
                    }
                    "unlock" => {
                        let mut value = value;
                        if let Some(snapshot) =
                            value.as_object_mut().and_then(|p| p.remove("cachedView"))
                        {
                            self.balance = snapshot["balance"].clone();
                            self.activity = snapshot["history"].clone();
                            self.contact = snapshot["cachedAt"].as_u64();
                            self.showing_snapshot = true;
                        }
                        self.profile = value;
                        self.auth = None;
                        self.last_input = Instant::now();
                        self.feedback("Wallet unlocked");
                        self.next_refresh = Instant::now();
                    }
                    "node-status" | "reconnect" => {
                        self.saved_nodes = value["savedCatalog"].clone();
                        update_node(&mut self.node, value);
                    }
                    "issue-invitation" => {
                        if self.pairing
                            && let Some(image) = reply.qr
                        {
                            self.pairing_expires = value["expires"].as_u64().unwrap_or_default();
                            self.pairing_address = str_field(&value, "address").to_owned();
                            self.pairing_qr = Some(ctx.load_texture(
                                "phone pairing",
                                image,
                                egui::TextureOptions::NEAREST,
                            ));
                        }
                    }
                    "wallet-view" => {
                        let mut value = value;
                        let recent = &value["history"];
                        let entry_count =
                            |history: &Value| history["entries"].as_array().map_or(0, Vec::len);
                        let keep_paged = !self.showing_snapshot
                            && self.activity["tip"] == recent["tip"]
                            && entry_count(&self.activity) > entry_count(recent);
                        if !keep_paged {
                            self.activity = value["history"].take();
                        }
                        self.showing_snapshot = false;
                        self.balance = value["balance"].take();
                        self.contact = Some(cairn_rust::now());
                    }
                    _ => self.apply_route_reply(reply.kind, value),
                },
                Err(error) => {
                    if !matches!(reply.kind, "node-status" | "wallet-view") {
                        self.fail(&error);
                        if reply.kind == "start-mining" {
                            self.mining_did_not_start();
                        }
                        self.focus_password = matches!(
                            reply.kind,
                            "unlock"
                                | "create-wallet"
                                | "restore-wallet"
                                | "open-file"
                                | "send"
                                | "backup"
                                | "remove-wallet"
                        );
                    }
                }
            }
        }
        if self.profile["locked"] == false
            && (ctx.input(|i| i.viewport().minimized == Some(true))
                || self.last_input.elapsed() >= Duration::from_secs(self.idle_minutes * 60))
        {
            self.lock_wallet();
            self.feedback("Wallet locked");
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
        if self.service.is_some()
            && self.busy.is_none()
            && !self.refresh_pending
            && !self.pairing
            && Instant::now() >= self.next_refresh
            && !self.profile.is_null()
        {
            self.next_refresh = Instant::now() + Duration::from_secs(6);
            let refresh_wallet = self.profile["locked"] == false
                && self.profile["endpoint"].is_string()
                && self.node["state"] == "connected"
                && !self.refresh_node;
            self.refresh_node = !self.refresh_node;
            let (kind, command) = if refresh_wallet {
                ("wallet-view", json!({"op":"wallet-view","history":true}))
            } else {
                ("node-status", json!({"op":"node-status"}))
            };
            self.refresh_pending = self.service.as_ref().is_some_and(|service| {
                service.post(
                    kind,
                    self.generation,
                    Command::Call(command, Zeroizing::default()),
                )
            });
        }
        self.poll_mining();
        if self.busy.is_some() || self.refresh_pending {
            ctx.request_repaint_after(Duration::from_millis(48));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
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
            let active = page == self.page;
            let ink = if active { theme.teal } else { theme.quiet };
            let width = ui.available_width().max(42.);
            let (bounds, response) = ui.allocate_exact_size(vec2(width, 44.), egui::Sense::click());
            if active || response.is_pointer_button_down_on() {
                ui.painter().rect_filled(bounds, 0, theme.selected);
            }
            if response.hovered() || response.has_focus() {
                ui.painter().rect_stroke(
                    bounds,
                    0,
                    Stroke::new(if response.has_focus() { 2. } else { 1. }, theme.teal),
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
            let title = if compact {
                match self.page {
                    Page::Review => "Review",
                    Page::Authorize => "Authorize",
                    Page::Result => "Payment",
                    Page::Receive => "Receive",
                    _ => self.page.name(),
                }
            } else {
                self.page.name()
            };
            ui.add_sized(
                vec2(if compact { 85. } else { 175. }, 34.),
                egui::Label::new(heading(title, if compact { 15. } else { 21. }, theme.ink))
                    .truncate(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                    Some("connected") => ("Connected", theme.green),
                    Some("behind") => ("Node behind", theme.amber),
                    Some("disconnected") => ("Offline", theme.red),
                    _ if self.active_node().is_some() => ("Checking", theme.amber),
                    _ => ("No node", theme.quiet),
                };
                let (bounds, info) = ui.allocate_exact_size(vec2(87., 37.), egui::Sense::hover());
                let network = network_name(&self.network);
                info.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Label,
                        true,
                        format!("{network}, {status}"),
                    )
                });
                let left = bounds.left() + 4.;
                let middle = bounds.center().y;
                ui.painter().text(
                    pos2(left, middle - 7.),
                    egui::Align2::LEFT_CENTER,
                    network,
                    FontId::new(12., egui::FontFamily::Name("heading".into())),
                    theme.ink,
                );
                ui.painter()
                    .circle_filled(pos2(left + 3.2, middle + 8.), 3.2, color);
                ui.painter().text(
                    pos2(left + 12., middle + 8.),
                    egui::Align2::LEFT_CENTER,
                    status,
                    FontId::proportional(11.),
                    theme.ink,
                );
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
            });
        });
    }

    fn toolbar_icon(&self, ui: &mut Ui, theme: Theme, glyph: Icon, label: &str) -> egui::Response {
        let borderless = matches!(glyph, Icon::Eye | Icon::EyeOff);
        let response = ui.add(
            egui::Button::new("")
                .frame(!borderless)
                .fill(if borderless {
                    egui::Color32::TRANSPARENT
                } else {
                    theme.fill
                })
                .stroke(Stroke::NONE)
                .corner_radius(style::CONTROL_RADIUS)
                .min_size(vec2(34., 37.)),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        let ink = if borderless && (response.hovered() || response.has_focus()) {
            theme.teal
        } else {
            theme.ink
        };
        icon(ui.painter(), response.rect.center(), 21., glyph, ink);
        if !borderless && response.has_focus() {
            ui.painter().rect_stroke(
                response.rect,
                0,
                Stroke::new(2., theme.teal),
                egui::StrokeKind::Inside,
            );
        }
        response.on_hover_text(label)
    }

    fn balance(&mut self, ui: &mut Ui, theme: Theme) {
        let narrow = ui.available_width() < 560.;
        egui::Frame::new()
            .fill(theme.balance_fill)
            .corner_radius(style::CARD_RADIUS)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(heading("Available balance", 14., theme.balance_quiet));
                style::amount(
                    ui,
                    self.money(&self.balance, "spendable"),
                    if narrow { 35. } else { 43. },
                    theme.balance_ink,
                    theme.balance_quiet,
                );
                let freshness = if self.balance.is_null() {
                    if self.refresh_pending {
                        "Loading wallet data".into()
                    } else {
                        "Balance unavailable".into()
                    }
                } else if self.showing_snapshot || self.node["state"] != "connected" {
                    format!("Cached balance · {}", model::last_contact(self.contact))
                } else {
                    format!("Updated {}", model::last_contact(self.contact))
                };
                ui.label(
                    RichText::new(freshness)
                        .color(theme.balance_quiet)
                        .size(12.),
                );
                ui.add(egui::Separator::default().spacing(8.));
                let totals = [
                    ("Confirmed", "confirmed"),
                    ("Pending", "unconfirmed"),
                    ("Waiting for maturity", "immature"),
                    ("Reserved", "reserved"),
                ];
                if narrow {
                    ui.style_mut().spacing.interact_size.y = 20.;
                    for (title, key) in totals {
                        self.data_row(ui, theme, title, &self.money(&self.balance, key), true);
                    }
                } else {
                    ui.columns(4, |columns| {
                        for (column, (title, key)) in columns.iter_mut().zip(totals) {
                            column.label(RichText::new(title).size(12.).color(theme.balance_quiet));
                            column.label(heading(
                                self.money(&self.balance, key),
                                15.,
                                theme.balance_ink,
                            ));
                        }
                    });
                }
            });
    }

    fn money(&self, value: &Value, key: &str) -> String {
        if self.hidden {
            "•••••".into()
        } else {
            format_amount(value[key].as_str())
        }
    }

    fn payment_actions(&mut self, ui: &mut Ui, theme: Theme) {
        ui.add_space(12.);
        ui.horizontal_wrapped(|ui| {
            for (page, name, glyph) in [
                (Page::Details, "Send", Icon::Send),
                (Page::Receive, "Receive", Icon::Receive),
            ] {
                if action(
                    ui,
                    theme,
                    name,
                    Some(glyph),
                    page == Page::Details,
                    vec2(94., 40.),
                )
                .clicked()
                {
                    self.page = page;
                }
            }
        });
    }

    fn active_node(&self) -> Option<&Value> {
        self.profile["nodes"]
            .as_array()?
            .iter()
            .find(|row| row["active"] == true && row["local"] == true)
    }

    fn connection(&mut self, ui: &mut Ui, theme: Theme) {
        card(ui, theme, 20, |ui| {
            ui.horizontal(|ui| {
                ui.label(heading("Network connection", 16., theme.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(30., 29.), egui::Sense::hover());
                    ui.painter().rect_filled(r, 7, theme.fill);
                    icon(ui.painter(), r.center(), 17., Icon::Network, theme.quiet);
                });
            });
            let state = str_field(&self.node, "state");
            let active = self.active_node();
            let label = node_label(&self.node, active.is_some());
            ui.label(heading(label, 14., theme.ink));
            let label = active
                .map(|node| str_field(node, "name"))
                .filter(|name| !name.is_empty())
                .unwrap_or("No active node");
            self.data_row(ui, theme, "Active node", label, false);
            self.data_row(
                ui,
                theme,
                if state == "disconnected" {
                    "Last known height"
                } else {
                    "Chain height"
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
            {
                let chain = &self.node["chain"];
                if let Some(peers) = chain["connections"].as_u64() {
                    self.data_row(ui, theme, "Connected peers", &peers.to_string(), true);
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
                if let Some(work) = chain["nextBlockWork"].as_str() {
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
        });
    }

    fn data_row(&self, ui: &mut Ui, theme: Theme, title: &str, value: &str, _numeric: bool) {
        ui.scope(|ui| {
            ui.style_mut().spacing.interact_size.y = 21.;
            ui.horizontal(|ui| {
                if title == "Chain height" {
                    let (slot, _) = ui.allocate_exact_size(vec2(16., 18.), egui::Sense::hover());
                    icon(ui.painter(), slot.center(), 15., Icon::Stacks, theme.quiet);
                }
                ui.label(RichText::new(title).color(theme.quiet).size(13.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(value).color(theme.ink).size(13.));
                });
            });
        });
    }

    fn overview(&mut self, ui: &mut Ui, theme: Theme) {
        self.balance(ui, theme);
        self.payment_actions(ui, theme);
        ui.add_space(10.);
        self.history(ui, theme, true);
    }

    fn history(&mut self, ui: &mut Ui, theme: Theme, recent: bool) {
        ui.horizontal(|ui| {
            ui.label(heading(
                if recent {
                    "Recent activity"
                } else {
                    "Activity"
                },
                21.,
                theme.ink,
            ));
            if recent {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, theme, "View all activity", None, false, vec2(104., 32.))
                        .clicked()
                    {
                        self.page = Page::Activity;
                    }
                });
            }
        });
        if !recent {
            ui.horizontal_wrapped(|ui| {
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
                        .desired_width(236.),
                );
            });
        }
        let rows = self.activity["entries"]
            .as_array()
            .cloned()
            .map(|mut rows| {
                if !recent {
                    let query = self.forms.search.trim().to_ascii_lowercase();
                    rows.retain(|row| {
                        let sent = str_field(row, "net").starts_with('-');
                        (self.forms.direction == 0 || (self.forms.direction == 1) == sent)
                            && (query.is_empty()
                                || str_field(row, "txid").to_ascii_lowercase().contains(&query))
                    });
                }
                rows
            });
        card(ui, theme, 16, |ui| {
            let Some(rows) = rows.filter(|rows| !rows.is_empty()) else {
                ui.label(
                    RichText::new(if self.activity.is_null() {
                        "Activity is unavailable until the wallet refreshes."
                    } else {
                        "Your transactions will appear here."
                    })
                    .color(theme.quiet),
                );
                if action(ui, theme, "Receive CRN", None, false, vec2(94., 36.)).clicked() {
                    self.page = Page::Receive;
                }
                return;
            };
            let width = ui.available_width();
            let wide = width > 670.;
            if wide {
                self.table_cells(
                    ui,
                    theme,
                    &["Date", "Type", "Transaction ID", "Amount", "Status"],
                    width,
                    None,
                );
                ui.separator();
            }
            for (i, row) in rows.iter().take(if recent { 4 } else { 50 }).enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let delta = str_field(row, "net");
                let incoming = !delta.starts_with('-');
                let (kind, glyph) = if row["coinbase"] == true {
                    ("Mining reward", Icon::Reward)
                } else if incoming {
                    ("Received CRN", Icon::Receive)
                } else {
                    ("Sent CRN", Icon::Send)
                };
                let date = date(row["time"].as_u64(), true).unwrap_or_else(|| {
                    row["height"]
                        .as_u64()
                        .map(|v| format!("Block {v}"))
                        .unwrap_or_else(|| "—".into())
                });
                let money = self.money(row, "net");
                let amount = if incoming && !self.hidden {
                    format!("+{money} CRN")
                } else {
                    format!("{money} CRN")
                };
                let status = if row["status"] == "pending" || row["confirmations"] == 0 {
                    "Pending"
                } else {
                    "Confirmed"
                };
                let id = str_field(row, "txid");
                let short_id = id
                    .get(..10)
                    .map_or_else(|| "—".to_owned(), |prefix| format!("{prefix}…"));
                let top = ui.next_widget_position().y;
                if wide {
                    self.table_cells(
                        ui,
                        theme,
                        &[&date, kind, &short_id, &amount, status],
                        width,
                        Some((glyph, incoming)),
                    );
                } else {
                    ui.horizontal(|ui| {
                        self.direction_icon(ui, theme, glyph, incoming);
                        ui.vertical(|ui| {
                            ui.label(heading(kind, 14., theme.ink));
                            ui.label(RichText::new(date).color(theme.quiet).size(12.));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.vertical(|ui| {
                                ui.label(heading(&amount, 13., theme.ink));
                                ui.label(RichText::new(status).size(12.).color(theme.quiet));
                            });
                        });
                    });
                }
                if !id.is_empty() {
                    let zone = Rect::from_min_max(
                        pos2(ui.max_rect().left(), top),
                        pos2(ui.max_rect().left() + width, ui.next_widget_position().y),
                    );
                    let click = ui.interact(
                        zone,
                        ui.scope_id().with(("transaction", id)),
                        egui::Sense::click(),
                    );
                    click.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Details for {kind}"),
                        )
                    });
                    if click.clicked() {
                        self.forms.detail = row.clone();
                        self.forms.detail_open = true;
                    }
                }
            }
        });
        if !recent
            && self.activity["cursor"].is_string()
            && action(
                ui,
                theme,
                "Older transactions",
                None,
                false,
                vec2(154., 37.),
            )
            .clicked()
        {
            self.call(
                "history",
                json!({"op":"history","cursor":self.activity["cursor"],"tip":self.activity["tip"]}),
            );
        }
    }

    fn direction_icon(&self, ui: &mut Ui, theme: Theme, glyph: Icon, incoming: bool) {
        let (r, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
        ui.painter()
            .rect_filled(r, 7, if incoming { theme.selected } else { theme.fill });
        icon(
            ui.painter(),
            r.center(),
            16.,
            glyph,
            if incoming { theme.teal } else { theme.quiet },
        );
    }

    fn table_cells(
        &self,
        ui: &mut Ui,
        theme: Theme,
        cells: &[&str; 5],
        width: f32,
        dir: Option<(Icon, bool)>,
    ) {
        let space = ui.spacing().item_spacing.x;
        let width = width - 4. * space;
        let columns = [0.19, 0.21, 0.21, 0.23, 0.16];
        ui.horizontal(|ui| {
            for ((i, text), fraction) in cells.iter().enumerate().zip(columns) {
                let align = if i >= 3 {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let cell_size = vec2(width * fraction, if dir.is_some() { 42. } else { 23. });
                let (bounds, _) = ui.allocate_exact_size(cell_size, egui::Sense::hover());
                let mut cell = ui.new_child(UiBuilder::new().max_rect(bounds).layout(align));
                cell.set_clip_rect(ui.clip_rect().intersect(bounds));
                {
                    let ui = &mut cell;
                    if i == 1
                        && let Some((glyph, incoming)) = dir
                    {
                        self.direction_icon(ui, theme, glyph, incoming);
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
                        text = text.monospace();
                    }
                    ui.add(egui::Label::new(text).truncate());
                }
            }
        });
    }

    fn review(&mut self, ui: &mut Ui, theme: Theme) {
        let width = ui.available_width().min(740.);
        ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (title, active) in [
                    ("Details", false),
                    ("Review", true),
                    ("Authorize", false),
                    ("Result", false),
                ] {
                    ui.label(heading(
                        title,
                        13.,
                        if active { theme.teal } else { theme.quiet },
                    ));
                    if title != "Result" {
                        ui.label(RichText::new(" / ").color(theme.line));
                    }
                }
            });
            ui.add_space(10.);
            card(ui, theme, 24, |ui| {
                ui.label(heading("Amount", 14., theme.quiet));
                style::amount(
                    ui,
                    self.money(&self.reviewed, "amount"),
                    37.,
                    theme.ink,
                    theme.quiet,
                );
                ui.add_space(8.);
                self.data_row(
                    ui,
                    theme,
                    "Network fee",
                    &format!("{} CRN", self.money(&self.reviewed, "fee")),
                    true,
                );
                ui.separator();
                self.data_row(
                    ui,
                    theme,
                    "Total debit",
                    &format!("{} CRN", self.money(&self.reviewed, "total")),
                    true,
                );
            });
            ui.add_space(12.);
            card(ui, theme, 24, |ui| {
                ui.label(heading("Payment details", 17., theme.ink));
                self.data_row(ui, theme, "From", str_field(&self.profile, "name"), false);
                self.data_row(ui, theme, "Network", network_name(&self.network), false);
                ui.separator();
                ui.label(heading("Recipient address", 13., theme.quiet));
                ui.add(
                    egui::Label::new(
                        RichText::new(str_field(&self.reviewed, "address"))
                            .monospace()
                            .color(theme.ink),
                    )
                    .wrap()
                    .selectable(true),
                );
                if action(
                    ui,
                    theme,
                    "Copy address",
                    Some(Icon::Copy),
                    false,
                    vec2(108., 36.),
                )
                .clicked()
                {
                    ui.ctx()
                        .copy_text(str_field(&self.reviewed, "address").to_owned());
                }
            });
            ui.add_space(13.);
            ui.horizontal_wrapped(|ui| {
                if action(ui, theme, "Edit details", None, false, vec2(118., 44.)).clicked() {
                    self.page = Page::Details;
                }
                if action(
                    ui,
                    theme,
                    "Continue to authorization",
                    None,
                    true,
                    vec2(215., 44.),
                )
                .clicked()
                {
                    self.page = Page::Authorize;
                }
            });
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
                    .align(if centered {
                        egui::Align2::CENTER_CENTER
                    } else {
                        egui::Align2::LEFT_CENTER
                    })
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO),
            )
            .labelled_by(label.id);
        if std::mem::take(&mut self.focus_password) {
            field.request_focus();
        }
        ui.painter().set(
            background,
            egui::Shape::rect_filled(bounds, 0, theme.canvas),
        );
        ui.painter().rect_stroke(
            bounds,
            0,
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
            if !self.error.is_empty() {
                ui.label(public_error(&self.error));
                if action(ui, theme, "Retry", None, true, vec2(90., 40.)).clicked() {
                    self.send("open", Command::Open(self.network.clone()));
                }
            }
            return;
        }
        if self.locked() && self.page.wallet_required() {
            ui.label(heading("Wallet locked", 24., theme.ink));
            ui.label("Unlock to view wallet data or use payments.");
            if action(
                ui,
                theme,
                "Unlock wallet",
                Some(Icon::Lock),
                true,
                vec2(145., 40.),
            )
            .clicked()
            {
                self.open_auth(AuthDialog::Unlock);
            }
            return;
        }
        if self.profile["hasWallet"] != true
            && !matches!(self.page, Page::Network | Page::Mining | Page::Settings)
        {
            self.setup(ui, theme);
            return;
        }
        match self.page {
            Page::Overview => self.overview(ui, theme),
            Page::Activity => self.history(ui, theme, false),
            Page::Review => self.review(ui, theme),
            Page::Network => self.nodes(ui, theme),
            Page::Mining => self.mining_page(ui, theme),
            Page::Wallets => self.wallet_management(ui, theme),
            Page::Settings => self.settings(ui, theme),
            Page::Details => self.send_details(ui, theme),
            Page::Authorize => self.confirm_send(ui, theme),
            Page::Result => self.result(ui, theme),
            Page::Receive => self.receive(ui, theme),
        }
    }
}

impl eframe::App for Wallet {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process(&ctx);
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
        let compact = ui.available_width() < 1120.;
        let compact_header = ui.available_width() < 760.;
        if self.auth == Some(AuthDialog::Unlock) {
            // The frosted silhouette is drawn from theme colors only. No wallet
            // content or even wallet labels are rendered behind the unlock dialog.
            let rect = ui.max_rect();
            for panel in [
                egui::Rect::from_min_size(
                    rect.min,
                    vec2((rect.width() * 0.2).min(170.), rect.height()),
                ),
                egui::Rect::from_min_size(
                    rect.min + vec2(rect.width() * 0.24, 36.),
                    vec2(rect.width() * 0.70, 46.),
                ),
                egui::Rect::from_min_size(
                    rect.min + vec2(rect.width() * 0.24, 120.),
                    vec2(rect.width() * 0.70, (rect.height() * 0.34).min(200.)),
                ),
            ] {
                let shadow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: 44,
                    spread: 6,
                    color: theme.ink.linear_multiply(0.28),
                };
                ui.painter().add(shadow.as_shape(panel, style::CARD_RADIUS));
                ui.painter()
                    .rect_filled(panel, style::CARD_RADIUS, theme.fill);
            }
            self.dialogs(&ctx, theme);
            #[cfg(feature = "visual-fixtures")]
            self.capture(&ctx);
            return;
        }
        {
            egui::Panel::left("navigation")
                .exact_size(if compact { 68. } else { 224. })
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
                        .inner_margin(Margin::symmetric(if compact { 16 } else { 28 }, 10)),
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
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(1340.);
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(width, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_min_width(width);
                                egui::Frame::new()
                                    .inner_margin(Margin::symmetric(
                                        if compact { 12 } else { 22 },
                                        16,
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

fn public_error(code: &str) -> &str {
    match code {
        "mining-worker" => "The mining worker stopped unexpectedly.",
        "mining-gpu-unavailable" => {
            "This GPU did not pass its mining check. Select another GPU or CPU."
        }
        "mining-gpu-worker" => {
            "The graphics driver or mining process stopped. Select another GPU or CPU."
        }
        "mining-gpu-timeout" => "The GPU stopped responding. Select another GPU or CPU.",
        "mining-gpu-result" => "The GPU returned an invalid solution. Select another GPU or CPU.",
        "mining-settings" => "Review the mining settings and try again.",
        "mining-stopped" => "Mining was stopped.",
        "local-pairing-required" | "phone-listener-disabled" => {
            "Launch or select a local node with phone pairing enabled."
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
        "name-length-or-character" => {
            "Enter a name up to 48 characters without control characters."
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
        "wallet-file-missing" => "Select the wallet’s encrypted file or restore a backup.",
        "phone-connect" | "rpc-connect" | "rpc-timeout" => {
            "The node didn’t answer. Check the address and try again."
        }
        "rpc-profile-not-running" => "Start this local node, then select Reconnect.",
        "phone-authentication" | "phone-session-expired" | "phone-session-expired-or-network" => {
            "Pair again with a fresh invitation from this node."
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
    if next["state"] == "disconnected" {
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
    fn fixture(ctx: &egui::Context, view: &str, theme: &str, output: PathBuf) -> Self {
        use cairn_rust::{consensus::Network, wallet};
        let mut app = Self::new(ctx, PathBuf::new());
        app.appearance = theme.into();
        let network = Network::named("testnet").unwrap();
        let address = wallet::address(network, [21; 32]).unwrap();
        let name = "Harbor Reserve and Long-term Savings";
        app.profile = json!({
            "hasWallet":true,"locked":view=="locked","name":name,"address":address,
            "walletId":"fixture","wallets":[{"id":"fixture","name":name,"active":true},
                {"id":"fixture-2","name":"Shared expenses","active":false}],
            "nodes":[{"active":true,"local":true,"name":"Harbor Test Node"}]
        });
        app.balance = json!({"spendable":"42507318649275","confirmed":"42791818649275","unconfirmed":"286501000000","immature":"5000000000","reserved":"75000000000"});
        app.node = json!({"state":"connected","chain":{"height":1248460,"bytes":2341580,"connections":5,"nextBlockWork":"256"},"lastContact":cairn_rust::now()-180});
        app.saved_nodes = json!({"nodes":[
            {"id":"fixture-node","name":"Harbor Test Node","network":"testnet","state":"running","active":true,
                "bytes":2341580,"folder":"C:/CAIRN/testnet/harbor"},
            {"id":"fixture-mainnet","name":"Mainnet relay","network":"mainnet","state":"running","active":false,
                "bytes":5024000,"folder":"C:/CAIRN/mainnet/relay"},
            {"id":"fixture-stopped","name":"Regtest Sandbox","network":"regtest","state":"stopped","active":false,
                "bytes":450560,"folder":"C:/CAIRN/regtest/sandbox"}
        ]});
        app.profile["nodes"] = json!([
            {"id":"fixture-node","active":true,"local":true,"name":"Harbor Test Node"},
            {"id":"fixture-stopped","active":false,"local":true,"name":"Backup Test Node"}
        ]);
        app.contact = Some(cairn_rust::now() - 180);
        app.activity = json!({"entries":[
            {"time":1795342080u64,"net":"185000000000","status":"pending","confirmations":0,
             "txid":"8b2eac33769a9ee50b1b6592beae47511e6c4d2686beabd4214e878728d7ab92"},
            {"time":1795332900u64,"net":"-64725100365","confirmations":26,"fee":"1000",
             "txid":"74d0dc33769a9ee50b1b6592beae47511e6c4d2686beabd4214e878728d7ab91"},
            {"time":1795220100u64,"net":"1500000000000","confirmations":58,"coinbase":true,
             "txid":"71cddc33769a9ee50b1b6592beae47511e6c4d2686beabd4214e878728d7ab93"}
        ]});
        app.reviewed = json!({"amount":"64725100365","fee":"1000","total":"64725101365","address":wallet::address(network,[94;32]).unwrap()});
        app.page = match view {
            "review" => Page::Review,
            "transaction" => Page::Activity,
            "network" | "pairing" | "launch" | "node-detail" => Page::Network,
            "wallets" => Page::Wallets,
            "mining" => Page::Mining,
            "settings" => Page::Settings,
            _ => Page::Overview,
        };
        match view {
            "password" => app.begin_wallet_dialog("fixture", name, false),
            "locked" => app.open_auth(AuthDialog::Unlock),
            "wallets" => app.open_auth(AuthDialog::Switch),
            "transaction" => {
                app.forms.detail = app.activity["entries"][1].clone();
                app.forms.detail_open = true;
            }
            "pairing" => {
                let image = qr::encode("CAIRN fixture · visual preview").unwrap();
                app.pairing = true;
                app.pairing_expires = cairn_rust::now() + 120;
                app.pairing_qr = Some(ctx.load_texture(
                    "visual pairing code",
                    image,
                    egui::TextureOptions::NEAREST,
                ));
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
        .join("CairnRust")
}

fn app_icon() -> egui::IconData {
    let tile = image::load_from_memory(include_bytes!("../assets/cairn-app.png"))
        .expect("Bundled Cairn app icon")
        .into_rgba8();
    let (width, height) = tile.dimensions();
    egui::IconData {
        rgba: tile.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    if mining::gpu_worker_entry() {
        return Ok(());
    }
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(feature = "visual-fixtures")]
    if let [flag, screen, theme, width, height, output] = args.as_slice()
        && flag == "--fixture"
    {
        let sizes =
            [width, height].map(|s| s.to_string_lossy().parse::<f32>().expect("fixture size"));
        let screen = screen.to_string_lossy().into_owned();
        let theme = theme.to_string_lossy().into_owned();
        let output = PathBuf::from(output);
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
                Ok(Box::new(Wallet::fixture(
                    &cc.egui_ctx,
                    &screen,
                    &theme,
                    output,
                )))
            }),
        );
    }
    let root = match args.as_slice() {
        [] => data_root(),
        [flag, directory] if flag == "--data-dir" && PathBuf::from(directory).is_absolute() => {
            PathBuf::from(directory)
        }
        _ => {
            eprintln!("Usage: cairn-wallet-desktop [--data-dir ABSOLUTE_PATH]");
            std::process::exit(2);
        }
    };
    eframe::run_native(
        "CAIRN Wallet",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(app_icon())
                .with_inner_size([1440., 900.])
                .with_min_inner_size([420., 580.]),
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Wallet::live(&cc.egui_ctx, root)))),
    )
}

#[cfg(test)]
mod interface_tests {
    use super::*;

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
        assert!(app.auth.is_none());
        app.select_saved_wallet("selected");
        assert!(matches!(app.auth, Some(AuthDialog::Unlock)));
    }
}
