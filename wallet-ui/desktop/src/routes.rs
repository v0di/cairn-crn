use super::*;

fn network_picker(ui: &mut Ui, id: &str, selected: &mut String) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(network_name(selected))
        .show_ui(ui, |ui| {
            for network in ["mainnet", "testnet", "regtest"] {
                ui.selectable_value(selected, network.into(), network_name(network));
            }
        });
}

use std::path::Path;

#[derive(Clone, Copy)]
enum NodeDetailAction {
    Test,
    Use,
    Pair,
    Configure,
    Rename,
    Stop,
    Remove,
}

pub(super) struct NodeRename {
    id: String,
    network: String,
    name: String,
    focus: bool,
}

pub(super) struct NetworkSetup {
    pub(super) network: String,
    pub(super) node: Option<String>,
    pub(super) wallets: Vec<Value>,
    pub(super) for_local_node: bool,
}

#[derive(Default)]
pub(super) struct Forms {
    wallet_mode: Option<Setup>,
    wallet_file: Option<PathBuf>,
    wallet_name: String,
    pub(super) recipient: String,
    pub(super) additional: Vec<(String, String)>,
    pub(super) amount: String,
    fee_priority: usize,
    fee_rate: String,
    fee_draft: Value,
    pub(super) fee_in_flight: Option<Value>,
    recipient_name: Option<String>,
    fee_refresh: Option<Instant>,
    fee_preview: Value,
    pub(super) outgoing: Value,
    pub(super) detail: Value,
    pub(super) direction: usize,
    pub(super) search: String,
    sensitive: Option<(Value, bool)>,
    rename_wallet: Option<(String, String)>,
    pub(super) detail_open: bool,
    pub(super) add_wallet: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Create,
    Restore,
}

