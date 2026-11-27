use super::*;
use std::path::Path;

pub(super) struct NodeRename {
    id: String,
    network: String,
    name: String,
    focus: bool,
}

#[derive(Default)]
pub(super) struct Forms {
    wallet_mode: Option<Setup>,
    wallet_file: Option<PathBuf>,
    wallet_name: String,
    pub(super) recipient: String,
    pub(super) amount: String,
    pub(super) outgoing: Value,
    pub(super) detail: Value,
    pub(super) direction: usize,
    pub(super) search: String,
    sensitive: Option<(String, String, bool)>,
    pub(super) detail_open: bool,
    pub(super) add_wallet: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Create,
    Restore,
    Open,
}

impl Forms {
    pub(super) fn reset_setup(&mut self) {
        self.wallet_mode = None;
        self.wallet_file = None;
        self.wallet_name.clear();
    }
    pub(super) fn clear_private(&mut self) {
        self.recipient.zeroize();
        self.amount.zeroize();
        self.outgoing = Value::Null;
        self.detail = Value::Null;
        self.detail_open = false;
        self.search.zeroize();
        self.sensitive = None;
    }
}

impl Wallet {
    pub(super) fn transaction(&mut self, ui: &mut Ui, t: Theme) {
        let row = self.forms.detail.clone();
        Self::limited(ui, 760., |ui| {
            ui.label(heading("Transaction details", 21., t.ink));
            card(ui, t, 24, |ui| {
                let n = row["confirmations"].as_u64().unwrap_or_default();
                ui.label(heading(
                    if n == 0 {
                        "Awaiting confirmation"
                    } else {
                        "Confirmed"
                    },
                    18.,
                    if n == 0 { t.amber } else { t.green },
                ));
                ui.label(
                    RichText::new(format!("{} CRN", self.money(&row, "net")))
                        .size(34.)
                        .color(t.ink),
                );
                ui.separator();
                self.data_row(ui, t, "Wallet", str_field(&self.profile, "name"), false);
                self.data_row(ui, t, "Network", network_name(&self.network), false);
                self.data_row(ui, t, "Confirmations", &n.to_string(), true);
                if let Some(when) = date(row["time"].as_u64(), true) {
                    self.data_row(ui, t, "Recorded at", &format!("{when} UTC"), false);
                }
                if row["fee"].is_string() {
                    self.data_row(
                        ui,
                        t,
                        "Network fee",
                        &format!("{} CRN", self.money(&row, "fee")),
                        true,
                    );
                }
                ui.label(heading("Transaction ID", 13., t.quiet));
                let id = str_field(&row, "txid");
                ui.add(
                    egui::Label::new(RichText::new(id).monospace())
                        .wrap()
                        .selectable(true),
                );
                if action(ui, t, "Copy ID", Some(Icon::Copy), false, vec2(105., 39.)).clicked() {
                    ui.ctx().copy_text(id.to_owned());
                    self.feedback("Transaction ID copied");
                }
            });
        });
    }
    pub(super) fn switch(&mut self, network: String) {
        if network == self.network || self.busy.is_some() {
            return;
        }
        self.cancel_mining();
        self.saved_nodes = Value::Null;
        self.generation = self.generation.wrapping_add(1);
        self.clear_private();
        self.profile = Value::Null;
        self.node = Value::Null;
        self.auth = None;
        self.refresh_pending = false;
        self.forms.reset_setup();
        self.forms.add_wallet = false;
        self.network = network;
        self.send("open", Command::Open(self.network.clone()));
    }

    pub(super) fn nav_to(&mut self, page: Page) {
        if self.page != page {
            self.error.clear();
            self.password.zeroize();
            self.reveal = false;
            self.forms.sensitive = None;
            self.focus_password = false;
        }
        self.page = page;
        if page == Page::Network && self.node.is_null() {
            self.next_refresh = Instant::now();
        }
    }

