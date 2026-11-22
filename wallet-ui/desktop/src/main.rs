#![forbid(unsafe_code)]

mod model;
mod qr;
mod routes;
mod style;

use eframe::egui::{
    self, Align, Color32, FontId, Layout, Margin, Rect, RichText, Stroke, Ui, UiBuilder, pos2, vec2,
};
use model::{Command, Service, date, format_amount, network_name, str_field};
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
    Settings,
    Details,
    Review,
    Authorize,
    Result,
    Receive,
    Scan,
    Inbox,
    Transaction,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Activity => "Activity",
            Self::Wallets => "Wallets",
            Self::Network => "Network",
            Self::Settings => "Settings",
            Self::Details => "Send CRN",
            Self::Review => "Review payment",
            Self::Authorize => "Authorize payment",
            Self::Result => "Payment status",
            Self::Receive => "Receive CRN",
            Self::Scan => "Read a QR code",
            Self::Inbox => "Notifications",
            Self::Transaction => "Transaction details",
        }
    }
}

const NAVIGATION: [(Page, Icon); 5] = [
    (Page::Overview, Icon::Dashboard),
    (Page::Activity, Icon::Activity),
    (Page::Wallets, Icon::Wallet),
    (Page::Network, Icon::Network),
    (Page::Settings, Icon::Settings),
];

struct Wallet {
    root: PathBuf,
    service: Option<Service>,
    forms: Forms,
    generation: u64,
    busy: Option<&'static str>,
    #[cfg(feature = "visual-fixtures")]
    start: Instant,
    next_refresh: Instant,
    refresh_node: bool,
    network: String,
    appearance: String,
    profile: Value,
    balance: Value,
    activity: Value,
    node: Value,
    reviewed: Value,
    page: Page,
    hidden: bool,
    reveal: bool,
    password: String,
    error: String,
    motion: Option<(Instant, bool, Value)>,
    reduce_motion: bool,
    contact: Option<u64>,
    mark: egui::TextureHandle,
    lock_sprites: [egui::TextureHandle; 3],
    #[cfg(feature = "visual-fixtures")]
    fixture: Option<Fixture>,
}