impl Forms {
    pub(super) fn reset_setup(&mut self) {
        self.wallet_mode = None;
        self.wallet_file = None;
        self.wallet_name.clear();
    }
    pub(super) fn clear_private(&mut self) {
        self.recipient.zeroize();
        self.additional.zeroize();
        self.recipient_name = None;
        self.amount.zeroize();
        self.fee_priority = 0;
        self.fee_rate.zeroize();
        self.fee_draft = Value::Null;
        self.fee_in_flight = None;
        self.fee_refresh = None;
        self.fee_preview = Value::Null;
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
                    activity_status(&row),
                    18.,
                    if n == 0 { t.amber } else { t.green },
                ));
                style::amount(ui, self.money(&row, "net"), 34., t.ink, t.quiet);
                ui.separator();
                self.data_row(ui, t, "Wallet", str_field(&self.profile, "name"), false);
                self.data_row(ui, t, "Network", network_name(&self.network), false);
                let height = row["height"]
                    .as_u64()
                    .filter(|h| *h > 0)
                    .map_or_else(|| "Unconfirmed".into(), |h| h.to_string());
                self.data_row(ui, t, "Block height", &height, true);
                self.data_row(ui, t, "Confirmations", &n.to_string(), true);
                if let Some(when) = date(row["time"].as_u64(), true) {
                    self.data_row(ui, t, "Recorded at", &when, false);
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
                if row["coinbase"] != true {
                    ui.label(heading("Sender", 13., t.quiet));
                    let sender = row["sender"].as_str().unwrap_or(
                        if self.busy == Some("transaction-sender") {
                            "Checking…"
                        } else {
                            "Unavailable"
                        },
                    );
                    if sender.len() > 100 {
                        if style::copy_value(ui, t, sender, "Copy sender address") {
                            self.feedback("Sender copied");
                        }
                        if row["net"].as_str().is_some_and(|net| !net.starts_with('-'))
                            && action(
                                ui,
                                t,
                                "Pay this address",
                                Some(Icon::Send),
                                false,
                                vec2(0., 32.),
                            )
                            .clicked()
                        {
                            self.forms.detail_open = false;
                            self.forms.recipient = sender.to_owned();
                            self.forms.recipient_name = None;
                            self.forms.amount.clear();
                            self.nav_to(Page::Details);
                        }
                    } else {
                        ui.label(sender);
                    }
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
                if n == 0
                    && row["local"] == true
                    && action(ui, t, "Check payment", None, false, vec2(0., 39.)).clicked()
                {
                    self.forms.detail_open = false;
                    self.forms.outgoing = json!({"txid":id,"state":"unknown","uncertain":true});
                    self.next_refresh = Instant::now();
                    self.nav_to(Page::Result);
                }
            });
        });
    }
    pub(super) fn switch(&mut self, network: String) {
        if network != self.network {
            self.send(
                "switch-network",
                Command::SwitchNetwork(network, None, None),
            );
        }
    }

    pub(super) fn nav_to(&mut self, page: Page) {
        if self.page != page {
            self.activity_selection = None;
            self.error.clear();
            self.password.zeroize();
            self.reveal = false;
            self.forms.sensitive = None;
            self.focus_password = false;
        }
        self.page = page;
        if self.page_needs_unlock() {
            self.open_auth(AuthDialog::Unlock);
        }
        if matches!(page, Page::Network | Page::Details)
            || page == Page::Activity && (self.activity.is_null() || self.showing_snapshot)
        {
            self.next_refresh = Instant::now();
        }
    }

    fn offer_wallet_setup(&mut self, value: &Value, for_local_node: bool) {
        self.pending_network = Some(NetworkSetup {
            network: str_field(value, "network").into(),
            node: value["node"].as_str().map(str::to_owned),
            wallets: value["wallets"].as_array().cloned().unwrap_or_default(),
            for_local_node,
        });
        self.auth = None;
        self.forms.reset_setup();
        self.forms.add_wallet = true;
    }

    pub(super) fn apply_route_reply(&mut self, kind: &str, mut value: Value) {
        match kind {
            "transaction-sender" => {
                if self.forms.detail_open
                    && self.forms.detail["txid"] == value["txid"]
                    && self.forms.detail["height"] == value["height"]
                {
                    self.forms.detail["sender"] = value["sender"].take();
                }
            }
            "recipient-change" => {
                self.profile["recipients"] = value["recipients"].take();
                self.forms.recipient_name = None;
                self.feedback("Recipients updated");
            }
            "set-sync-all-wallets" => {
                self.profile["syncAllWallets"] = value["syncAllWallets"].clone();
                self.watch_after = Instant::now();
                self.feedback("Wallet sync preference saved");
            }
            "prepare" => {
                if self.page != Page::Details {
                    return;
                }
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
                self.watch_after = Instant::now();
                self.wallet_revision = None;
                self.next_refresh = Instant::now();
            }
            "payment-status" => {
                if value["txid"] != self.forms.outgoing["txid"] {
                    return;
                }
                let state = str_field(&value, "state");
                self.forms.outgoing["state"] = json!(state);
                self.forms.outgoing["confirmations"] = value["confirmations"].clone();
                if matches!(
                    state,
                    "mempool" | "confirmed" | "confirmed-pruned" | "replaced"
                ) {
                    self.forms.outgoing["uncertain"] = json!(false);
                    self.profile["uncertain"] = Value::Null;
                } else if state == "unknown" && value["retryable"].is_boolean() {
                    self.forms.outgoing["uncertain"] = value["retryable"].clone();
                }
            }
            "rebroadcast" => {
                if value["txid"] == self.forms.outgoing["txid"] {
                    if value["uncertain"].is_boolean() {
                        self.forms.outgoing = value;
                    } else {
                        self.apply_route_reply("payment-status", value);
                    }
                    if self.forms.outgoing["uncertain"] == false {
                        self.profile["uncertain"] = Value::Null;
                    }
                    self.dismiss_auth();
                }
            }
            "configure-local-node" => match serde_json::from_value::<NodeOptions>(value) {
                Ok(form) => self.node_options = Some(form),
                Err(_) => self.fail("node-launch-settings"),
            },
            "save-local-profile" | "start-local-node" | "shutdown-local-node" => {
                if kind == "shutdown-local-node" {
                    if self.profile["endpoint"] != value["endpoint"] {
                        self.forms.clear_private();
                        self.reviewed = Value::Null;
                        self.invalidate_node_balance(&value);
                        self.node = Value::Null;
                    }
                    self.saved_nodes = value["savedCatalog"].clone();
                    self.profile = value;
                    self.next_refresh = Instant::now();
                    self.feedback("Node stopped and database closed");
                    return;
                }
                if let Some(setup) = value
                    .as_object_mut()
                    .and_then(|catalog| catalog.remove("walletSetup"))
                {
                    self.offer_wallet_setup(&setup, true);
                }
                self.saved_nodes = value;
                if kind != "save-local-profile" {
                    self.next_refresh = Instant::now();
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
            "save-node-wallet" => {
                if value["currentProfile"].is_object() {
                    self.clear_private();
                    self.profile = value["currentProfile"].take();
                    self.saved_nodes = self.profile["savedCatalog"].clone();
                    self.next_refresh = Instant::now();
                }
                self.pending_network = None;
                self.forms.reset_setup();
                self.forms.add_wallet = false;
                self.feedback("Wallet saved");
            }
            "inspect-local-node" => {
                if self.live_node(&value) {
                    value["chain"] = self.node["chain"].clone();
                }
                self.node_detail = Some(value);
            }
            "test-node" => {
                if let Some(details) = &mut self.node_detail
                    && details["id"] == value["id"]
                    && details["network"] == value["network"]
                {
                    details["chain"] = value["chain"].clone();
                }
                if let Some(rows) = self.saved_nodes["nodes"].as_array_mut()
                    && let Some(row) = rows.iter_mut().find(|row| {
                        row["id"] == value["id"]
                            && row["network"] == value["network"]
                            && row["endpoint"] == value["endpoint"]
                    })
                {
                    row["testedHeight"] = value["chain"]["height"].clone();
                }
                self.feedback("Node connection verified");
            }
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
            "switch-network" | "use-node" | "remove-node" | "connect-node" => {
                if value["setupRequired"] == true {
                    self.offer_wallet_setup(&value, false);
                    return;
                }
                let network = str_field(&value, "network");
                let switched = !network.is_empty() && network != self.network;
                if switched {
                    self.identity_ready = false;
                    self.clear_private();
                    self.network = network.into();
                    self.auth = None;
                    self.forms.reset_setup();
                    self.forms.add_wallet = false;
                }
                let next = value["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["active"] == true);
                let node_changed = switched
                    || self.active_node().and_then(|row| row["id"].as_str())
                        != next.and_then(|row| row["id"].as_str());
                if node_changed {
                    self.cancel_mining();
                    self.forms.clear_private();
                    self.reviewed = Value::Null;
                    self.invalidate_node_balance(&value);
                    self.apply_cached_balance(&mut value);
                    self.node = Value::Null;
                } else if let Some(profile) = value.as_object_mut() {
                    profile.remove("cachedView");
                }
                if let Some(catalog) = value.get("savedCatalog") {
                    self.saved_nodes = catalog.clone();
                }
                if kind == "connect-node" {
                    self.remote_form = None;
                    if value["verifiedNode"].is_object() {
                        self.node = value["verifiedNode"].take();
                    }
                }
                self.profile = value;
                self.next_refresh = Instant::now();
                self.feedback(match kind {
                    "switch-network" => "Network selected",
                    "use-node" => "Node selected",
                    "connect-node" => "Wallet endpoint connected",
                    _ => "Node removed",
                });
            }
            "backup" => {
                self.forms.sensitive = None;
                self.feedback("Encrypted backup saved");
            }
            "rename-wallet" | "rename-node" => {
                self.profile = value;
                self.forms.rename_wallet = None;
                self.feedback("Name saved");
            }
            "history" => self.append_activity(value),
            "connection-identity" => {
                self.profile["connectionIdentity"] = value["connectionIdentity"].clone();
                self.identity_ready = true;
                self.feedback("Connection identity unlocked");
            }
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

    fn submit_setup(&mut self, kind: &'static str, job: Command) {
        if let Some(target) = &self.pending_network {
            if target.for_local_node {
                self.send(
                    "save-node-wallet",
                    Command::SaveNodeWallet(target.network.clone(), Box::new(job)),
                );
                return;
            }
            self.send(
                "switch-network",
                Command::SwitchNetwork(
                    target.network.clone(),
                    target.node.clone(),
                    Some(Box::new(job)),
                ),
            );
        } else {
            self.send(kind, job);
        }
    }

    pub(super) fn setup(&mut self, ui: &mut Ui, t: Theme) -> bool {
        let mode = self.forms.wallet_mode;
        let title = match mode {
            None => "Set up your wallet",
            Some(Setup::Create) => "Create wallet",
            Some(Setup::Restore) => "Restore wallet",
        };
        ui.label(heading(title, 23., t.ink));
        let target = self
            .pending_network
            .as_ref()
            .map_or(self.network.as_str(), |target| target.network.as_str());
        ui.label(RichText::new(network_name(target)).color(t.quiet));
        let for_local_node = self
            .pending_network
            .as_ref()
            .is_some_and(|target| target.for_local_node);
        if let Some(target) = &self.pending_network
            && mode.is_none()
        {
            ui.label(match (target.for_local_node, target.wallets.is_empty()) {
                (true, true) => "Set up a wallet to use for payments on this network.",
                (true, false) => "Choose a wallet to use for payments on this network.",
                (false, true) => "Set up a wallet on this network before switching.",
                (false, false) => "Choose a wallet on this network before switching.",
            });
        }
        ui.add_space(4.);

        let Some(mode) = mode else {
            if let Some(target) = &self.pending_network
                && !target.wallets.is_empty()
            {
                let mut selected = None;
                ui.add_enabled_ui(self.busy.is_none(), |ui| {
                    ui.label(heading("Saved wallets", 14., t.ink));
                    egui::ScrollArea::vertical()
                        .max_height(132.)
                        .show(ui, |ui| {
                            for wallet in &target.wallets {
                                let name = str_field(wallet, "name");
                                if action(
                                    ui,
                                    t,
                                    name,
                                    Some(Icon::Wallet),
                                    false,
                                    vec2(ui.available_width(), 34.),
                                )
                                .on_hover_text(name)
                                .clicked()
                                {
                                    selected = Some(str_field(wallet, "id").to_owned());
                                }
                            }
                        });
                    ui.separator();
                });
                if let Some(id) = selected {
                    self.submit_setup(
                        "select-wallet",
                        Command::Call(json!({"op":"select-wallet","id":id}), Zeroizing::default()),
                    );
                }
            }
            for (mode, label, glyph) in [
                (Setup::Create, "Create wallet", Icon::Plus),
                (Setup::Restore, "Restore from backup", Icon::Backup),
            ] {
                if action(
                    ui,
                    t,
                    label,
                    Some(glyph),
                    mode == Setup::Create,
                    vec2(ui.available_width(), 34.),
                )
                .clicked()
                    && self.busy.is_none()
                {
                    self.forms.wallet_mode = Some(mode);
                    self.error.clear();
                    self.forms.wallet_name.clear();
                    self.forms.wallet_file = None;
                }
            }
            let label = if for_local_node {
                "Skip for now"
            } else {
                "Close"
            };
            return action(ui, t, label, None, false, vec2(80., 32.)).clicked();
        };

        Self::edit(
            ui,
            t,
            "Wallet name",
            "e.g. Personal savings",
            &mut self.forms.wallet_name,
            false,
        );
        if mode != Setup::Create {
            if action(
                ui,
                t,
                "Choose encrypted wallet file",
                Some(Icon::Folder),
                false,
                vec2(0., 34.),
            )
            .clicked()
            {
                self.forms.wallet_file = rfd::FileDialog::new()
                    .add_filter("Cairn wallet", &["wallet"])
                    .pick_file();
            }
            if let Some(file) = &self.forms.wallet_file {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                ui.add(egui::Label::new(name.as_ref()).truncate())
                    .on_hover_text(name.as_ref());
            }
        }
        let enter = self.secret_field(ui, t);
        if mode == Setup::Create {
            ui.label(
                RichText::new("Use 12–1,024 bytes. The password protects your encrypted backup.")
                    .color(t.quiet),
            );
        }
        ui.horizontal(|ui| {
            let back = action(ui, t, "Back", None, false, vec2(67., 34.)).clicked();
            let close = action(ui, t, "Close", None, false, vec2(67., 34.)).clicked();
            let submit = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    action(ui, t, "Continue", None, true, vec2(94., 34.)).clicked()
                })
                .inner;
            if self.busy.is_none() && !close {
                if back {
                    self.password.zeroize();
                    self.reveal = false;
                    self.forms.wallet_mode = None;
                    self.forms.wallet_file = None;
                    self.error.clear();
                } else if submit || enter {
                    let name = self.forms.wallet_name.trim().to_owned();
                    let file = self.forms.wallet_file.clone();
                    if mode != Setup::Create && file.is_none() {
                        self.fail("choose-wallet-file");
                    } else {
                        let secret = Zeroizing::new(self.password.as_bytes().to_vec());
                        self.password.zeroize();
                        self.reveal = false;
                        let (kind, job) = match (mode, file) {
                            (Setup::Create, _) => (
                                "create-wallet",
                                Command::Call(json!({"op":"create-wallet","name":name}), secret),
                            ),
                            (Setup::Restore, Some(file)) => {
                                ("restore-wallet", Command::Restore(name, file, secret))
                            }
                            _ => unreachable!(),
                        };
                        self.submit_setup(kind, job);
                    }
                }
            }
            close
        })
        .inner
    }

    pub(super) fn wallet_management(&mut self, ui: &mut Ui, t: Theme) -> bool {
        let rows = self.profile["wallets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(issue) = self.profile["walletDirectoryIssue"].as_str() {
            style::signal(ui, t, public_error(issue), t.amber, 13.);
        }
        if rows.is_empty() {
            ui.label("No wallets found. Add an encrypted .wallet file to the wallet folder, or create or restore a wallet.");
        }
        egui::ScrollArea::vertical()
            .max_height(390.)
            .show(ui, |ui| {
                for row in rows
                    .iter()
                    .filter(|row| row["active"] == true)
                    .chain(rows.iter().filter(|row| row["active"] != true))
                {
                    let id = str_field(row, "id");
                    let name = str_field(row, "name");
                    let address = str_field(row, "address");
                    let active = row["active"] == true;
                    let unlocked = active && !self.locked();
                    ui.push_id(id, |ui| {
                        let row_theme = if active {
                            Theme {
                                paper: t.selected,
                                ..t
                            }
                        } else {
                            t
                        };
                        card(ui, row_theme, 6, |ui| {
                            ui.horizontal(|ui| {
                                let action_width =
                                    3. * (TOOLBAR_ICON_SIZE.x + ui.spacing().item_spacing.x);
                                let width = (ui.available_width() - action_width).max(0.);
                                ui.allocate_ui_with_layout(
                                    vec2(width, TOOLBAR_ICON_SIZE.y),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(width);
                                        ui.set_min_width(width);
                                        ui.add(
                                            egui::Label::new(heading(name, 14., t.ink)).truncate(),
                                        )
                                        .on_hover_text(
                                            if active {
                                                format!("{name} · Selected wallet")
                                            } else {
                                                name.into()
                                            },
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(style::short_identity(address))
                                                    .monospace()
                                                    .size(11.)
                                                    .color(t.quiet),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(address);
                                    },
                                );

                                let lock_label = if unlocked {
                                    "Lock selected wallet"
                                } else if active {
                                    "Unlock wallet"
                                } else {
                                    "Switch to and unlock wallet"
                                };
                                if self
                                    .toolbar_icon(
                                        ui,
                                        t,
                                        if unlocked { Icon::LockOpen } else { Icon::Lock },
                                        lock_label,
                                    )
                                    .clicked()
                                {
                                    if unlocked {
                                        self.lock_wallet();
                                    } else {
                                        self.select_saved_wallet(id);
                                    }
                                }
                                if ui
                                    .add_enabled_ui(!address.is_empty(), |ui| {
                                        self.toolbar_icon(
                                            ui,
                                            t,
                                            Icon::Copy,
                                            "Copy full wallet address",
                                        )
                                    })
                                    .inner
                                    .clicked()
                                {
                                    ui.ctx().copy_text(address.into());
                                    self.feedback("Address copied");
                                }
                                let menu = self.toolbar_icon(ui, t, Icon::More, "Manage wallet");
                                egui::Popup::menu(&menu).show(|ui| {
                                    if ui.button("Rename wallet").clicked() {
                                        self.auth = None;
                                        self.error.clear();
                                        self.forms.rename_wallet = Some((id.into(), name.into()));
                                        ui.close();
                                    }
                                    if ui.button("Back up wallet").clicked() {
                                        self.begin_wallet_dialog(row, false);
                                        ui.close();
                                    }
                                    if ui
                                        .button(
                                            RichText::new("Permanently delete wallet").color(t.red),
                                        )
                                        .clicked()
                                    {
                                        self.begin_wallet_dialog(row, true);
                                        ui.close();
                                    }
                                });
                            });
                        });
                    });
                }
            });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let close = action(ui, t, "Close", None, false, vec2(80., 34.)).clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, t, "Add wallet", Some(Icon::Plus), true, vec2(110., 34.)).clicked() {
                    self.auth = None;
                    self.forms.reset_setup();
                    self.forms.add_wallet = true;
                }
            });
            close
        })
        .inner
    }

    pub(super) fn begin_wallet_dialog(&mut self, row: &Value, remove: bool) {
        self.auth = None;
        self.password.zeroize();
        self.reveal = false;
        self.error.clear();
        self.focus_password = true;
        self.forms.sensitive = Some((row.clone(), remove));
    }

    pub(super) fn wallet_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        self.rename_wallet_dialog(ctx, t);
        let Some((row, remove)) = self.forms.sensitive.clone() else {
            return;
        };
        let id = str_field(&row, "id");
        let name = str_field(&row, "name");
        let address = str_field(&row, "address");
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
                let title = if remove { format!("Permanently delete {name}?") } else { format!("Back up {name}") };
                ui.label(heading(title, 20., if remove {t.red} else {t.ink}));
                ui.label(RichText::new(if remove {
                    "This deletes the wallet file. Without a valid backup you may permanently lose access to its funds. Create a backup first."
                } else {
                    "You will need this password to restore the encrypted backup."
                }).color(t.quiet));
                ui.add_space(4.);
                let enter = self.password_field(ui, t, true);
                let label = if remove { "Delete wallet file" } else { "Choose backup destination" };
                let enabled = self.busy.is_none() && !self.password.is_empty();
                let submit = ui.add_enabled_ui(enabled, |ui| {
                    action(ui, t, label, None, !remove, vec2(ui.available_width(), 44.))
                }).inner.clicked();
                if enabled && (submit || (enter && !remove)) {
                    if remove {
                        self.authorize("remove-wallet", json!({"op":"remove-wallet","id":id,"address":address,"fileRef":row["fileRef"]}));
                    } else if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("cairn-backup.wallet")
                        .save_file()
                    {
                        let secret = Zeroizing::new(self.password.as_bytes().to_vec());
                        self.password.zeroize();
                        self.reveal = false;
                        self.send("backup", Command::Backup(id.into(), path, secret));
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

    fn rename_wallet_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some((id, name)) = self.forms.rename_wallet.as_mut() else {
            return;
        };
        let response = egui::Modal::new(egui::Id::unique("rename-wallet")).show(ctx, |ui| {
            t.apply(ui);
            ui.set_width(290.);
            ui.label(heading("Rename wallet", 19., t.ink));
            Self::edit(ui, t, "Display name", "Wallet name", name, false);
            ui.horizontal(|ui| {
                let save = ui
                    .add_enabled_ui(self.busy.is_none() && !name.trim().is_empty(), |ui| {
                        action(ui, t, "Save name", None, true, vec2(100., 34.)).clicked()
                    })
                    .inner;
                let cancel = action(ui, t, "Cancel", None, false, vec2(75., 34.)).clicked();
                (save, cancel)
            })
            .inner
        });
        if response.inner.0 {
            let request = json!({"op":"rename-wallet","id":id,"name":name.trim()});
            self.call("rename-wallet", request);
        } else if self.busy.is_none() && (response.inner.1 || response.should_close()) {
            self.forms.rename_wallet = None;
        }
    }

    pub(super) fn nodes(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 1020., |ui| {
            let (label, tone) = self.connection_indicator(t);
            let active = self.active_node();
            let name = if self.node["usingFallback"] == true {
                format!("Backup · {}", str_field(&self.node, "endpoint"))
            } else {
                active
                    .map(|node| str_field(node, "name"))
                    .filter(|name| !name.is_empty())
                    .unwrap_or("Wallet connection")
                    .to_owned()
            };
            let configured = active.is_some();
            let progress = super::statement::sync_summary(&self.node);
            style::panel(ui, t, t.paper, 12, |ui| {
                let wide = ui.available_width() >= 620.;
                let mut controls = |ui: &mut Ui| {
                    if action(ui, t, "Sync details", None, false, vec2(105., 34.)).clicked() {
                        self.sync_open = true;
                    }
                    if configured
                        && ui
                            .add_enabled_ui(self.busy.is_none(), |ui| {
                                action(ui, t, "Reconnect", None, false, vec2(105., 34.))
                            })
                            .inner
                            .clicked()
                    {
                        self.call("reconnect", json!({"op":"reconnect"}));
                    }
                };
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - if wide { 420. } else { 168. }).max(40.);
                    ui.allocate_ui_with_layout(
                        vec2(width, 34.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(heading(&name, 16., t.ink)).truncate())
                                .on_hover_text(&name);
                        },
                    );
                    style::signal(ui, t, label, tone, 13.);
                    if wide {
                        controls(ui);
                    }
                });
                if !wide {
                    style::control_row(ui, &mut controls);
                }
                let mut network_control = |ui: &mut Ui| {
                    ui.label("App network");
                    let mut selected = self.network.clone();
                    ui.add_enabled_ui(self.busy.is_none(), |ui| {
                        network_picker(ui, "active-wallet-network", &mut selected);
                    });
                    if selected != self.network {
                        self.switch(selected);
                    }
                };
                if wide {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width() - 215., 34.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(progress).color(t.quiet).size(13.),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        network_control(ui);
                    });
                } else {
                    ui.label(RichText::new(progress).color(t.quiet).size(13.));
                    ui.horizontal(network_control);
                }
                if self.node["problem"] == "wallet-fallback-behind" {
                    style::signal(
                        ui,
                        t,
                        "The backup node is behind. Waiting for it to catch up.",
                        t.amber,
                        13.,
                    );
                }
            });
            if self.node["state"] == "connected" && self.node["chain"]["connections"] == 0 {
                style::signal(
                    ui,
                    t,
                    "Node running with no peers. To sync, configure a reachable peer on this network.",
                    t.amber,
                    13.,
                );
            }
            let mut connect = |ui: &mut Ui| {
                ui.add_enabled_ui(self.busy.is_none(), |ui| {
                    if action(
                        ui,
                        t,
                        "Connect to wallet endpoint",
                        Some(Icon::Lightning),
                        true,
                        vec2(208., 38.),
                    )
                    .clicked()
                    {
                        self.open_remote_form();
                    }
                });
            };
            if ui.available_width() < 340. {
                connect(ui);
                ui.label(heading("Saved nodes", 17., t.ink));
            } else {
                ui.horizontal(|ui| {
                    ui.label(heading("Saved nodes", 17., t.ink));
                    connect(ui);
                });
            }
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
            if self.node_filters.controls(ui) {
                self.node_page = 0;
            }
            let entries: Vec<_> = self.saved_nodes["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| row["local"] != true)
                .cloned()
                .collect();
            let no_saved_nodes = entries.is_empty();
            let (pinned, remaining) = self.node_filters.entries(&entries);
            let pinned = pinned.cloned();
            let pages = remaining.len().div_ceil(PAGE_SIZE);
            self.node_page = self.node_page.min(pages.saturating_sub(1));
            let nodes = remaining
                .into_iter()
                .skip(self.node_page * PAGE_SIZE)
                .take(PAGE_SIZE)
                .cloned()
                .collect::<Vec<_>>();
            if let Some(row) = &pinned {
                self.saved_node_card(ui, t, row);
            }
            if nodes.is_empty() {
                ui.label(
                    RichText::new(if no_saved_nodes {
                        "No saved nodes yet."
                    } else {
                        "No other saved nodes match these filters."
                    })
                    .color(t.quiet),
                );
            }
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

    fn live_node(&self, row: &Value) -> bool {
        self.node["state"] == "connected"
            && row["network"] == self.network
            && row["endpoint"].is_string()
            && row["endpoint"] == self.node["endpoint"]
            && (row["active"] == true || self.node["usingFallback"] == true)
    }

    fn card_status(&self, t: Theme, row: &Value) -> (&'static str, egui::Color32, Icon) {
        if self.live_node(row) && self.node["usingFallback"] == true {
            return ("Connected · Backup", t.green, Icon::Lightning);
        }
        if row["active"] == true && self.node["usingFallback"] == true {
            return ("Preferred node", t.quiet, Icon::Lightning);
        }
        self.node_style(t, str_field(row, "state"), row["active"] == true)
    }

    fn saved_node_card(&mut self, ui: &mut Ui, t: Theme, row: &Value) {
        let id = str_field(row, "id");
        let name = str_field(row, "name");
        let network = str_field(row, "network");
        let active = row["active"] == true;
        let (status, hue, glyph) = self.card_status(t, row);
        let available = self.busy.is_none();
        let fill = if active {
            t.paper.lerp_to_gamma(t.teal, 0.13)
        } else {
            t.paper
        };
        let mut frame = egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1., t.line))
            .corner_radius(style::CARD_RADIUS)
            .inner_margin(9)
            .begin(ui);
        let focused = {
            let ui = &mut frame.content_ui;
            ui.set_min_width(ui.available_width());
            let endpoint = str_field(row, "endpoint");
            let mode = crate::node_view::connection_mode(row);
            let metadata = format!("{} · {mode}", network_name(network));
            let mut observation = String::new();
            if !self.live_node(row)
                && let Some(height) = row["testedHeight"].as_u64()
            {
                observation = format!("Last test at height {height}");
            }
            if self.live_node(row) {
                if let Some(height) = self.node["chain"]["height"].as_u64() {
                    observation = format!("Height {height}");
                }
                if let Some(contact) = self.node["lastContact"].as_u64() {
                    if !observation.is_empty() {
                        observation.push_str(" · ");
                    }
                    observation
                        .push_str(&format!("Contact {}", model::last_contact(Some(contact))));
                }
            }
            let summary = ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                let wide = ui.available_width() >= 600.;
                ui.horizontal(|ui| {
                    let (slot, _) = ui.allocate_exact_size(vec2(24., 28.), egui::Sense::hover());
                    icon(ui.painter(), slot.center(), 19., glyph, hue);
                    let width = (ui.available_width() - if wide { 330. } else { 112. }).max(40.);
                    ui.allocate_ui_with_layout(
                        vec2(width, 28.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(heading(name, 15., t.ink)).truncate())
                                .on_hover_text(name);
                        },
                    );
                    if active {
                        ui.label(heading("Selected", 12., t.teal));
                    }
                    if wide {
                        style::signal(ui, t, status, hue, 13.);
                        ui.label(RichText::new("Details").color(t.teal).size(13.));
                    }
                });
                if wide {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(endpoint).monospace().size(12.).color(t.ink));
                        ui.label(RichText::new(&metadata).size(12.).color(t.quiet));
                        if !observation.is_empty() {
                            ui.label(RichText::new(&observation).size(12.).color(t.quiet));
                        }
                    });
                } else {
                    ui.label(RichText::new(endpoint).monospace().size(12.).color(t.ink));
                    ui.label(RichText::new(&metadata).size(12.).color(t.quiet));
                    if !observation.is_empty() {
                        ui.label(RichText::new(&observation).size(12.).color(t.quiet));
                    }
                }
                if !wide {
                    ui.horizontal(|ui| {
                        style::signal(ui, t, status, hue, 13.);
                        ui.label(RichText::new("Details").color(t.teal).size(13.));
                    });
                }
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
            focused
        };
        let hovered = available
            && ui.rect_contains_pointer(frame.frame.widget_rect(frame.content_ui.min_rect()));
        if hovered || focused {
            frame.frame.fill = if hovered {
                t.hover_fill(fill)
            } else {
                fill.lerp_to_gamma(t.teal, 0.10)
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
            "external" if active && self.node["state"] == "connected" => {
                ("Connected", t.green, Icon::Lightning)
            }
            "external" if active && self.node["state"] == "disconnected" => {
                ("Unreachable", t.red, Icon::LightningOff)
            }
            "external" => ("Saved connection", t.quiet, Icon::Lightning),
            "stopped" => ("Stopped", t.red, Icon::NetworkOff),
            "busy" => ("Profile busy", t.amber, Icon::Network),
            "unknown" => ("Status unavailable", t.amber, Icon::Network),
            _ => ("Checking status", t.quiet, Icon::Network),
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
        let id = str_field(detail, "id").to_owned();
        let network = str_field(detail, "network").to_owned();
        let name = str_field(detail, "name").to_owned();
        let running = detail["state"] == "running";
        let stopped = detail["state"] == "stopped";
        let external = detail["local"] == false;
        let can_use = self.busy.is_none()
            && !id.is_empty()
            && (running || external)
            && (network != self.network
                || self.active_node().and_then(|node| node["id"].as_str()) != Some(id.as_str()));
        let mut copied_endpoint = false;
        let response = style::dialog(ctx, t, "saved-node-details", 466., |ui| {
            ui.label(heading(str_field(detail, "name"), 21., t.ink));
            ui.label(heading(
                crate::node_view::node_type(str_field(detail, "nodeType")).0,
                13.,
                t.quiet,
            ));
            let (status, hue, _) = self.card_status(t, detail);
            style::signal(ui, t, status, hue, 13.);
            if external {
                self.data_row(
                    ui,
                    t,
                    "Connection mode",
                    crate::node_view::connection_mode(detail),
                    false,
                );
            }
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
                if external && chain[key].is_null() {
                    continue;
                }
                let number = chain[key].as_u64().map(|n| n.to_string());
                let value = number
                    .as_deref()
                    .or_else(|| chain[key].as_str())
                    .unwrap_or("—");
                self.data_row(ui, t, label, value, true);
            }
            if external {
                ui.label(heading("Wallet endpoint", 13., t.ink));
                copied_endpoint =
                    style::copy_value(ui, t, str_field(detail, "endpoint"), "Copy wallet endpoint");
                if let Some(fingerprint) = detail["fingerprint"].as_str() {
                    ui.label(heading("Pinned node identity", 13., t.ink));
                    copied_endpoint |=
                        style::copy_value(ui, t, fingerprint, "Copy node identity fingerprint");
                }
            } else {
                let size = detail["bytes"]
                    .as_u64()
                    .map(|bytes| format!("{} KiB", bytes / 1024));
                self.data_row(ui, t, "Database size", size.as_deref().unwrap_or("—"), true);
                if let Some(port) = detail["lastPorts"]["peer"].as_u64() {
                    self.data_row(ui, t, "Listener port", &port.to_string(), true);
                }
                ui.label(heading("Data folder", 13., t.ink));
                ui.add(
                    egui::Label::new(RichText::new(str_field(detail, "folder")).monospace())
                        .wrap()
                        .selectable(true),
                );
            }
            if let Some(tip) = chain["tip"].as_str() {
                ui.label(heading("Chain tip", 13., t.ink));
                ui.add(
                    egui::Label::new(RichText::new(tip).monospace())
                        .wrap()
                        .selectable(true),
                );
            }
            style::control_row(ui, |ui| {
                let mut intent = None;
                let close = action(ui, t, "Close", None, false, vec2(76., 34.)).clicked();
                ui.add_enabled_ui(self.busy.is_none() && !id.is_empty(), |ui| {
                    use NodeDetailAction::*;
                    for (visible, label, primary, command) in [
                        (can_use, "Use this node", true, Use),
                        (external, "Test connection", false, Test),
                        (running, "Wallet connection details", false, Pair),
                        (running, "Stop", false, Stop),
                        (stopped, "Configure and start", true, Configure),
                        (true, "Rename", false, Rename),
                        (true, "Remove", false, Remove),
                    ] {
                        let glyph = matches!(command, Pair).then_some(Icon::Scan);
                        if visible && action(ui, t, label, glyph, primary, vec2(0., 34.)).clicked()
                        {
                            intent = Some(command);
                        }
                    }
                });
                (close, intent)
            })
            .inner
        });
        if copied_endpoint {
            self.feedback("Node address copied");
        }
        if let Some(intent) = response.inner.1 {
            if !matches!(intent, NodeDetailAction::Test) {
                self.node_detail = None;
            }
            use NodeDetailAction::*;
            match intent {
                Test => self.send("test-node", Command::TestNode(id, network)),
                Use => self.send("use-node", Command::UseNode(id, network)),
                Pair => self.open_phone_details(&id, &network),
                Configure => self.send("configure-local-node", Command::ConfigureNode(id, network)),
                Rename => {
                    self.error.clear();
                    self.node_rename = Some(NodeRename {
                        id,
                        network,
                        name,
                        focus: true,
                    });
                }
                Stop | Remove => {
                    self.operator_dialog = Some(OperatorDialog {
                        id,
                        network,
                        name,
                        remove: matches!(intent, Remove),
                        external,
                    });
                }
            }
        } else if response.inner.0 || response.should_close() {
            self.node_detail = None;
        }
    }

    #[cfg(feature = "visual-fixtures")]
    pub(super) fn payment_fixture(&mut self, ctx: &egui::Context) {
        self.request_fee_preview(ctx);
        self.forms.fee_refresh = None;
        if !self.forms.additional.is_empty() {
            self.forms.fee_preview = json!({"options":{"standard":{"amount":"2000000000","fee":"15","total":"2000000015","inputs":1}}});
            return;
        }
        self.forms.fee_preview = json!({"options":{
            "economy":{"fee":"8"},
            "standard":{"amount":"1248099499985","fee":"15","total":"1248099500000","inputs":1},
            "priority":{"fee":"29"}
        }});
    }

    fn additional_recipients(&self) -> Value {
        if self.forms.additional.is_empty() {
            return Value::Null;
        }
        Value::Array(
            self.forms
                .additional
                .iter()
                .map(|(address, amount)| json!({"address":address.trim(),"amount":amount.trim()}))
                .collect(),
        )
    }

    fn request_fee_preview(&mut self, ctx: &egui::Context) {
        if !self.profile["endpoint"].is_string() {
            self.forms.fee_preview = Value::Null;
            self.forms.fee_draft = Value::Null;
            return;
        }
        let draft = json!({
            "op":"fee-preview", "address":self.forms.recipient.trim(),
            "additional":self.additional_recipients(),
            "amount":self.forms.amount.trim(), "feeRateCrn":self.forms.fee_rate.trim(),
            "endpoint":self.profile["endpoint"], "spendable":self.balance["spendable"],
        });
        let now = Instant::now();
        if self.forms.fee_draft != draft {
            self.forms.fee_draft = draft.clone();
            self.forms.fee_preview = Value::Null;
            self.forms.fee_refresh = Some(now + Duration::from_millis(320));
        }
        if let Some(after) = self.forms.fee_refresh {
            if after > now {
                ctx.request_repaint_after(after - now);
            } else if self.forms.fee_in_flight.is_none()
                && self.busy.is_none()
                && let Some(service) = &self.service
                && service.post(
                    "fee-preview",
                    self.generation,
                    Command::Call(draft.clone(), Zeroizing::default()),
                )
            {
                self.forms.fee_in_flight = Some(draft);
                self.forms.fee_refresh = None;
            }
        }
    }

    pub(super) fn apply_fee_preview(&mut self, value: std::result::Result<Value, String>) {
        if let Some(draft) = self.forms.fee_in_flight.take()
            && draft == self.forms.fee_draft
        {
            self.forms.fee_preview = value.unwrap_or_else(|error| json!({"error":error}));
            self.forms.fee_refresh = Some(Instant::now() + Duration::from_secs(20));
        }
    }

    fn recipients(&mut self, ui: &mut Ui, t: Theme) {
        let saved = self.profile["recipients"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let address = self.forms.recipient.trim().to_owned();
        let current = saved.iter().find(|row| row["address"] == address);
        let exists = current.is_some();
        let name = current
            .map(|row| str_field(row, "name"))
            .unwrap_or_default();
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            if !saved.is_empty() {
                egui::ComboBox::from_id_salt("saved-recipients")
                    .width((ui.available_width() - 142.).clamp(114., 240.))
                    .selected_text(if name.is_empty() {
                        "Saved recipients"
                    } else {
                        name
                    })
                    .truncate()
                    .show_ui(ui, |ui| {
                        for row in saved {
                            let value = str_field(row, "address");
                            let label = format!(
                                "{} · …{}",
                                str_field(row, "name"),
                                value.get(value.len().saturating_sub(8)..).unwrap_or(value)
                            );
                            if ui
                                .selectable_label(value == address, label)
                                .on_hover_text(value)
                                .clicked()
                            {
                                choice = Some(value.to_owned());
                            }
                        }
                    });
            }
            if !address.is_empty()
                && action(
                    ui,
                    t,
                    if exists { "Rename" } else { "Save address" },
                    Some(Icon::Pencil),
                    false,
                    vec2(0., 32.),
                )
                .clicked()
            {
                self.forms.recipient_name = Some(name.to_owned());
            }
        });
        if let Some(value) = choice {
            self.forms.recipient = value;
            self.forms.recipient_name = None;
        }
        if let Some(label) = &mut self.forms.recipient_name {
            Self::edit(ui, t, "Recipient name", "Up to 48 characters", label, false);
            let name = label.trim().to_owned();
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled_ui(!name.is_empty() && self.busy.is_none(), |ui| action(ui,t,"Save name",None,true,vec2(0.,32.))).inner.clicked() {
                    self.call("recipient-change",json!({"op":if exists {"rename-recipient"} else {"save-recipient"},"name":name,"address":address}));
                }
                if exists && action(ui,t,"Remove recipient",Some(Icon::Trash),false,vec2(0.,32.)).clicked(){
                    self.call("recipient-change",json!({"op":"remove-recipient","address":address}));
                }
                if action(ui,t,"Cancel",None,false,vec2(0.,32.)).clicked(){ self.forms.recipient_name = None; }
            });
        }
    }

    fn recipient_fields(ui: &mut Ui, t: Theme, address: &mut String, amount: &mut String) {
        let mut fields = |ui: &mut Ui| {
            Self::edit(
                ui,
                t,
                "Recipient address",
                "Paste a Cairn address",
                address,
                true,
            );
        };
        if ui.available_width() >= 560. {
            ui.horizontal_top(|ui| {
                let width = ui.available_width() - 168.;
                ui.allocate_ui_with_layout(
                    vec2(width, 0.),
                    Layout::top_down(Align::Min),
                    &mut fields,
                );
                ui.allocate_ui_with_layout(vec2(156., 0.), Layout::top_down(Align::Min), |ui| {
                    Self::edit(ui, t, "Amount in CRN", "0.00", amount, false);
                });
            });
        } else {
            fields(ui);
            Self::edit(ui, t, "Amount in CRN", "0.00", amount, false);
        }
    }

    pub(super) fn send_details(&mut self, ui: &mut Ui, t: Theme) {
        if self.profile["uncertain"].is_string() && self.profile["pendingPayments"].is_null() {
            if self.forms.outgoing["txid"] != self.profile["uncertain"] {
                self.forms.outgoing = json!({
                    "txid": self.profile["uncertain"],
                    "uncertain": true,
                    "state": "unknown",
                });
                self.next_refresh = Instant::now();
            }
            self.page = Page::Result;
            return;
        }
        const PRIORITIES: [&str; 4] = ["standard", "economy", "priority", "custom"];
        Self::limited(ui, 850., |ui| {
            ui.horizontal(|ui| {
                ui.label(heading("Send CRN", 21., t.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Step 1 of 3").color(t.quiet).size(13.));
                });
            });
            card(ui, t, 14, |ui| {
                let previous = self.forms.recipient.clone();
                if self.forms.additional.is_empty() {
                    Self::edit(
                        ui,
                        t,
                        "Recipient address",
                        "Paste a Cairn address",
                        &mut self.forms.recipient,
                        true,
                    );
                } else {
                    ui.label(heading("Recipient 1", 15., t.ink));
                    Self::recipient_fields(
                        ui,
                        t,
                        &mut self.forms.recipient,
                        &mut self.forms.amount,
                    );
                }
                if previous != self.forms.recipient {
                    self.forms.recipient_name = None;
                }
                self.recipients(ui, t);
            });
            let mut remove = None;
            for (i, (address, amount)) in self.forms.additional.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    card(ui, t, 12, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(heading(format!("Recipient {}", i + 2), 15., t.ink));
                            if action(ui, t, "Remove", None, false, vec2(82., 32.)).clicked() {
                                remove = Some(i);
                            }
                        });
                        Self::recipient_fields(ui, t, address, amount);
                    })
                });
            }
            if let Some(i) = remove {
                self.forms.additional.remove(i).zeroize();
            }
            if self.forms.additional.len() < 127
                && action(ui, t, "Add recipient", None, false, vec2(132., 34.)).clicked()
            {
                if self.forms.amount == "maximum" {
                    self.forms.amount.clear();
                }
                self.forms.additional.push(Default::default());
            }
            style::panel(ui, t, t.balance_fill, 14, |ui| {
                self.data_row(
                    ui,
                    t,
                    "Available",
                    &format!("{} CRN", self.money(&self.balance, "spendable")),
                    true,
                );
                ui.separator();
                self.request_fee_preview(ui.ctx());
                if !self.forms.additional.is_empty() {
                    let option =
                        &self.forms.fee_preview["options"][PRIORITIES[self.forms.fee_priority]];
                    self.data_row(
                        ui,
                        t,
                        "Recipients",
                        &(self.forms.additional.len() + 1).to_string(),
                        false,
                    );
                    self.data_row(
                        ui,
                        t,
                        "You send",
                        &format!("{} CRN", self.money(option, "amount")),
                        true,
                    );
                } else if self.forms.amount == "maximum" {
                    let option =
                        &self.forms.fee_preview["options"][PRIORITIES[self.forms.fee_priority]];
                    let value = if !self.profile["endpoint"].is_string() {
                        "Connect a node".to_owned()
                    } else if option["amount"].is_string() {
                        format!("{} CRN", self.money(option, "amount"))
                    } else if self.forms.fee_preview.is_object() {
                        "Unavailable".to_owned()
                    } else {
                        "Calculating…".to_owned()
                    };
                    self.data_row(ui, t, "Maximum", &value, true);
                    if action(ui, t, "Enter an amount", None, false, vec2(0., 32.)).clicked() {
                        self.forms.amount.clear();
                    }
                } else {
                    Self::edit(
                        ui,
                        t,
                        "Amount in CRN",
                        "0.00",
                        &mut self.forms.amount,
                        false,
                    );
                    if action(ui, t, "Use maximum", None, false, vec2(0., 32.)).clicked() {
                        self.forms.amount = "maximum".into();
                    }
                }
            });
            card(ui, t, 12, |ui| {
                self.request_fee_preview(ui.ctx());
                ui.label(heading("Network fee", 13., t.ink));
                let room = ui.available_width();
                let split = (310.0..455.0).contains(&room);
                style::control_row(ui, |ui| {
                    for (index, label) in [
                        (1, "Economy"),
                        (0, "Standard"),
                        (2, "Priority"),
                        (3, "Custom"),
                    ] {
                        let option = &self.forms.fee_preview["options"][PRIORITIES[index]];
                        let title = match option["fee"].as_str() {
                            Some(_) if split => {
                                format!("{label}\n{} CRN", self.money(option, "fee"))
                            }
                            Some(_) => format!("{label} · {} CRN", self.money(option, "fee")),
                            None if split => format!("{label}\n—"),
                            None => label.into(),
                        };
                        if action(
                            ui,
                            t,
                            &title,
                            None,
                            self.forms.fee_priority == index,
                            if split {
                                vec2((room - 8.) / 2., 44.)
                            } else {
                                vec2(0., 34.)
                            },
                        )
                        .clicked()
                        {
                            self.forms.fee_priority = index;
                        }
                    }
                });
                if self.forms.fee_priority == 3 {
                    Self::edit(
                        ui,
                        t,
                        "Fee rate (CRN/kB)",
                        "0.00000001 to 1 CRN per 1,024 bytes",
                        &mut self.forms.fee_rate,
                        false,
                    );
                }
                self.request_fee_preview(ui.ctx());
                if self.profile["endpoint"].is_string() {
                    let option =
                        &self.forms.fee_preview["options"][PRIORITIES[self.forms.fee_priority]];
                    let message = if option["total"].is_string() {
                        self.data_row(
                            ui,
                            t,
                            "Estimated total debit",
                            &format!("{} CRN", self.money(option, "total")),
                            true,
                        );
                        if let Some(inputs) = option["inputs"].as_u64() {
                            self.data_row(
                                ui,
                                t,
                                "Inputs used",
                                &format!("{inputs} of {}", cairn::transaction::MAX_ITEMS),
                                false,
                            );
                        }
                        "Review the final amount and fee before authorizing."
                    } else if option["example"] == true && option["fee"].is_string() {
                        "Example fees for one input and two outputs."
                    } else if option.is_object() {
                        "Estimate unavailable for this amount and fee rate."
                    } else if self.forms.fee_preview["error"].is_string() {
                        "Could not load a fee estimate."
                    } else if self.forms.fee_priority == 3 && self.forms.fee_preview.is_object() {
                        "Enter a valid custom rate."
                    } else {
                        "Estimating network fees…"
                    };
                    ui.label(RichText::new(message).color(t.quiet));
                    if let Some(warning) = option["warning"].as_str() {
                        style::signal(ui, t, warning, t.amber, 13.);
                    }
                }
            });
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
            } else if action(
                ui,
                t,
                if self.busy == Some("prepare") {
                    "Preparing…"
                } else {
                    "Review payment"
                },
                None,
                true,
                vec2(ui.available_width(), 44.),
            )
            .clicked()
                && self.busy.is_none()
            {
                self.call("prepare",json!({"op":"prepare","address":self.forms.recipient.trim(),
                        "additional":self.additional_recipients(),
                        "amount":self.forms.amount.trim(),"feePriority":PRIORITIES[self.forms.fee_priority],
                        "feeRateCrn":self.forms.fee_rate.trim()}));
            }
        });
    }

    pub(super) fn reviewed_recipients(&self, ui: &mut Ui, t: Theme) {
        if let Some(rows) = self.reviewed["recipients"]
            .as_array()
            .filter(|rows| rows.len() > 1)
        {
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                self.data_row(
                    ui,
                    t,
                    &format!("Recipient {}", i + 1),
                    &format!("{} CRN", self.money(row, "amount")),
                    true,
                );
                ui.add(
                    egui::Label::new(RichText::new(str_field(row, "address")).monospace())
                        .selectable(true)
                        .wrap(),
                );
            }
        } else {
            ui.label(heading("Recipient address", 13., t.quiet));
            ui.add(
                egui::Label::new(RichText::new(str_field(&self.reviewed, "address")).monospace())
                    .selectable(true)
                    .wrap(),
            );
        }
    }

    pub(super) fn confirm_send(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 780., |ui| {
            ui.horizontal(|ui| {
                ui.label(heading("Authorize payment", 21., t.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Step 3 of 3").color(t.quiet));
                });
            });
            style::panel(ui, t, t.balance_fill, 14, |ui| {
                self.data_row(
                    ui,
                    t,
                    "Total debit",
                    &format!("{} CRN", self.money(&self.reviewed, "total")),
                    true,
                );
                self.data_row(
                    ui,
                    t,
                    if self.reviewed["maximum"] == true {
                        "Maximum"
                    } else {
                        "You send"
                    },
                    &format!("{} CRN", self.money(&self.reviewed, "amount")),
                    true,
                );
                self.data_row(
                    ui,
                    t,
                    "Network fee",
                    &format!("{} CRN", self.money(&self.reviewed, "fee")),
                    true,
                );
                self.reviewed_recipients(ui, t);
            });
            card(ui, t, 14, |ui| {
                style::reading(
                    ui,
                    t,
                    network_name(&self.network),
                    str_field(&self.profile, "name"),
                );
                let enter = self.secret_field(ui, t);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled_ui(
                            self.busy.is_none()
                                && !self.password.is_empty()
                                && self.reviewed["approval"].is_string(),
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
                        || (enter
                            && self.busy.is_none()
                            && !self.password.is_empty()
                            && self.reviewed["approval"].is_string())
                    {
                        self.authorize(
                            "send",
                            json!({"op":"send","approval":self.reviewed["approval"]}),
                        );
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
                let title = if uncertain || state == "unknown" {
                    "Submission status unknown"
                } else if state.starts_with("confirmed") {
                    "Transaction confirmed"
                } else if state == "replaced" {
                    "Transaction replaced"
                } else {
                    "Awaiting confirmation"
                };
                ui.label(heading(
                    title,
                    21.,
                    if uncertain || state == "unknown" {
                        t.amber
                    } else {
                        t.ink
                    },
                ));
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
                if let Some(count) = self.forms.outgoing["confirmations"].as_u64() {
                    self.data_row(ui, t, "Confirmations", &count.to_string(), true);
                }
                if uncertain && state == "unknown" {
                    ui.separator();
                    ui.label(heading("Retry the signed transaction", 15., t.ink));
                    ui.label(RichText::new("Cairn will ask for your password before resending this same transaction ID.").color(t.quiet));
                    if ui
                        .add_enabled_ui(self.busy.is_none(), |ui| {
                            action(
                                ui,
                                t,
                                "Retry same transaction",
                                Some(Icon::Send),
                                true,
                                vec2(ui.available_width(), 42.),
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.open_auth(AuthDialog::RetryPayment);
                    }
                }
                style::control_row(ui, |ui| {
                    if action(ui, t, "Copy ID", Some(Icon::Copy), false, vec2(99., 39.)).clicked() {
                        ui.ctx().copy_text(id.clone());
                        self.feedback("Transaction ID copied");
                    }
                    if action(
                        ui,
                        t,
                        "New payment",
                        Some(Icon::Send),
                        !uncertain && state != "unknown",
                        vec2(0., 39.),
                    )
                    .clicked()
                    {
                        self.forms.recipient.clear();
                        self.forms.additional.zeroize();
                        self.forms.amount.clear();
                        self.forms.outgoing = Value::Null;
                        self.reviewed = Value::Null;
                        self.nav_to(Page::Details);
                    }
                    if action(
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
        Self::limited(ui, 780., |ui| {
            card(ui, t, 16, |ui| {
                let address = str_field(&self.profile, "address").to_owned();
                if address.is_empty() {
                    self.receive_qr = None;
                    ui.label("Unlock the selected wallet to see its receiving address.");
                    return;
                }
                if self
                    .receive_qr
                    .as_ref()
                    .is_none_or(|(cached, _)| cached != &address)
                {
                    self.receive_qr = qr::encode(&address).ok().map(|image| {
                        (
                            address.clone(),
                            ui.ctx().load_texture(
                                "wallet receiving address",
                                image,
                                egui::TextureOptions::NEAREST,
                            ),
                        )
                    });
                }
                style::split(
                    ui,
                    self,
                    625.,
                    0.39,
                    |wallet, ui| {
                        ui.vertical_centered(|ui| {
                            if let Some((_, texture)) = &wallet.receive_qr {
                                qr::show(ui, texture);
                            } else {
                                style::signal(
                                    ui,
                                    t,
                                    "Could not generate the QR code.",
                                    t.amber,
                                    13.,
                                );
                            }
                        });
                    },
                    |wallet, ui| {
                        style::reading(
                            ui,
                            t,
                            network_name(&wallet.network),
                            str_field(&wallet.profile, "name"),
                        );
                        ui.separator();
                        ui.label(heading("Receiving address", 14., t.quiet));
                        ui.add(
                            egui::Label::new(RichText::new(&address).monospace())
                                .wrap()
                                .selectable(true),
                        );
                        style::control_row(ui, |ui| {
                            if action(
                                ui,
                                t,
                                "Copy address",
                                Some(Icon::Copy),
                                true,
                                vec2(154., 40.),
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(address.clone());
                                wallet.feedback("Receiving address copied");
                            }
                            if action(ui, t, "Save address", None, false, vec2(132., 40.)).clicked()
                                && let Some(file) = rfd::FileDialog::new()
                                    .set_file_name("cairn-address.txt")
                                    .save_file()
                            {
                                if model::write_new(Path::new(&file), address.as_bytes()).is_ok() {
                                    wallet.feedback("Receiving address saved");
                                } else {
                                    wallet.fail("address-file");
                                }
                            }
                        });
                    },
                );
            });
        });
    }

    pub(super) fn apply_directory_reply(&mut self, value: Value) {
        if value["network"] == self.network {
            self.update_wallet_catalog(value);
        } else {
            self.directory_profile = json!({
                "network": value["network"],
                "walletDirectory": value["walletDirectory"],
                "walletDirectoryIssue": value["walletDirectoryIssue"],
            });
        }
    }

    fn wallet_directory_settings(&mut self, ui: &mut Ui, t: Theme) {
        use crate::model::WalletDirectoryAction::{Read, Reset, Set};
        card(ui, t, 12, |ui| {
            let target = self
                .directory_network
                .as_deref()
                .unwrap_or(&self.network)
                .to_owned();
            let profile = if target == self.network {
                &self.profile
            } else {
                &self.directory_profile
            };
            let path = str_field(profile, "walletDirectory").to_owned();
            let loaded = profile["network"] == target && !path.is_empty();
            let issue = profile["walletDirectoryIssue"].as_str().map(str::to_owned);
            let mut selected = target.clone();
            style::control_row(ui, |ui| {
                ui.add_enabled_ui(self.busy.is_none() && !self.profile.is_null(), |ui| {
                    ui.label(heading("Wallet directory", 15., t.ink));
                    network_picker(ui, "directory-wallet-network", &mut selected);
                });

                if selected != target {
                    return;
                }
                ui.add_enabled_ui(self.busy.is_none() && !self.profile.is_null(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if !loaded {
                            if action(ui, t, "Load directory", None, false, vec2(0., 34.)).clicked()
                            {
                                self.send(
                                    "wallet-directory-read",
                                    Command::WalletDirectory(target.clone(), Read),
                                );
                            }
                            return;
                        }
                        if action(
                            ui,
                            t,
                            "Choose folder",
                            Some(Icon::Folder),
                            false,
                            vec2(0., 34.),
                        )
                        .clicked()
                            && let Some(directory) =
                                rfd::FileDialog::new().set_directory(&path).pick_folder()
                        {
                            self.send(
                                "wallet-directory",
                                Command::WalletDirectory(target.clone(), Set(directory)),
                            );
                        }
                        if action(ui, t, "Use default", None, false, vec2(0., 34.)).clicked() {
                            self.send(
                                "wallet-directory",
                                Command::WalletDirectory(target.clone(), Reset),
                            );
                        }
                    });
                });
            });
            if selected != target {
                self.directory_network = Some(selected.clone());
                if selected != self.network {
                    self.send(
                        "wallet-directory-read",
                        Command::WalletDirectory(selected, Read),
                    );
                }
                return;
            }

            if loaded {
                ui.add(egui::Label::new(&path).wrap().selectable(true));
                if let Some(issue) = issue {
                    style::signal(ui, t, public_error(&issue), t.amber, 13.);
                }
            } else {
                let label = if self.busy == Some("wallet-directory-read") {
                    "Loading wallet directory…"
                } else {
                    "Wallet directory unavailable"
                };
                ui.label(RichText::new(label).color(t.quiet));
            }
        });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 710., |ui| {
            let current = match self.appearance.as_str() {
                "light" => egui::ThemePreference::Light,
                "dark" => egui::ThemePreference::Dark,
                _ => egui::ThemePreference::System,
            };
            if let Some(mode) = style::appearance(ui, t, current) {
                let value = match mode {
                    egui::ThemePreference::Light => "light",
                    egui::ThemePreference::Dark => "dark",
                    egui::ThemePreference::System => "system",
                };
                if crate::preferences::save_appearance(&self.root, value).is_ok() {
                    self.appearance = value.into();
                    self.feedback("Appearance saved");
                } else {
                    self.fail("appearance-save");
                }
            }
            self.wallet_directory_settings(ui, t);
            card(ui, t, 12, |ui| {
                let mut all = self.profile["syncAllWallets"].as_bool().unwrap_or(true);
                let previous = all;
                let sync = &self.node["walletSync"];
                let wide = ui.available_width() >= 500.;
                style::control_row(ui, |ui| {
                    ui.add_enabled_ui(self.busy.is_none() && !self.profile.is_null(), |ui| {
                        if wide {
                            ui.allocate_ui(vec2(ui.available_width() - 225., 34.), |ui| {
                                style::toggle(ui, t, &mut all, "Sync all saved wallets");
                            });
                        } else {
                            style::toggle(ui, t, &mut all, "Sync all saved wallets");
                        }
                    });
                    if all
                        && let Some(total) = sync["backgroundTotal"].as_u64()
                        && total > 0
                    {
                        ui.label(
                            RichText::new(format!(
                                "Other wallets synced: {} of {total}",
                                sync["backgroundSynced"]
                            ))
                            .color(t.quiet),
                        );
                    }
                });
                if all != previous {
                    self.send(
                        "set-sync-all-wallets",
                        Command::Call(
                            json!({"op":"set-sync-all-wallets","enabled":all}),
                            Zeroizing::default(),
                        ),
                    );
                }
                ui.label(RichText::new("Scans this network while Cairn is open with a Public or Trusted connection.").color(t.quiet));
            });
            card(ui, t, 12, |ui| {
                style::toggle(ui, t, &mut self.hidden, "Hide balances and amounts");
                style::control_row(ui, |ui| {
                    ui.label(heading("Lock after inactivity", 13., t.ink));
                    for minutes in [1, 5, 10, 15, 30, 60] {
                        if action(
                            ui,
                            t,
                            &format!("{minutes} min"),
                            None,
                            self.idle_minutes == minutes,
                            vec2(70., 34.),
                        )
                        .clicked()
                        {
                            if crate::preferences::save_auto_lock_minutes(&self.root, minutes)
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
            ui.label(
                RichText::new(format!("Cairn Wallet {}", env!("CARGO_PKG_VERSION")))
                    .color(t.quiet)
                    .size(12.),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiving_qr_tracks_the_visible_address_and_clears_on_removal() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut app = Wallet::new(&ctx, PathBuf::new());
        for address in ["test-address-one", "test-address-two", ""] {
            app.profile["address"] = json!(address);
            cairn_wallet_desktop::headless_frame(&ctx, egui::RawInput::default(), |ui| {
                app.receive(ui, Theme::new(false));
            });
            assert_eq!(
                app.receive_qr.as_ref().map(|(value, _)| value.as_str()),
                (!address.is_empty()).then_some(address)
            );
        }
    }

    #[test]
    fn payment_screens_show_live_totals_but_hide_amounts_in_privacy_mode() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile = json!({"endpoint":"127.0.0.1:49371","name":"Harbor"});
        app.forms.amount = "maximum".into();
        app.forms.recipient = "test recipient".into();
        app.balance = json!({"spendable":"1248099500000"});
        app.request_fee_preview(&ctx);
        app.forms.fee_in_flight = Some(app.forms.fee_draft.clone());
        let quote = json!({"amount":"1248099499985","fee":"15","total":"1248099500000","inputs":1});
        app.apply_fee_preview(Ok(json!({"options":{"standard":quote}})));
        app.reviewed = quote;
        app.reviewed["maximum"] = json!(true);
        app.reviewed["address"] = json!(app.forms.recipient);
        for hidden in [false, true] {
            app.hidden = hidden;
            for page in [Page::Details, Page::Review, Page::Authorize] {
                let output =
                    cairn_wallet_desktop::headless_frame(&ctx, egui::RawInput::default(), |ui| {
                        let t = Theme::new(false);
                        match page {
                            Page::Review => app.review(ui, t),
                            Page::Authorize => app.confirm_send(ui, t),
                            _ => app.send_details(ui, t),
                        }
                    });
                let text = output
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) => Some(text.galley.text()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                if page != Page::Authorize {
                    assert!(text.contains("1 of 256"));
                }
                assert!(text.contains("test recipient"));
                assert_eq!(text.contains("12,480.99499985"), !hidden);
                assert_eq!(text.contains("0.00000015"), !hidden);
                assert_eq!(text.contains("12,480.995"), !hidden);
                assert!(!text.contains("grains"));
            }
        }
    }

    #[test]
    fn maximum_quote_is_invalidated_on_balance_change_and_ignores_old_replies() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        app.profile["endpoint"] = json!("127.0.0.1:4000");
        app.forms.amount = "maximum".into();
        app.balance["spendable"] = json!("200000000");
        app.request_fee_preview(&ctx);
        app.forms.fee_in_flight = Some(app.forms.fee_draft.clone());
        let quote = json!({"options":{"standard":{"amount":"199999999","fee":"1"}}});
        app.apply_fee_preview(Ok(quote.clone()));
        assert_eq!(
            app.money(&app.forms.fee_preview["options"]["standard"], "amount"),
            "1.99999999"
        );
        app.hidden = true;
        assert_eq!(
            app.money(&app.forms.fee_preview["options"]["standard"], "amount"),
            "•••••"
        );
        app.forms.fee_in_flight = Some(app.forms.fee_draft.clone());
        app.balance["spendable"] = json!("100000000");
        app.request_fee_preview(&ctx);
        app.apply_fee_preview(Ok(quote));
        assert!(app.forms.fee_preview.is_null());
    }

    #[test]
    fn saved_node_symbols_show_kind_and_confirmed_status() {
        let mut app = Wallet::new(&egui::Context::default(), PathBuf::new());
        for dark in [false, true] {
            let theme = Theme::new(dark);
            app.node["state"] = json!("connected");
            let (_, color, symbol) = app.node_style(theme, "running", false);
            assert_eq!(color, theme.green);
            assert!(matches!(symbol, Icon::Network));
            let (_, color, symbol) = app.node_style(theme, "stopped", false);
            assert_eq!(color, theme.red);
            assert!(matches!(symbol, Icon::NetworkOff));
            let (_, color, symbol) = app.node_style(theme, "external", false);
            assert_eq!(color, theme.quiet);
            assert!(matches!(symbol, Icon::Lightning));
            let (_, color, symbol) = app.node_style(theme, "external", true);
            assert_eq!(color, theme.green);
            assert!(matches!(symbol, Icon::Lightning));
            app.node["state"] = json!("disconnected");
            let (_, color, symbol) = app.node_style(theme, "external", true);
            assert_eq!(color, theme.red);
            assert!(matches!(symbol, Icon::LightningOff));
        }
    }

    #[test]
    fn fallback_metadata_belongs_to_the_connected_endpoint_on_the_current_network() {
        let mut app = Wallet::new(&egui::Context::default(), PathBuf::new());
        app.network = "testnet".into();
        app.node = json!({"state":"connected","endpoint":"192.0.2.3:39371","usingFallback":true});
        let mut row = json!({"state":"external","network":"testnet","endpoint":"192.0.2.2:39371","active":true});
        let theme = Theme::new(false);
        assert_eq!(app.card_status(theme, &row).0, "Preferred node");
        assert!(!app.live_node(&row));
        row["endpoint"] = app.node["endpoint"].clone();
        row["active"] = json!(false);
        assert_eq!(app.card_status(theme, &row).0, "Connected · Backup");
        assert!(app.live_node(&row));
        row["network"] = json!("mainnet");
        assert!(!app.live_node(&row));
    }
}