    pub(super) fn apply_route_reply(&mut self, kind: &str, value: Value) {
        match kind {
            "prepare" => {
                if value["funding"].is_object() {
                    self.fail(if value["funding"]["singlePayment"].is_string() {
                        "wallet-input-limit"
                    } else {
                        "insufficient-funds"
                    });
                    return;
                }
                self.reviewed = value;
                self.page = Page::Review;
            }
            "send" => {
                self.reviewed = Value::Null;
                self.forms.outgoing = value;
                self.page = Page::Result;
                self.next_refresh = Instant::now();
            }
            "payment-status" => {
                let state = str_field(&value, "state");
                self.forms.outgoing["state"] = json!(state);
                if matches!(state, "mempool" | "confirmed" | "confirmed-pruned") {
                    self.forms.outgoing["uncertain"] = json!(false);
                    self.profile["uncertain"] = Value::Null;
                }
            }
            "rebroadcast" => {
                self.forms.outgoing["uncertain"] = json!(false);
                self.forms.outgoing["state"] = json!("mempool");
                self.profile["uncertain"] = Value::Null;
            }
            "configure-local-node" => match serde_json::from_value::<NodeOptions>(value) {
                Ok(form) => self.node_options = Some(form.for_restart()),
                Err(_) => self.fail("node-launch-settings"),
            },
            "save-local-profile" | "start-local-node" | "shutdown-local-node" => {
                self.saved_nodes = value;
                if kind != "save-local-profile" {
                    self.next_refresh = Instant::now();
                    self.refresh_node = true;
                }
                if kind == "start-local-node" {
                    self.node_options = None;
                }
                self.feedback(match kind {
                    "save-local-profile" => "Local profile saved",
                    "start-local-node" => "Node started",
                    _ => "Node stopped and database closed",
                });
            }
            "inspect-local-node" => self.node_detail = Some(value),
            "rename-local-node" => {
                if value["network"] == self.network
                    && let Some(nodes) = self.profile["nodes"].as_array_mut()
                    && let Some(node) = nodes.iter_mut().find(|row| row["id"] == value["id"])
                {
                    node["name"] = value["name"].clone();
                }
                self.saved_nodes = value["savedCatalog"].clone();
                self.node_rename = None;
                self.feedback("Node renamed");
            }
            "use-node" | "remove-node" => {
                let network = str_field(&value, "network");
                let switched = !network.is_empty() && network != self.network;
                if switched {
                    self.clear_private();
                    self.network = network.into();
                    self.auth = None;
                }
                let next = value["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["active"] == true);
                if switched
                    || self.active_node().and_then(|row| row["id"].as_str())
                        != next.and_then(|row| row["id"].as_str())
                {
                    self.cancel_mining();
                    self.forms.clear_private();
                    self.reviewed = Value::Null;
                    self.balance = Value::Null;
                    self.activity = Value::Null;
                    self.contact = None;
                    self.node = Value::Null;
                }
                if let Some(catalog) = value.get("savedCatalog") {
                    self.saved_nodes = catalog.clone();
                }
                self.profile = value;
                self.next_refresh = Instant::now();
                self.refresh_node = true;
                self.feedback(if kind == "use-node" {
                    "Node selected"
                } else {
                    "Node removed"
                });
            }
            "backup" => {
                self.forms.sensitive = None;
                self.feedback("Encrypted backup saved");
            }
            "rename-wallet" | "rename-node" => {
                self.profile = value;
                self.feedback("Name saved");
            }
            "history" => self.activity = value,
            _ => {}
        }
    }

    pub(super) fn edit(
        ui: &mut Ui,
        t: Theme,
        label: &str,
        placeholder: &str,
        text: &mut String,
        multi: bool,
    ) -> egui::Response {
        ui.label(heading(label, 13., t.ink));
        if multi {
            ui.add(
                egui::TextEdit::multiline(text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .hint_text(placeholder)
                    .align(egui::Align2::CENTER_CENTER)
                    .font(FontId::monospace(13.)),
            )
        } else {
            ui.add_sized(
                vec2(ui.available_width(), 39.),
                egui::TextEdit::singleline(text)
                    .hint_text(placeholder)
                    .align(egui::Align2::CENTER_CENTER),
            )
        }
    }

    pub(super) fn limited(ui: &mut Ui, width: f32, body: impl FnOnce(&mut Ui)) {
        let width = ui.available_width().min(width);
        ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            body(ui);
        });
    }