#[cfg(feature = "visual-fixtures")]
struct Fixture {
    path: PathBuf,
    requested: bool,
    lock_phase: Option<(f32, bool)>,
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
        let lock_sprites = [
            load(
                "locked emoji",
                include_bytes!("../../assets/lock-closed.png"),
            ),
            load(
                "unlocked emoji",
                include_bytes!("../../assets/lock-open.png"),
            ),
            load("key emoji", include_bytes!("../../assets/lock-key.png")),
        ];
        Self {
            root,
            service: None,
            forms: Forms::default(),
            generation: 0,
            busy: None,
            #[cfg(feature = "visual-fixtures")]
            start: Instant::now(),
            next_refresh: Instant::now() + Duration::from_secs(1),
            refresh_node: true,
            network: "testnet".into(),
            appearance: "system".into(),
            profile: Value::Null,
            balance: Value::Null,
            activity: Value::Null,
            node: Value::Null,
            reviewed: Value::Null,
            page: Page::Overview,
            hidden: false,
            reveal: false,
            password: String::new(),
            error: String::new(),
            motion: None,
            reduce_motion: false,
            contact: None,
            mark,
            lock_sprites,
            #[cfg(feature = "visual-fixtures")]
            fixture: None,
        }
    }

    fn live(ctx: &egui::Context, root: PathBuf) -> Self {
        let mut app = Self::new(ctx, root);
        app.appearance = cairn_rust::wallet_client::appearance(&app.root).into();
        app.service = Some(Service::start(app.root.clone()));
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
        self.balance = Value::Null;
        self.activity = Value::Null;
        self.reviewed = Value::Null;
        self.contact = None;
        self.profile["address"] = Value::Null;
        self.profile["uncertain"] = Value::Null;
        self.profile["locked"] = json!(true);
    }

    fn lock_wallet(&mut self) {
        let animate = !self.locked() && !self.reduce_motion;
        self.generation = self.generation.wrapping_add(1);
        self.busy = None;
        self.clear_private();
        self.page = Page::Overview;
        self.call("lock", json!({"op":"lock"}));
        self.motion = animate.then(|| (Instant::now(), false, Value::Null));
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
            self.busy = None;
            match reply.value {
                Ok(value) => match reply.kind {
                    "open" | "lock" | "select-wallet" | "create-wallet" | "restore-wallet"
                    | "open-file" | "remove-wallet" => {
                        self.clear_private();
                        self.profile = value;
                        self.forms.reset_setup();
                        self.page = Page::Overview;
                        self.next_refresh = Instant::now();
                        self.refresh_node = true;
                    }
                    "unlock" => {
                        if self.reduce_motion {
                            self.profile = value
                        } else {
                            self.motion = Some((Instant::now(), true, value));
                        }
                        self.next_refresh = Instant::now();
                    }
                    "node-status" | "reconnect" => self.node = value,
                    "wallet-view" => {
                        self.balance = value["balance"].clone();
                        if self.activity["tip"] != value["history"]["tip"]
                            || self.activity.is_null()
                        {
                            self.activity = value["history"].clone();
                        }
                        self.contact = Some(cairn_rust::now());
                    }
                    _ => self.apply_route_reply(reply.kind, value),
                },
                Err(error) => {
                    if matches!(reply.kind, "node-status" | "wallet-view") {
                        self.node["state"] = json!("disconnected");
                    } else {
                        self.error = error;
                    }
                }
            }
        }
        if ctx.input(|i| i.viewport().minimized == Some(true))
            && (self.profile["locked"] == false || self.motion.as_ref().is_some_and(|m| m.1))
        {
            self.lock_wallet();
            self.motion = None;
        }
        if self
            .motion
            .as_ref()
            .is_some_and(|m| m.0.elapsed() >= Duration::from_millis(780))
            && let Some((_, true, profile)) = self.motion.take()
        {
            self.profile = profile;
        }
        if self.service.is_some()
            && self.busy.is_none()
            && self.motion.is_none()
            && Instant::now() >= self.next_refresh
            && !self.profile.is_null()
        {
            self.next_refresh = Instant::now() + Duration::from_secs(6);
            let refresh_wallet = self.profile["locked"] == false
                && self.profile["endpoint"].is_string()
                && !self.refresh_node;
            self.refresh_node = !self.refresh_node;
            if refresh_wallet {
                self.call("wallet-view", json!({"op":"wallet-view","history":true}));
            } else {
                self.call("node-status", json!({"op":"node-status"}));
            }
        }
        if self.motion.is_some() || self.busy.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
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
                .corner_radius(8)
                .inner_margin(6)
                .show(ui, |ui| self.mark(ui, if compact { 25. } else { 32. }));
            if !compact {
                ui.label(heading("CAIRN", 21., theme.ink));
            }
        });
    }

    fn nav(&mut self, ui: &mut Ui, theme: Theme, compact: bool) {
        self.brand(ui, theme, compact);
        ui.add_space(32.);
        for (page, glyph) in NAVIGATION {
            let active = page == self.page;
            let ink = if active { theme.teal } else { theme.quiet };
            let width = ui.available_width().max(42.);
            let empty = if compact {
                String::new()
            } else {
                format!("       {}", page.name())
            };
            let response = ui.add(
                egui::Button::new(heading(empty, 14., ink))
                    .frame(active)
                    .fill(if active { theme.selected } else { theme.paper })
                    .stroke(Stroke::NONE)
                    .corner_radius(8)
                    .min_size(vec2(width, 44.)),
            );
            icon(
                ui.painter(),
                pos2(
                    response.rect.left()
                        + if compact {
                            response.rect.width() / 2.
                        } else {
                            21.
                        },
                    response.rect.center().y,
                ),
                20.,
                glyph,
                ink,
            );
            if response.hovered() || response.has_focus() {
                ui.painter().rect_stroke(
                    response.rect,
                    8,
                    Stroke::new(1., theme.teal),
                    egui::StrokeKind::Inside,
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
            if compact {
                ui.add_sized(
                    vec2(99., 29.),
                    egui::Label::new(heading(self.page.name(), 16., theme.ink)).truncate(),
                );
            } else {
                ui.label(heading(self.page.name(), 22., theme.ink));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self
                    .toolbar_icon(ui, theme, Icon::Lock, "Lock wallet")
                    .clicked()
                {
                    self.lock_wallet();
                }
                if self
                    .toolbar_icon(ui, theme, Icon::Bell, "Notifications")
                    .clicked()
                {
                    self.nav_to(Page::Inbox);
                }
                let color = if self.node["state"] == "connected" {
                    theme.green
                } else {
                    theme.amber
                };
                let response = ui.add(
                    egui::Button::new(heading(
                        format!("     {}    ", network_name(&self.network)),
                        13.,
                        theme.ink,
                    ))
                    .min_size(vec2(112., 40.)),
                );
                ui.painter().circle_filled(
                    pos2(response.rect.left() + 14., response.rect.center().y),
                    3.3,
                    color,
                );
                icon(
                    ui.painter(),
                    pos2(response.rect.right() - 14., response.rect.center().y),
                    15.,
                    Icon::Chevron,
                    theme.quiet,
                );
                egui::Popup::menu(&response).show(|ui| {
                    ui.set_min_width(152.);
                    for name in ["mainnet", "testnet", "regtest"] {
                        if ui
                            .selectable_label(self.network == name, network_name(name))
                            .clicked()
                        {
                            self.switch(name.into());
                            ui.close();
                        }
                    }
                    if ui.button("Manage nodes").clicked() {
                        self.nav_to(Page::Network);
                        ui.close();
                    }
                });
                if !compact {
                    let name = str_field(&self.profile, "name");
                    let summary = if name.chars().count() > 24 {
                        format!("{}…", name.chars().take(23).collect::<String>())
                    } else {
                        name.to_owned()
                    };
                    let wallet_button = action(
                        ui,
                        theme,
                        &summary,
                        Some(Icon::Wallet),
                        false,
                        vec2(155., 40.),
                    )
                    .on_hover_text(name);
                    egui::Popup::menu(&wallet_button).show(|ui| {
                        ui.set_min_width(196.);
                        for wallet in self.profile["wallets"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                        {
                            let label = format!("{} · Encrypted", str_field(&wallet, "name"));
                            if ui
                                .selectable_label(wallet["active"] == true, label)
                                .clicked()
                            {
                                self.call(
                                    "select-wallet",
                                    json!({"op":"select-wallet","id":wallet["id"]}),
                                );
                                ui.close();
                            }
                        }
                        if ui.button("Manage wallets").clicked() {
                            self.nav_to(Page::Wallets);
                            ui.close();
                        }
                    });
                }
            });
        });
    }

    fn toolbar_icon(&self, ui: &mut Ui, theme: Theme, glyph: Icon, label: &str) -> egui::Response {
        let response = ui.add(egui::Button::new("").min_size(vec2(40., 40.)));
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
        icon(ui.painter(), response.rect.center(), 19., glyph, theme.ink);
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect,
                7,
                Stroke::new(2., theme.teal),
                egui::StrokeKind::Inside,
            );
        }
        response.on_hover_text(label)
    }

    fn balance(&mut self, ui: &mut Ui, theme: Theme) {
        let width = ui.available_width();
        let narrow = width < 520.;
        let height = if narrow { 294. } else { 278. };
        let (r, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
        style::gradient(ui.painter(), r, theme.shade);
        let edge = r.right() - 12.;
        let top = r.top() + 10.;
        ui.painter()
            .with_clip_rect(r.shrink(2.))
            .add(egui::Shape::line(
                vec![
                    pos2(edge - 66., top),
                    pos2(edge - 34., top + 50.),
                    pos2(edge - 56., top + 90.),
                    pos2(edge - 20., top + 144.),
                    pos2(edge - 40., top + 201.),
                    pos2(edge, top + 239.),
                ],
                Stroke::new(1., theme.balance_rule.linear_multiply(0.50)),
            ));
        let body = r.shrink2(vec2(if narrow { 20. } else { 26. }, 21.));
        let mut inner = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        {
            let ui = &mut inner;
            ui.horizontal(|ui| {
                ui.label(heading("Available balance", 15., theme.balance_quiet));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let response = ui.add(
                        egui::Button::new("")
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1., theme.balance_rule))
                            .min_size(vec2(34., 32.)),
                    );
                    icon(
                        ui.painter(),
                        response.rect.center(),
                        17.,
                        if self.hidden { Icon::EyeOff } else { Icon::Eye },
                        theme.balance_ink,
                    );
                    if response
                        .on_hover_text(if self.hidden {
                            "Show balances"
                        } else {
                            "Hide balances"
                        })
                        .clicked()
                    {
                        self.hidden = !self.hidden;
                    }
                });
            });
            ui.add_space(10.);
            let value = if self.hidden {
                "••••••".into()
            } else {
                format_amount(self.balance["spendable"].as_str())
            };
            let default_size = if narrow { 40. } else { 48. };
            let measured = ui
                .painter()
                .layout_no_wrap(
                    value.clone(),
                    FontId::new(default_size, egui::FontFamily::Name("heading".into())),
                    theme.balance_ink,
                )
                .size()
                .x;
            let size = (default_size * ((body.width() - 47.) / measured.max(1.)).min(1.)).max(17.);
            ui.horizontal_wrapped(|ui| {
                ui.label(heading(value, size, theme.balance_ink));
                ui.label(heading("CRN", 15., theme.balance_quiet));
            });
            let freshness = if self.balance.is_null() {
                if self.busy == Some("wallet-view") {
                    "Loading wallet data".into()
                } else {
                    "Balance unavailable".into()
                }
            } else if str_field(&self.node, "state") == "behind"
                || self.node["state"] == "disconnected"
            {
                format!("Cached balance · {}", model::last_contact(self.contact))
            } else {
                format!("Updated {}", model::last_contact(self.contact))
            };
            ui.label(
                RichText::new(freshness)
                    .color(theme.balance_quiet)
                    .size(13.),
            );
            ui.add_space(if narrow { 12. } else { 17. });
            ui.painter().line_segment(
                [
                    pos2(body.left(), ui.cursor().top()),
                    pos2(body.right() - 2., ui.cursor().top()),
                ],
                Stroke::new(1., theme.balance_rule),
            );
            ui.add_space(14.);
            if narrow {
                ui.style_mut().spacing.interact_size.y = 24.;
                for (title, key) in [
                    ("Confirmed", "confirmed"),
                    ("Pending", "unconfirmed"),
                    ("Reserved", "reserved"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).color(theme.balance_quiet).size(12.));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(heading(
                                self.money(&self.balance, key),
                                13.,
                                theme.balance_ink,
                            ));
                        });
                    });
                }
            } else {
                ui.columns(3, |columns| {
                    for (col, (title, key)) in columns.iter_mut().zip([
                        ("Confirmed", "confirmed"),
                        ("Pending", "unconfirmed"),
                        ("Reserved", "reserved"),
                    ]) {
                        col.label(RichText::new(title).color(theme.balance_quiet).size(12.));
                        col.label(heading(
                            self.money(&self.balance, key),
                            15.,
                            theme.balance_ink,
                        ));
                    }
                });
            }
        }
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
                (Page::Scan, "Scan", Icon::Scan),
            ] {
                if action(
                    ui,
                    theme,
                    name,
                    Some(glyph),
                    page == Page::Details,
                    vec2(106., 44.),
                )
                .clicked()
                {
                    self.page = page;
                }
            }
        });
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
            let (label, tone) = match state {
                "behind" => ("Node is behind", theme.amber),
                "connected" => ("Connected", theme.green),
                "disconnected" => ("Connection lost", theme.red),
                _ => ("Node not configured", theme.quiet),
            };
            ui.add_space(5.);
            style::signal(ui, theme, label, tone, 14.);
            ui.add_space(9.);
            let active = self.profile["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|node| node["active"] == true);
            let label = active
                .map(|node| str_field(node, "name"))
                .filter(|name| !name.is_empty())
                .unwrap_or("No active node");
            self.data_row(ui, theme, "Active node", label, false);
            self.data_row(
                ui,
                theme,
                "Chain height",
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
            ui.add_space(12.);
            if action(ui, theme, "Network details", None, false, vec2(126., 36.)).clicked() {
                self.page = Page::Network;
            }
        });
    }

    fn data_row(&self, ui: &mut Ui, theme: Theme, title: &str, value: &str, _numeric: bool) {
        ui.horizontal(|ui| {
            ui.style_mut().spacing.interact_size.y = 23.;
            ui.label(RichText::new(title).color(theme.quiet).size(13.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = RichText::new(value).color(theme.ink).size(13.);
                ui.label(label);
            });
        });
    }

    fn overview(&mut self, ui: &mut Ui, theme: Theme) {
        if ui.available_width() > 808. {
            let width = ui.available_width();
            let gap = 20.;
            let main_width = (width - gap) * 0.66;
            let (area, _) = ui.allocate_exact_size(vec2(width, 365.), egui::Sense::hover());
            let left = Rect::from_min_size(area.min, vec2(main_width, area.height()));
            let right =
                Rect::from_min_max(pos2(area.left() + main_width + gap, area.top()), area.max);
            let mut main = ui.new_child(
                UiBuilder::new()
                    .id_salt("balance column")
                    .max_rect(left)
                    .layout(Layout::top_down(Align::Min)),
            );
            main.set_width(left.width());
            self.balance(&mut main, theme);
            self.payment_actions(&mut main, theme);
            let mut side = ui.new_child(
                UiBuilder::new()
                    .id_salt("connection column")
                    .max_rect(right)
                    .layout(Layout::top_down(Align::Min)),
            );
            side.set_width(right.width());
            self.connection(&mut side, theme);
        } else {
            self.balance(ui, theme);
            self.payment_actions(ui, theme);
            ui.add_space(15.);
            self.connection(ui, theme);
        }
        ui.add_space(22.);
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
                        .hint_text("Search transaction ID or address")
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
                                || ["txid", "counterparty", "address"].iter().any(|field| {
                                    str_field(row, field).to_ascii_lowercase().contains(&query)
                                }))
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
                    &["Date", "Type", "Counterparty", "Amount", "Status"],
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
                let kind = if row["coinbase"] == true {
                    "Mining reward"
                } else if incoming {
                    "Received CRN"
                } else {
                    "Sent CRN"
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
                let counterparty = row["counterparty"].as_str().unwrap_or("—");
                let top = ui.next_widget_position().y;
                if wide {
                    self.table_cells(
                        ui,
                        theme,
                        &[&date, kind, counterparty, &amount, status],
                        width,
                        Some(incoming),
                    );
                } else {
                    ui.horizontal(|ui| {
                        self.direction_icon(ui, theme, incoming);
                        ui.vertical(|ui| {
                            ui.label(heading(kind, 14., theme.ink));
                            ui.label(RichText::new(date).color(theme.quiet).size(12.));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.vertical(|ui| {
                                ui.label(heading(&amount, 13., theme.ink));
                                style::signal(
                                    ui,
                                    theme,
                                    status,
                                    if status == "Pending" {
                                        theme.amber
                                    } else {
                                        theme.green
                                    },
                                    12.,
                                );
                            });
                        });
                    });
                }
                let id = str_field(row, "txid");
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
                        self.nav_to(Page::Transaction);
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

    fn direction_icon(&self, ui: &mut Ui, theme: Theme, incoming: bool) {
        let (r, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
        ui.painter()
            .rect_filled(r, 7, if incoming { theme.selected } else { theme.fill });
        icon(
            ui.painter(),
            r.center(),
            16.,
            if incoming { Icon::Receive } else { Icon::Send },
            if incoming { theme.teal } else { theme.quiet },
        );
    }

    fn table_cells(
        &self,
        ui: &mut Ui,
        theme: Theme,
        cells: &[&str; 5],
        width: f32,
        dir: Option<bool>,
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
                        && let Some(incoming) = dir
                    {
                        self.direction_icon(ui, theme, incoming);
                    }
                    if dir.is_some() && i == 4 {
                        style::signal(
                            ui,
                            theme,
                            text,
                            if *text == "Pending" {
                                theme.amber
                            } else {
                                theme.green
                            },
                            13.,
                        );
                        continue;
                    }
                    let color = if dir.is_none() {
                        theme.quiet
                    } else {
                        theme.ink
                    };
                    let text = RichText::new(*text).color(color).size(if dir.is_some() {
                        13.
                    } else {
                        12.
                    });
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
                ui.label(
                    RichText::new(format!("{} CRN", self.money(&self.reviewed, "amount")))
                        .size(37.)
                        .color(theme.ink),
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
                if action(
                    ui,
                    theme,
                    "Edit details",
                    Some(Icon::Back),
                    false,
                    vec2(118., 44.),
                )
                .clicked()
                {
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

    fn lock_view(&mut self, ui: &mut Ui, theme: Theme) {
        ui.vertical_centered(|ui| {
            ui.add_space(((ui.ctx().content_rect().height() - 558.) * 0.5).clamp(8., 148.));
            let width = ui.available_width().clamp(244., 418.);
            ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_min_width(width);
                card(ui, theme, 24, |ui| {
                    ui.vertical_centered(|ui| {
                        let brand_width = 44.
                            + ui.spacing().item_spacing.x
                            + ui.painter()
                                .layout_no_wrap(
                                    "CAIRN".into(),
                                    FontId::new(21., egui::FontFamily::Name("heading".into())),
                                    theme.ink,
                                )
                                .size()
                                .x;
                        ui.allocate_ui_with_layout(
                            vec2(brand_width, 36.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                self.brand(ui, theme, false);
                            },
                        );
                        let animation = self.motion.as_ref().map(|(started, opening, _)| {
                            ((started.elapsed().as_secs_f32() / 0.78).min(1.), *opening)
                        });
                        #[cfg(feature = "visual-fixtures")]
                        let animation = self
                            .fixture
                            .as_ref()
                            .and_then(|fixture| fixture.lock_phase)
                            .or(animation);
                        style::lock_emoji(ui, theme, &self.lock_sprites, animation);
                        ui.label(heading("Unlock wallet", 26., theme.ink));
                        ui.label(
                            RichText::new(str_field(&self.profile, "name"))
                                .color(theme.quiet)
                                .size(14.),
                        );
                        style::signal(
                            ui,
                            theme,
                            network_name(&self.network),
                            if self.network == "mainnet" {
                                theme.quiet
                            } else {
                                theme.amber
                            },
                            12.,
                        );
                        ui.add_space(9.);
                        let submitted = self.lock_password(ui, theme);
                        if !self.error.is_empty() {
                            style::signal(ui, theme, public_error(&self.error), theme.red, 13.);
                        }
                        ui.add_space(3.);
                        let verifying = self.busy == Some("unlock") || animation.is_some();
                        let label = if animation.is_some_and(|(_, opening)| !opening) {
                            "Locking…"
                        } else if verifying {
                            "Unlocking…"
                        } else {
                            "Unlock"
                        };
                        if ui
                            .add_enabled_ui(!verifying, |ui| {
                                action(
                                    ui,
                                    theme,
                                    label,
                                    None,
                                    true,
                                    vec2(ui.available_width(), 44.),
                                )
                            })
                            .inner
                            .clicked()
                            || (submitted && !verifying)
                        {
                            self.authorize("unlock", json!({"op":"unlock"}));
                        }
                        if action(ui, theme, "Switch wallet", None, false, vec2(106., 44.))
                            .clicked()
                        {
                            self.page = Page::Wallets;
                        }
                    });
                });
            });
        });
    }

    fn lock_password(&mut self, ui: &mut Ui, theme: Theme) -> bool {
        ui.label(heading("Wallet password", 13., theme.ink));
        let (bounds, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 44.), egui::Sense::hover());
        let input_box = bounds.shrink2(vec2(43., 0.));
        let mut input = ui.new_child(
            UiBuilder::new()
                .id_salt("centered password")
                .max_rect(input_box)
                .layout(Layout::top_down(Align::Center)),
        );
        let background = ui.painter().add(egui::Shape::Noop);
        let field = input.add_sized(
            input_box.size(),
            egui::TextEdit::singleline(&mut self.password)
                .password(!self.reveal)
                .hint_text("Enter your password")
                .align(egui::Align2::CENTER_CENTER)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO),
        );
        ui.painter()
            .set(background, egui::Shape::rect_filled(bounds, 8, theme.paper));
        ui.painter().rect_stroke(
            bounds,
            8,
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
        ui.label(heading("Wallet password", 13., theme.ink));
        ui.horizontal(|ui| {
            let field = ui.add_sized(
                vec2((ui.available_width() - 49.).max(90.), 42.),
                egui::TextEdit::singleline(&mut self.password)
                    .password(!self.reveal)
                    .hint_text("Enter your password"),
            );
            if self
                .toolbar_icon(
                    ui,
                    theme,
                    if self.reveal { Icon::EyeOff } else { Icon::Eye },
                    "Show or hide password",
                )
                .clicked()
            {
                self.reveal = !self.reveal;
            }
            field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
        })
        .inner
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
        if let Some((stamp, text)) = self.forms.feedback
            && stamp.elapsed() < Duration::from_secs(4)
        {
            style::signal(ui, theme, text, theme.green, 13.);
        }
        if self.locked()
            && !matches!(
                self.page,
                Page::Wallets | Page::Network | Page::Settings | Page::Scan
            )
        {
            self.lock_view(ui, theme);
            return;
        }
        if self.profile["hasWallet"] != true
            && !matches!(self.page, Page::Network | Page::Settings | Page::Scan)
        {
            self.setup(ui, theme);
            return;
        }
        match self.page {
            Page::Overview => self.overview(ui, theme),
            Page::Activity => self.history(ui, theme, false),
            Page::Review => self.review(ui, theme),
            Page::Network => self.nodes(ui, theme),
            Page::Wallets => self.wallet_management(ui, theme),
            Page::Settings => self.settings(ui, theme),
            Page::Inbox => self.inbox(ui, theme),
            Page::Details => self.send_details(ui, theme),
            Page::Authorize => self.confirm_send(ui, theme),
            Page::Result => self.result(ui, theme),
            Page::Receive => self.receive(ui, theme),
            Page::Scan => self.scanning(ui, theme),
            Page::Transaction => self.transaction(ui, theme),
        }
    }
}

impl eframe::App for Wallet {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process(&ctx);
        let theme = Theme::new(match self.appearance.as_str() {
            "dark" => true,
            "light" => false,
            _ => ctx.system_theme() == Some(egui::Theme::Dark),
        });
        theme.apply(ui);
        ui.painter().rect_filled(ui.max_rect(), 0, theme.canvas);
        let compact = ui.available_width() < 1120.;
        let compact_header = ui.available_width() < 760.;
        if !self.locked() && !self.profile.is_null() {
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
                .exact_size(65.)
                .frame(
                    egui::Frame::new()
                        .fill(theme.paper)
                        .stroke(Stroke::new(1., theme.line))
                        .inner_margin(Margin::symmetric(if compact { 16 } else { 28 }, 10)),
                )
                .show(ui, |ui| self.header(ui, theme, compact_header));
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
                                        if compact { 14 } else { 30 },
                                        25,
                                    ))
                                    .show(ui, |ui| self.content(ui, theme));
                            },
                        );
                    });
                });
        });
        #[cfg(feature = "visual-fixtures")]
        self.capture(&ctx);
    }
}