    pub(super) fn setup(&mut self, ui: &mut Ui, t: Theme) {
        ui.label(heading("Set up your wallet", 28., t.ink));
        ui.label(RichText::new(network_name(&self.network)).color(t.teal));
        Self::limited(ui, 690., |ui| {
            if let Some(mode) = self.forms.wallet_mode {
                card(ui, t, 24, |ui| {
                    ui.label(heading(
                        match mode {
                            Setup::Create => "Create wallet",
                            Setup::Restore => "Restore wallet",
                            Setup::Open => "Open existing wallet",
                        },
                        20.,
                        t.ink,
                    ));
                    Self::edit(
                        ui,
                        t,
                        "Wallet name",
                        "e.g. Personal savings",
                        &mut self.forms.wallet_name,
                        false,
                    );
                    if mode != Setup::Create {
                        ui.label(
                            RichText::new(
                                "Choose an encrypted Cairn wallet file for this network.",
                            )
                            .color(t.quiet),
                        );
                        if action(
                            ui,
                            t,
                            "Choose wallet file",
                            Some(Icon::Wallet),
                            false,
                            vec2(146., 39.),
                        )
                        .clicked()
                        {
                            self.forms.wallet_file = rfd::FileDialog::new()
                                .add_filter("Cairn wallet", &["wallet"])
                                .pick_file();
                        }
                        if let Some(file) = &self.forms.wallet_file {
                            ui.label(file.file_name().unwrap_or_default().to_string_lossy());
                        }
                    }
                    let enter = self.secret_field(ui, t);
                    if mode == Setup::Create {
                        ui.label(
                            RichText::new(
                                "Use 12–1,024 bytes. The password protects your encrypted backup.",
                            )
                            .color(t.quiet),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        if (action(ui, t, "Continue", None, true, vec2(107., 42.)).clicked()
                            || enter)
                            && self.busy.is_none()
                        {
                            let name = self.forms.wallet_name.trim().to_owned();
                            if mode == Setup::Create {
                                self.authorize(
                                    "create-wallet",
                                    json!({"op":"create-wallet","name":name}),
                                );
                            } else if let Some(file) = self.forms.wallet_file.clone() {
                                let secret = Zeroizing::new(self.password.as_bytes().to_vec());
                                self.password.zeroize();
                                self.reveal = false;
                                if mode == Setup::Restore {
                                    self.send(
                                        "restore-wallet",
                                        Command::Restore(name, file, secret),
                                    );
                                } else {
                                    self.send("open-file", Command::Existing(name, file, secret));
                                }
                            } else {
                                self.fail("choose-wallet-file");
                            }
                        }
                        if action(ui, t, "Back to wallets", None, false, vec2(84., 42.)).clicked() {
                            self.password.zeroize();
                            self.reveal = false;
                            self.forms.wallet_mode = None;
                            self.forms.wallet_file = None;
                            self.error.clear();
                        }
                    });
                });
            } else {
                for (mode, label, detail, glyph) in [
                    (
                        Setup::Create,
                        "Create wallet",
                        "Start a new encrypted CRN wallet.",
                        Icon::Plus,
                    ),
                    (
                        Setup::Restore,
                        "Restore wallet",
                        "Recover access from an encrypted Cairn backup.",
                        Icon::Wallet,
                    ),
                    (
                        Setup::Open,
                        "Open existing wallet",
                        "Open and register an existing wallet file.",
                        Icon::Folder,
                    ),
                ] {
                    card(ui, t, 18, |ui| {
                        if action(
                            ui,
                            t,
                            label,
                            Some(glyph),
                            mode == Setup::Create,
                            vec2(162., 39.),
                        )
                        .clicked()
                        {
                            self.forms.wallet_mode = Some(mode);
                            self.forms.wallet_name.clear();
                            self.forms.wallet_file = None;
                        }
                        ui.label(RichText::new(detail).color(t.quiet));
                    });
                }
                if action(
                    ui,
                    t,
                    "Configure a node",
                    Some(Icon::Network),
                    false,
                    vec2(144., 40.),
                )
                .clicked()
                {
                    self.nav_to(Page::Network);
                }
            }
        });
    }