fn public_error(code: &str) -> &str {
    match code {
        "wallet-authentication-failed" => "That password didn’t unlock this wallet.",
        "password-length-12-to-1024" => "Use a password between 12 and 1,024 bytes.",
        "wallet-file-missing" => "Select the wallet’s encrypted file or restore a backup.",
        "phone-connect" | "rpc-timeout" => {
            "The node didn’t answer. Check the address and try again."
        }
        "wallet-input-limit" => {
            "This payment needs more inputs than one transaction permits. Try a smaller amount."
        }
        "insufficient-funds" => "The available outputs cannot cover the amount and fee.",
        "amount-precision" | "amount-range" => {
            "Enter a positive amount with at most eight decimal places."
        }
        "address-network" | "phone-invitation-network" | "node-network" => {
            "Choose the network that matches the address or node."
        }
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

#[cfg(feature = "visual-fixtures")]
impl Wallet {
    fn fixture(ctx: &egui::Context, view: &str, theme: &str, output: PathBuf) -> Self {
        use cairn_rust::{consensus::Network, wallet};
        let mut app = Self::new(ctx, PathBuf::new());
        app.appearance = theme.into();
        let network = Network::named("testnet").unwrap();
        let address = wallet::address(network, [21; 32]).unwrap();
        let name = "Harbor Reserve and Long-term Savings";
        let lock_phase = match view {
            "key-rising" => Some((0.19, true)),
            "unlocking" => Some((0.68, true)),
            "locking" => Some((0.68, false)),
            _ => None,
        };
        app.profile = json!({"hasWallet":true,"locked":view=="locked"||lock_phase.is_some(),"name":name,"address":address,"nodes":[{"active":true,"name":"Harbor Test Node"}]});
        app.balance = json!({"spendable":"42507318649275","confirmed":"42791818649275","unconfirmed":"286501000000","reserved":"75000000000"});
        app.node = json!({"state":"behind","chain":{"height":1248460},"lastContact":cairn_rust::now()-180});
        app.contact = Some(cairn_rust::now() - 180);
        app.activity = json!({"entries":[
            {"time":1795342080u64,"net":"185000000000","counterparty":"tcrn1…f083","status":"pending","confirmations":0},
            {"time":1795332900u64,"net":"-64725100365","counterparty":"tcrn1…c189","confirmations":26},
            {"time":1795220100u64,"net":"1500000000000","counterparty":"tcrn1…a285","confirmations":58}
        ]});
        app.reviewed = json!({"amount":"64725100365","fee":"1000","total":"64725101365","address":wallet::address(network,[94;32]).unwrap()});
        app.page = if view == "review" {
            Page::Review
        } else {
            Page::Overview
        };
        app.fixture = Some(Fixture {
            path: output,
            requested: false,
            lock_phase,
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

fn main() -> eframe::Result<()> {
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
                .with_inner_size([1440., 900.])
                .with_min_inner_size([420., 580.]),
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Wallet::live(&cc.egui_ctx, root)))),
    )
}