    pub(super) fn wallet_management(&mut self, ui: &mut Ui, t: Theme) {
        let options = self.profile["wallets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for row in options
            .iter()
            .filter(|r| r["active"] == true)
            .chain(options.iter().filter(|r| r["active"] != true))
        {
            card(ui, t, 18, |ui| {
                ui.label(heading(str_field(row, "name"), 18., t.ink));
                let id = str_field(row, "id");
                ui.label(
                    RichText::new(if row["active"] == true {
                        if self.locked() {
                            "Encrypted · Selected · Locked"
                        } else {
                            "Encrypted · Selected"
                        }
                    } else {
                        "Encrypted · Locked"
                    })
                    .color(t.quiet),
                );
                ui.horizontal_wrapped(|ui| {
                    if (row["active"] != true || self.locked())
                        && action(
                            ui,
                            t,
                            if row["active"] == true {
                                "Unlock wallet"
                            } else {
                                "Switch to wallet"
                            },
                            Some(Icon::Wallet),
                            false,
                            vec2(105., 39.),
                        )
                        .clicked()
                    {
                        self.select_saved_wallet(id);
                    }
                    if row["active"] == true && !self.locked() {
                        if action(ui, t, "Back up", None, false, vec2(87., 39.)).clicked() {
                            self.begin_wallet_dialog(id, str_field(row, "name"), false);
                        }
                        if action(ui, t, "Lock", Some(Icon::Lock), false, vec2(78., 39.)).clicked()
                        {
                            self.open_auth(AuthDialog::Lock);
                        }
                    }
                    if action(ui, t, "Remove from list", None, false, vec2(126., 39.)).clicked() {
                        self.begin_wallet_dialog(id, str_field(row, "name"), true);
                    }
                });
            });
        }
        if action(ui, t, "Add wallet", Some(Icon::Plus), true, vec2(132., 40.)).clicked() {
            self.forms.reset_setup();
            self.forms.add_wallet = true;
        }
    }

    pub(super) fn begin_wallet_dialog(&mut self, id: &str, name: &str, remove: bool) {
        self.password.zeroize();
        self.reveal = false;
        self.error.clear();
        self.focus_password = true;
        self.forms.sensitive = Some((id.into(), name.into(), remove));
    }

    pub(super) fn wallet_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some((id, name, remove)) = self.forms.sensitive.clone() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("wallet authorization")).frame(
            egui::Frame::new()
                .fill(t.paper)
                .stroke(Stroke::new(1., t.line))
                .corner_radius(style::CARD_RADIUS)
                .inner_margin(24),
        );
        let mut cancel = false;
        let response = modal.show(ctx, |ui| {
            t.apply(ui);
            ui.set_width((ctx.content_rect().width() - 80.).clamp(220., 360.));
            ui.vertical_centered(|ui| {
                let title = if remove { format!("Remove {name}?") } else { format!("Back up {name}") };
                ui.label(heading(title, 20., if remove {t.red} else {t.ink}));
                ui.label(RichText::new(if remove {
                    "The encrypted file stays on this device. Use Open existing wallet to add it again."
                } else {
                    "You will need this password to restore the encrypted backup."
                }).color(t.quiet));
                ui.add_space(4.);
                let enter = self.password_field(ui, t, true);
                let label = if remove { "Remove wallet" } else { "Choose backup destination" };
                let enabled = self.busy.is_none() && !self.password.is_empty();
                let submit = ui.add_enabled_ui(enabled, |ui| {
                    action(ui, t, label, None, !remove, vec2(ui.available_width(), 44.))
                }).inner.clicked();
                if enabled && (submit || enter) {
                    if remove {
                        self.authorize("remove-wallet", json!({"op":"remove-wallet","id":id}));
                    } else if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("cairn-backup.wallet")
                        .save_file()
                    {
                        let secret = Zeroizing::new(self.password.as_bytes().to_vec());
                        self.password.zeroize();
                        self.reveal = false;
                        self.send("backup", Command::Backup(path, secret));
                    }
                }
                cancel = action(ui, t, "Cancel", None, false, vec2(85., 38.)).clicked();
            });
        });
        if (cancel || response.should_close())
            && !matches!(self.busy, Some("backup" | "remove-wallet"))
        {
            self.forms.sensitive = None;
            self.password.zeroize();
            self.reveal = false;
            self.focus_password = false;
            self.error.clear();
        }
    }

    pub(super) fn nodes(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 1020., |ui| {
            style::headline(ui, t, "Node connections");
            style::panel(ui, t, t.paper, 18, |ui| {
                ui.label(heading("Wallet connection", 18., t.ink));
                let (label, tone) = self.connection_indicator(t);
                style::signal(ui, t, label, tone, 13.);
                ui.add(egui::Separator::default().spacing(13.));
                self.connection_details(ui, t);
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    if self.active_node().is_some()
                        && action(ui, t, "Reconnect", None, false, vec2(104., 36.)).clicked()
                    {
                        self.call("reconnect", json!({"op":"reconnect"}));
                    }
                });
            });
            ui.add_space(12.);
            if self.node["state"] == "connected" && self.node["chain"]["connections"] == 0 {
                style::signal(
                    ui,
                    t,
                    "Node running with no peers. To sync, configure a reachable peer on this network.",
                    t.amber,
                    13.,
                );
            }
            card(ui, t, 16, |ui| {
                ui.label(heading("Saved nodes", 18., t.ink));
                let controls = |ui: &mut Ui| {
                    if action(
                        ui,
                        t,
                        "Create node",
                        Some(Icon::Plus),
                        true,
                        vec2(128., 38.),
                    )
                    .clicked()
                    {
                        self.node_options = Some(NodeOptions::new(&self.root, &self.network));
                    }
                    if ui
                        .add_enabled_ui(self.busy.is_none(), |ui| {
                            action(
                                ui,
                                t,
                                "Choose local profile",
                                Some(Icon::Folder),
                                false,
                                vec2(170., 38.),
                            )
                        })
                        .inner
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        let name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .filter(|name| {
                                name.chars().count() <= 48 && !name.chars().any(char::is_control)
                            })
                            .unwrap_or("Local node");
                        self.send(
                            "save-local-profile",
                            Command::SaveLocalProfile(name.into(), path),
                        );
                    }
                };
                if ui.available_width() < 322. {
                    ui.vertical(controls);
                } else {
                    ui.horizontal_wrapped(controls);
                }
            });
            if let Some(unavailable) = self.saved_nodes["unavailable"].as_array()
                && !unavailable.is_empty()
            {
                let names = unavailable
                    .iter()
                    .filter_map(Value::as_str)
                    .map(network_name)
                    .collect::<Vec<_>>();
                style::signal(
                    ui,
                    t,
                    &format!("Couldn’t read saved profiles for {}.", names.join(", ")),
                    t.amber,
                    13.,
                );
            }
            const PAGE_SIZE: usize = 12;
            let entries = self.saved_nodes["nodes"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            let pages = entries.len().div_ceil(PAGE_SIZE);
            self.node_page = self.node_page.min(pages.saturating_sub(1));
            let nodes = entries
                .iter()
                .skip(self.node_page * PAGE_SIZE)
                .take(PAGE_SIZE)
                .cloned()
                .collect::<Vec<_>>();
            for row in &nodes {
                self.saved_node_card(ui, t, row);
            }
            if pages > 1 {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled_ui(self.node_page > 0, |ui| {
                            action(ui, t, "Previous", None, false, vec2(87., 35.))
                        })
                        .inner
                        .clicked()
                    {
                        self.node_page -= 1;
                    }
                    ui.label(format!("Page {} of {pages}", self.node_page + 1));
                    if ui
                        .add_enabled_ui(self.node_page + 1 < pages, |ui| {
                            action(ui, t, "Next", None, false, vec2(76., 35.))
                        })
                        .inner
                        .clicked()
                    {
                        self.node_page += 1;
                    }
                });
            }
        });
    }

    fn saved_node_card(&mut self, ui: &mut Ui, t: Theme, row: &Value) {
        let id = str_field(row, "id");
        let name = str_field(row, "name");
        let network = str_field(row, "network");
        let active = row["active"] == true;
        let state = str_field(row, "state");
        let (status, hue, glyph) = self.node_style(t, state, active);
        let available = self.busy.is_none();
        let mut frame = egui::Frame::new()
            .fill(t.paper)
            .stroke(Stroke::new(1., t.line))
            .corner_radius(style::CARD_RADIUS)
            .inner_margin(15)
            .begin(ui);
        let focused = {
            let ui = &mut frame.content_ui;
            ui.set_min_width(ui.available_width());
            let summary = ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let (slot, _) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::hover());
                    icon(ui.painter(), slot.center(), 21., glyph, hue);
                    ui.label(heading(name, 17., t.ink));
                    ui.label(heading(network_name(network), 12., t.quiet));
                    if active {
                        ui.label(heading("Selected", 12., t.teal));
                    }
                });
                style::signal(ui, t, status, hue, 13.);
                if let Some(bytes) = row["bytes"].as_u64() {
                    ui.label(
                        RichText::new(format!("Database · {} KiB", bytes / 1024)).color(t.quiet),
                    );
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(str_field(row, "folder"))
                            .monospace()
                            .small()
                            .color(t.quiet),
                    )
                    .truncate(),
                );
            });
            let hit = ui.interact(
                summary.response.rect,
                ui.scope_id().with(("saved-node", network, id)),
                egui::Sense::click(),
            );
            let hint = format!("Details for {name}");
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, available, &hint));
            let focused = available && hit.has_focus();
            if available && hit.on_hover_text(&hint).clicked() {
                self.send(
                    "inspect-local-node",
                    Command::InspectNode(id.into(), network.into()),
                );
            }
            ui.add_enabled_ui(available, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if state == "running" {
                        if !active {
                            let hint = format!(
                                "Connect the {} wallet to this node",
                                network_name(network)
                            );
                            if action(ui, t, "Use this node", None, true, vec2(104., 35.))
                                .on_hover_text(hint)
                                .clicked()
                            {
                                self.send("use-node", Command::UseNode(id.into(), network.into()));
                            }
                        }
                        if action(
                            ui,
                            t,
                            "Pair my phone",
                            Some(Icon::Scan),
                            false,
                            vec2(132., 35.),
                        )
                        .clicked()
                        {
                            self.begin_pairing(id, network);
                        }
                        if action(ui, t, "Stop", None, false, vec2(70., 35.)).clicked() {
                            self.operator_dialog = Some(OperatorDialog {
                                id: id.into(),
                                network: network.into(),
                                name: name.into(),
                                remove: false,
                            });
                        }
                    } else if state == "stopped"
                        && action(
                            ui,
                            t,
                            "Configure and start",
                            Some(Icon::Network),
                            true,
                            vec2(158., 35.),
                        )
                        .clicked()
                    {
                        self.send(
                            "configure-local-node",
                            Command::ConfigureNode(id.into(), name.into(), network.into()),
                        );
                    }
                    if action(ui, t, "Rename", None, false, vec2(80., 35.)).clicked() {
                        self.error.clear();
                        self.node_rename = Some(NodeRename {
                            id: id.into(),
                            network: network.into(),
                            name: name.into(),
                            focus: true,
                        });
                    }
                    if action(ui, t, "Remove", None, false, vec2(80., 35.)).clicked() {
                        self.operator_dialog = Some(OperatorDialog {
                            id: id.into(),
                            network: network.into(),
                            name: name.into(),
                            remove: true,
                        });
                    }
                });
            });
            focused
        };
        let hovered = available
            && ui.rect_contains_pointer(frame.frame.widget_rect(frame.content_ui.min_rect()));
        if hovered || focused {
            frame.frame.fill = if hovered {
                t.hover_fill(t.fill)
            } else {
                t.selected
            };
        }
        frame.end(ui);
    }

    fn node_style(
        &self,
        t: Theme,
        state: &str,
        active: bool,
    ) -> (&'static str, egui::Color32, Icon) {
        match state {
            "running" if active && self.node["state"] == "disconnected" => {
                ("Node unreachable", t.red, Icon::NetworkOff)
            }
            "running" => ("Running", t.green, Icon::Network),
            "stopped" => ("Stopped", t.red, Icon::NetworkOff),
            "busy" => ("Profile busy", t.amber, Icon::NetworkOff),
            "unknown" => ("Status unavailable", t.amber, Icon::NetworkOff),
            _ => ("Checking status", t.quiet, Icon::NetworkOff),
        }
    }

    pub(super) fn node_rename_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some(rename) = &mut self.node_rename else {
            return;
        };
        let available = self.busy.is_none();
        let dialog = style::dialog(ctx, t, "rename-saved-node", 390., |ui| {
            ui.label(heading("Rename node", 21., t.ink));
            ui.label(RichText::new(network_name(&rename.network)).color(t.quiet));
            let field = ui
                .add_enabled_ui(available, |ui| {
                    Self::edit(ui, t, "Node name", "Enter a name", &mut rename.name, false)
                })
                .inner;
            if available && std::mem::take(&mut rename.focus) {
                field.request_focus();
            }
            if !self.error.is_empty() {
                style::signal(ui, t, public_error(&self.error), t.red, 13.);
            }
            ui.horizontal_wrapped(|ui| {
                let save = ui
                    .add_enabled_ui(available && !rename.name.trim().is_empty(), |ui| {
                        action(ui, t, "Save name", None, true, vec2(103., 36.))
                    })
                    .inner;
                let cancel = ui
                    .add_enabled_ui(available, |ui| {
                        action(ui, t, "Cancel", None, false, vec2(85., 36.))
                    })
                    .inner;
                let enter =
                    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                (
                    save.clicked() || (save.enabled() && enter),
                    cancel.clicked(),
                )
            })
            .inner
        });
        if available && dialog.inner.0 {
            let job = Command::RenameNode(
                rename.id.clone(),
                rename.network.clone(),
                rename.name.clone(),
            );
            self.send("rename-local-node", job);
        } else if available && (dialog.inner.1 || dialog.should_close()) {
            self.error.clear();
            self.node_rename = None;
        }
    }

    pub(super) fn node_detail_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some(detail) = &self.node_detail else {
            return;
        };
        let response = style::dialog(ctx, t, "saved-node-details", 466., |ui| {
            ui.label(heading(str_field(detail, "name"), 21., t.ink));
            let (status, hue, _) = self.node_style(t, str_field(detail, "state"), false);
            style::signal(ui, t, status, hue, 13.);
            self.data_row(
                ui,
                t,
                "Network",
                network_name(str_field(detail, "network")),
                false,
            );
            let chain = &detail["chain"];
            for (label, key) in [
                ("Chain height", "height"),
                ("Connected peers", "connections"),
                ("Queued transactions", "mempool"),
                ("Next block work", "nextBlockWork"),
            ] {
                let number = chain[key].as_u64().map(|n| n.to_string());
                let value = number
                    .as_deref()
                    .or_else(|| chain[key].as_str())
                    .unwrap_or("—");
                self.data_row(ui, t, label, value, true);
            }
            let size = detail["bytes"]
                .as_u64()
                .map(|bytes| format!("{} KiB", bytes / 1024));
            self.data_row(ui, t, "Database size", size.as_deref().unwrap_or("—"), true);
            for (label, field) in [
                ("Last desktop launch peer port", "peer"),
                ("Last desktop launch phone port", "phone"),
            ] {
                if let Some(port) = detail["lastPorts"][field].as_u64() {
                    self.data_row(ui, t, label, &port.to_string(), true);
                }
            }
            ui.label(heading("Data folder", 13., t.ink));
            ui.add(
                egui::Label::new(RichText::new(str_field(detail, "folder")).monospace())
                    .wrap()
                    .selectable(true),
            );
            if let Some(tip) = chain["tip"].as_str() {
                ui.label(heading("Chain tip", 13., t.ink));
                ui.add(
                    egui::Label::new(RichText::new(tip).monospace())
                        .wrap()
                        .selectable(true),
                );
            }
            action(ui, t, "Close", None, false, vec2(94., 36.)).clicked()
        });
        if response.inner || response.should_close() {
            self.node_detail = None;
        }
    }

    pub(super) fn send_details(&mut self, ui: &mut Ui, t: Theme) {
        if self.profile["uncertain"].is_string() {
            if self.forms.outgoing.is_null() {
                self.forms.outgoing = json!({"txid":self.profile["uncertain"],"uncertain":true});
            }
            self.page = Page::Result;
            return;
        }
        Self::limited(ui, 735., |ui| {
            ui.label(
                RichText::new("Send CRN · Step 1 of 3")
                    .color(t.quiet)
                    .size(13.),
            );
            style::headline(ui, t, "Payment details");
            card(ui, t, 22, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        str_field(&self.profile, "name"),
                        network_name(&self.network)
                    ))
                    .color(t.quiet),
                );
                self.data_row(
                    ui,
                    t,
                    "Available balance",
                    &format!("{} CRN", self.money(&self.balance, "spendable")),
                    true,
                );
                Self::edit(
                    ui,
                    t,
                    "Recipient address",
                    "Paste a Cairn address",
                    &mut self.forms.recipient,
                    true,
                );
                Self::edit(
                    ui,
                    t,
                    "Amount in CRN",
                    "0.00",
                    &mut self.forms.amount,
                    false,
                );
                if !self.profile["endpoint"].is_string() {
                    style::signal(
                        ui,
                        t,
                        "Connect a node to review the amount and network fee.",
                        t.amber,
                        13.,
                    );
                    if action(
                        ui,
                        t,
                        "Open Network",
                        Some(Icon::Network),
                        false,
                        vec2(121., 39.),
                    )
                    .clicked()
                    {
                        self.nav_to(Page::Network);
                    }
                } else if action(ui, t, "Review payment", None, true, vec2(157., 44.)).clicked() {
                    self.call("prepare",json!({"op":"prepare","address":self.forms.recipient.trim(),"amount":self.forms.amount.trim()}));
                }
            })
        });
    }

    pub(super) fn confirm_send(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 590., |ui| {
            card(ui, t, 24, |ui| {
                ui.label(heading("Authorize payment", 24., t.ink));
                self.data_row(
                    ui,
                    t,
                    "Total debit",
                    &format!("{} CRN", self.money(&self.reviewed, "total")),
                    true,
                );
                ui.label(
                    RichText::new(
                        "Use your wallet password to sign and submit the reviewed transaction.",
                    )
                    .color(t.quiet),
                );
                let enter = self.secret_field(ui, t);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled_ui(
                            self.busy.is_none() && self.reviewed["approval"].is_string(),
                            |ui| {
                                action(
                                    ui,
                                    t,
                                    "Sign and submit",
                                    Some(Icon::Lock),
                                    true,
                                    vec2(146., 44.),
                                )
                            },
                        )
                        .inner
                        .clicked()
                        || (enter && self.busy.is_none() && self.reviewed["approval"].is_string())
                    {
                        self.authorize(
                            "send",
                            json!({"op":"send","approval":self.reviewed["approval"]}),
                        );
                    }
                    if action(ui, t, "Back to review", None, false, vec2(127., 44.)).clicked() {
                        self.nav_to(Page::Review);
                    }
                });
                if !self.error.is_empty()
                    && self.busy.is_none()
                    && action(ui, t, "Review again", None, false, vec2(112., 35.)).clicked()
                {
                    self.reviewed = Value::Null;
                    self.nav_to(Page::Details);
                }
            })
        });
    }

    pub(super) fn result(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 740., |ui| {
            card(ui, t, 24, |ui| {
                let state = str_field(&self.forms.outgoing, "state").to_owned();
                let uncertain = self.forms.outgoing["uncertain"] == true;
                let title = if uncertain {
                    "Submission status unknown"
                } else if state.starts_with("confirmed") {
                    "Transaction confirmed"
                } else {
                    "Awaiting confirmation"
                };
                ui.label(heading(title, 24., if uncertain { t.amber } else { t.ink }));
                let id = str_field(&self.forms.outgoing, "txid").to_owned();
                ui.label(RichText::new("Transaction ID").color(t.quiet));
                ui.add(
                    egui::Label::new(RichText::new(&id).monospace())
                        .selectable(true)
                        .wrap(),
                );
                if state == "unknown" {
                    style::signal(
                        ui,
                        t,
                        "The current node has no record of this transaction yet.",
                        t.amber,
                        13.,
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if action(ui, t, "Copy ID", Some(Icon::Copy), false, vec2(99., 39.)).clicked() {
                        ui.ctx().copy_text(id.clone());
                        self.feedback("Transaction ID copied");
                    }
                    if action(ui, t, "Check status", None, true, vec2(111., 39.)).clicked() {
                        self.call("payment-status", json!({"op":"payment-status","txid":id}));
                    }
                    if uncertain
                        && state == "unknown"
                        && action(
                            ui,
                            t,
                            "Retry same transaction",
                            None,
                            false,
                            vec2(161., 39.),
                        )
                        .clicked()
                    {
                        self.call("rebroadcast", json!({"op":"rebroadcast","txid":id}));
                    }
                    if !uncertain
                        && action(
                            ui,
                            t,
                            "View activity",
                            Some(Icon::Activity),
                            false,
                            vec2(130., 39.),
                        )
                        .clicked()
                    {
                        self.nav_to(Page::Activity);
                    }
                });
            })
        });
    }

    pub(super) fn receive(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 692., |ui| {
            style::headline(ui, t, "Receive CRN");
            card(ui, t, 24, |ui| {
                let address = str_field(&self.profile, "address").to_owned();
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        str_field(&self.profile, "name"),
                        network_name(&self.network)
                    ))
                    .color(t.quiet),
                );
                if address.is_empty() {
                    ui.label("Unlock the selected wallet to see its receiving address.");
                    return;
                }
                ui.vertical_centered(|ui| {
                    if self.receive_qr.is_none()
                        && let Ok(image) = qr::encode(&address)
                    {
                        self.receive_qr = Some(ui.ctx().load_texture(
                            "wallet receiving address",
                            image,
                            egui::TextureOptions::NEAREST,
                        ));
                    }
                    if let Some(texture) = &self.receive_qr {
                        qr::show(ui, texture);
                    }
                });
                ui.add(
                    egui::Label::new(RichText::new(&address).monospace())
                        .selectable(true)
                        .wrap(),
                );
                ui.horizontal_wrapped(|ui| {
                    if action(
                        ui,
                        t,
                        "Copy address",
                        Some(Icon::Copy),
                        true,
                        vec2(126., 42.),
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(address.clone());
                        self.feedback("Receiving address copied");
                    }
                    if action(ui, t, "Save address", None, false, vec2(112., 42.)).clicked()
                        && let Some(file) = rfd::FileDialog::new()
                            .set_file_name("cairn-address.txt")
                            .save_file()
                    {
                        if cairn_rust::store::write_new(Path::new(&file), address.as_bytes())
                            .is_ok()
                        {
                            self.feedback("Receiving address saved");
                        } else {
                            self.fail("address-file");
                        }
                    }
                });
            })
        });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 710., |ui| {
            style::headline(ui, t, "Preferences");
            card(ui, t, 20, |ui| {
                ui.label(heading("Wallet network", 18., t.ink));
                let mut selected = self.network.as_str();
                ui.add_enabled_ui(self.busy.is_none(), |ui| {
                    egui::ComboBox::from_id_salt("wallet-network")
                        .selected_text(network_name(selected))
                        .show_ui(ui, |ui| {
                            for network in ["mainnet", "testnet", "regtest"] {
                                ui.selectable_value(&mut selected, network, network_name(network));
                            }
                        });
                });
                if selected != self.network {
                    self.switch(selected.into());
                }
            });
            card(ui, t, 20, |ui| {
                ui.label(heading("Appearance", 18., t.ink));
                ui.horizontal_wrapped(|ui| {
                    for (label, value) in
                        [("System", "system"), ("Light", "light"), ("Dark", "dark")]
                    {
                        if action(ui, t, label, None, self.appearance == value, vec2(88., 39.))
                            .clicked()
                        {
                            if cairn_rust::wallet_client::save_appearance(&self.root, value).is_ok()
                            {
                                self.appearance = value.into();
                                self.feedback("Appearance saved");
                            } else {
                                self.fail("appearance-save");
                            }
                        }
                    }
                });
            });
            card(ui, t, 20, |ui| {
                ui.label(heading("Privacy and security", 18., t.ink));
                style::toggle(ui, t, &mut self.hidden, "Hide balances and amounts");
                ui.label(heading("Lock after inactivity", 14., t.ink));
                ui.horizontal_wrapped(|ui| {
                    for minutes in [1, 5, 10, 15, 30, 60] {
                        if action(
                            ui,
                            t,
                            &format!("{minutes} min"),
                            None,
                            self.idle_minutes == minutes,
                            vec2(75., 36.),
                        )
                        .clicked()
                        {
                            if cairn_rust::wallet_client::save_auto_lock_minutes(
                                &self.root, minutes,
                            )
                            .is_ok()
                            {
                                self.idle_minutes = minutes;
                                self.last_input = Instant::now();
                                self.feedback("Auto-lock preference saved");
                            } else {
                                self.fail("auto-lock-save");
                            }
                        }
                    }
                });
            });
            card(ui, t, 20, |ui| {
                ui.label(heading("About CAIRN", 18., t.ink));
                ui.label(format!(
                    "Wallet {} · Rust core 0.3.0",
                    env!("CARGO_PKG_VERSION")
                ));
            });
        });
    }
}
