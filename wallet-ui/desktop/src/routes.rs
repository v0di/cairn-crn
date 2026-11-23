use super::*;
use std::path::Path;

#[derive(Default)]
pub(super) struct Forms {
    wallet_mode: Option<Setup>,
    wallet_file: Option<PathBuf>,
    wallet_name: String,
    node_name: String,
    invitation: String,
    examined_code: Zeroizing<String>,
    examined_node: Value,
    published_code: Zeroizing<String>,
    invite_deadline: u64,
    pub(super) recipient: String,
    pub(super) amount: String,
    pub(super) outgoing: Value,
    scan: String,
    scan_node: bool,
    pub(super) notices: Value,
    pub(super) detail: Value,
    pub(super) direction: usize,
    pub(super) search: String,
    sensitive: Option<(String, String, bool)>,
    pub(super) feedback: Option<(Instant, &'static str)>,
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
        self.search.zeroize();
        self.scan.zeroize();
        self.invitation.zeroize();
        self.examined_code.zeroize();
        self.published_code.zeroize();
        self.examined_node = Value::Null;
        self.sensitive = None;
    }
}

impl Wallet {
    pub(super) fn transaction(&mut self, ui: &mut Ui, t: Theme) {
        let row = self.forms.detail.clone();
        Self::limited(ui, 760., |ui| {
            if action(ui, t, "Activity", Some(Icon::Back), false, vec2(109., 38.)).clicked() {
                self.nav_to(Page::Activity);
            }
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
                    self.data_row(ui, t, "Network fee", &self.money(&row, "fee"), true);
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
        self.generation = self.generation.wrapping_add(1);
        self.clear_private();
        self.profile = Value::Null;
        self.node = Value::Null;
        self.forms.wallet_mode = None;
        self.forms.wallet_file = None;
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
        if page == Page::Inbox {
            self.call("notifications", json!({"op":"notifications"}));
        }
        if page == Page::Network && self.node.is_null() {
            self.call("node-status", json!({"op":"node-status"}));
        }
    }

    pub(super) fn apply_route_reply(&mut self, kind: &str, value: Value) {
        match kind {
            "prepare" => {
                if value["funding"].is_object() {
                    self.error = if value["funding"]["singlePayment"].is_string() {
                        "wallet-input-limit"
                    } else {
                        "insufficient-funds"
                    }
                    .into();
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
            "inspect-invitation" => self.forms.examined_node = value,
            "pair-node" | "local-node" | "use-node" | "remove-node" => {
                self.forms.clear_private();
                self.reviewed = Value::Null;
                self.balance = Value::Null;
                self.activity = Value::Null;
                self.contact = None;
                self.profile = value;
                self.node = Value::Null;
                self.next_refresh = Instant::now();
                self.feedback(if kind == "pair-node" {
                    "Node paired"
                } else {
                    "Node list updated"
                });
            }
            "node-test" => self.feedback("Saved node verified"),
            "issue-invitation" => {
                self.forms.published_code =
                    Zeroizing::new(str_field(&value, "invitation").to_owned());
                self.forms.invite_deadline = value["expires"].as_u64().unwrap_or_default();
            }
            "scan-file" => self.forms.scan = str_field(&value, "payload").to_owned(),
            "validate-address" => {
                self.reviewed = Value::Null;
                self.forms.recipient = str_field(&value, "address").to_owned();
                self.forms.scan.zeroize();
                self.page = Page::Details;
                self.call("cancel", json!({"op":"cancel"}));
            }
            "backup" => {
                self.forms.sensitive = None;
                self.feedback("Encrypted backup saved");
            }
            "rename-wallet" | "rename-node" => {
                self.profile = value;
                self.feedback("Name saved");
            }
            "notifications" | "read-notifications" => self.forms.notices = value,
            "history" => self.activity = value,
            _ => {}
        }
    }

    fn feedback(&mut self, label: &'static str) {
        self.forms.feedback = Some((Instant::now(), label));
    }

    pub(super) fn inline_error(&self, ui: &mut Ui, t: Theme) {
        if !self.error.is_empty() {
            style::signal(ui, t, public_error(&self.error), t.red, 13.);
        }
        if self
            .busy
            .is_some_and(|kind| !matches!(kind, "wallet-view" | "node-status"))
        {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Working…").color(t.quiet));
            });
        }
    }

    fn edit(ui: &mut Ui, t: Theme, label: &str, placeholder: &str, text: &mut String, multi: bool) {
        ui.label(heading(label, 13., t.ink));
        if multi {
            ui.add(
                egui::TextEdit::multiline(text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .hint_text(placeholder)
                    .font(FontId::monospace(13.)),
            );
        } else {
            ui.add_sized(
                vec2(ui.available_width(), 39.),
                egui::TextEdit::singleline(text).hint_text(placeholder),
            );
        }
    }

    fn limited(ui: &mut Ui, width: f32, body: impl FnOnce(&mut Ui)) {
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
                    self.inline_error(ui, t);
                    ui.horizontal_wrapped(|ui| {
                        if (action(ui, t, "Continue", Some(Icon::Arrow), true, vec2(107., 42.))
                            .clicked()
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
                                self.error = "choose-wallet-file".into();
                            }
                        }
                        if action(ui, t, "Back", Some(Icon::Back), false, vec2(84., 42.)).clicked()
                        {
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
                        Icon::Arrow,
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
                    if action(
                        ui,
                        t,
                        "Use wallet",
                        Some(Icon::Wallet),
                        false,
                        vec2(105., 39.),
                    )
                    .clicked()
                    {
                        self.call("select-wallet", json!({"op":"select-wallet","id":id}));
                    }
                    if row["active"] == true && !self.locked() {
                        if action(ui, t, "Back up", None, false, vec2(87., 39.)).clicked() {
                            self.begin_wallet_dialog(id, str_field(row, "name"), false);
                        }
                        if action(ui, t, "Lock", Some(Icon::Lock), false, vec2(78., 39.)).clicked()
                        {
                            self.lock_wallet();
                        }
                    }
                    if action(ui, t, "Remove from list", None, false, vec2(126., 39.)).clicked() {
                        self.begin_wallet_dialog(id, str_field(row, "name"), true);
                    }
                });
            });
        }
        ui.separator();
        self.setup(ui, t);
        self.inline_error(ui, t);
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
                .corner_radius(12)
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
                self.inline_error(ui, t);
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
        Self::limited(ui, 900., |ui| {
            ui.label(heading("Network and nodes", 23., t.ink));
            ui.horizontal_wrapped(|ui| {
                for name in ["mainnet", "testnet", "regtest"] {
                    if action(
                        ui,
                        t,
                        network_name(name),
                        None,
                        self.network == name,
                        vec2(92., 39.),
                    )
                    .clicked()
                    {
                        self.switch(name.into());
                    }
                }
                if action(
                    ui,
                    t,
                    "Reconnect",
                    Some(Icon::Network),
                    false,
                    vec2(112., 39.),
                )
                .clicked()
                {
                    self.call("reconnect", json!({"op":"reconnect"}));
                }
            });
            self.connection(ui, t);
            let nodes = self.profile["nodes"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for row in &nodes {
                card(ui, t, 16, |ui| {
                    ui.label(heading(str_field(row, "name"), 17., t.ink));
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            str_field(row, "endpoint"),
                            if row["active"] == true {
                                "Active node"
                            } else {
                                network_name(&self.network)
                            }
                        ))
                        .monospace()
                        .color(t.quiet),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (label, op) in [
                            ("Test connection", "test-node"),
                            ("Use this node", "use-node"),
                            ("Remove", "remove-node"),
                        ] {
                            if action(ui, t, label, None, false, vec2(110., 35.)).clicked() {
                                self.call(
                                    if op == "test-node" {
                                        "node-test"
                                    } else if op == "use-node" {
                                        "use-node"
                                    } else {
                                        "remove-node"
                                    },
                                    json!({"op":op,"id":row["id"]}),
                                );
                            }
                        }
                        if row["local"] == true
                            && row["active"] == true
                            && action(
                                ui,
                                t,
                                "Pair my phone",
                                Some(Icon::Scan),
                                false,
                                vec2(132., 35.),
                            )
                            .clicked()
                        {
                            self.call("issue-invitation", json!({"op":"issue-invitation"}));
                        }
                    });
                });
            }
            if !self.forms.published_code.is_empty() {
                let remaining = self.forms.invite_deadline.saturating_sub(cairn_rust::now());
                if remaining == 0 {
                    self.forms.published_code.zeroize();
                } else {
                    card(ui, t, 17, |ui| {
                        ui.label(heading("Pair a phone", 18., t.ink));
                        ui.label(format!("Expires in {remaining} seconds"));
                        qr::show(ui, &self.forms.published_code);
                        if action(ui, t, "Hide code", None, false, vec2(94., 35.)).clicked() {
                            self.forms.published_code.zeroize();
                        }
                    });
                }
            }
            card(ui, t, 18, |ui| {
                ui.label(heading("Add a node", 18., t.ink));
                Self::edit(
                    ui,
                    t,
                    "Node name",
                    "e.g. Office node",
                    &mut self.forms.node_name,
                    false,
                );
                ui.horizontal_wrapped(|ui| {
                    if action(
                        ui,
                        t,
                        "Pair by QR",
                        Some(Icon::Scan),
                        false,
                        vec2(116., 38.),
                    )
                    .clicked()
                    {
                        self.forms.scan_node = true;
                        self.forms.scan.zeroize();
                        self.nav_to(Page::Scan);
                    }
                    if action(
                        ui,
                        t,
                        "Choose local profile",
                        Some(Icon::Wallet),
                        false,
                        vec2(159., 38.),
                    )
                    .clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        let name = self.forms.node_name.trim();
                        self.send(
                            "local-node",
                            Command::LocalNode(
                                if name.is_empty() {
                                    "Local node".into()
                                } else {
                                    name.into()
                                },
                                path,
                            ),
                        );
                    }
                });
                Self::edit(
                    ui,
                    t,
                    "Pairing invitation",
                    "Paste an invitation issued by a Cairn node",
                    &mut self.forms.invitation,
                    true,
                );
                if action(ui, t, "Review node", None, false, vec2(118., 39.)).clicked() {
                    self.inspect_invite();
                }
                if self.forms.examined_node.is_object()
                    && self.forms.invitation.trim() == self.forms.examined_code.as_str()
                {
                    ui.separator();
                    ui.label(heading("Review node", 17., t.ink));
                    for (title, key) in [
                        ("Endpoint", "address"),
                        ("Network", "network"),
                        ("Identity fingerprint", "fingerprint"),
                    ] {
                        ui.label(RichText::new(title).color(t.quiet));
                        ui.add(
                            egui::Label::new(
                                RichText::new(str_field(&self.forms.examined_node, key))
                                    .monospace(),
                            )
                            .wrap()
                            .selectable(true),
                        );
                    }
                    if action(
                        ui,
                        t,
                        "Pair node",
                        Some(Icon::Network),
                        true,
                        vec2(112., 42.),
                    )
                    .clicked()
                    {
                        let name = self.forms.node_name.trim();
                        self.call("pair-node",json!({"op":"pair-node","name":if name.is_empty(){"Paired node"}else{name},"invitation":self.forms.examined_code.as_str()}));
                    }
                }
                self.inline_error(ui, t);
            });
        });
    }

    fn inspect_invite(&mut self) {
        if self.busy.is_some() {
            return;
        }
        self.forms.examined_node = Value::Null;
        self.forms.examined_code = Zeroizing::new(self.forms.invitation.trim().to_owned());
        self.call(
            "inspect-invitation",
            json!({"op":"inspect-invitation","invitation":self.forms.examined_code.as_str()}),
        );
    }

    pub(super) fn scanning(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 690., |ui| {
            card(ui, t, 24, |ui| {
                ui.label(heading(
                    if self.forms.scan_node {
                        "Pair a node"
                    } else {
                        "Scan payment QR"
                    },
                    23.,
                    t.ink,
                ));
                ui.label(
                    RichText::new("Open a PNG or JPEG QR image, or paste the decoded text.")
                        .color(t.quiet),
                );
                if action(
                    ui,
                    t,
                    "Open QR image",
                    Some(Icon::Scan),
                    false,
                    vec2(135., 41.),
                )
                .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("QR image", &["png", "jpg", "jpeg"])
                        .pick_file()
                {
                    self.send("scan-file", Command::ScanImage(path));
                }
                Self::edit(
                    ui,
                    t,
                    "Decoded text",
                    "Recipient address or node invitation",
                    &mut self.forms.scan,
                    true,
                );
                if action(
                    ui,
                    t,
                    if self.forms.scan_node {
                        "Review node"
                    } else {
                        "Use recipient"
                    },
                    Some(Icon::Arrow),
                    true,
                    vec2(136., 42.),
                )
                .clicked()
                {
                    if self.forms.scan_node {
                        self.forms.invitation = self.forms.scan.trim().to_owned();
                        self.forms.scan.zeroize();
                        self.page = Page::Network;
                        self.inspect_invite();
                    } else {
                        self.call(
                            "validate-address",
                            json!({"op":"validate-address","address":self.forms.scan.trim()}),
                        );
                    }
                }
                self.inline_error(ui, t);
            })
        });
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
            card(ui, t, 24, |ui| {
                ui.label(heading("Enter payment details", 23., t.ink));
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
                if action(
                    ui,
                    t,
                    "Scan recipient",
                    Some(Icon::Scan),
                    false,
                    vec2(123., 36.),
                )
                .clicked()
                {
                    self.forms.scan_node = false;
                    self.forms.scan.zeroize();
                    self.nav_to(Page::Scan);
                }
                Self::edit(
                    ui,
                    t,
                    "Amount in CRN",
                    "0.00",
                    &mut self.forms.amount,
                    false,
                );
                self.inline_error(ui, t);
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
                    "Review payment",
                    Some(Icon::Arrow),
                    true,
                    vec2(157., 44.),
                )
                .clicked()
                {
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
                self.inline_error(ui, t);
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
                    if action(
                        ui,
                        t,
                        "Back to review",
                        Some(Icon::Back),
                        false,
                        vec2(127., 44.),
                    )
                    .clicked()
                    {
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
                self.inline_error(ui, t);
            })
        });
    }

    pub(super) fn receive(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 692., |ui| {
            card(ui, t, 24, |ui| {
                let address = str_field(&self.profile, "address").to_owned();
                ui.label(heading("Receiving address", 22., t.ink));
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
                    qr::show(ui, &address);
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
                            self.error = "address-file".into();
                        }
                    }
                });
                self.inline_error(ui, t);
            })
        });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, t: Theme) {
        Self::limited(ui, 710., |ui| {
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
                                self.error = "appearance-save".into();
                            }
                        }
                    }
                });
            });
            card(ui, t, 20, |ui| {
                ui.label(heading("Privacy and security", 18., t.ink));
                ui.checkbox(&mut self.hidden, "Hide balances and amounts");
                ui.label(
                    RichText::new("Cairn locks the wallet when the window is minimized.")
                        .color(t.quiet),
                );
                if action(
                    ui,
                    t,
                    "Manage wallets",
                    Some(Icon::Wallet),
                    false,
                    vec2(137., 38.),
                )
                .clicked()
                {
                    self.nav_to(Page::Wallets);
                }
            });
            card(ui, t, 20, |ui| {
                ui.label(heading("Network and notifications", 18., t.ink));
                if action(
                    ui,
                    t,
                    "Network details",
                    Some(Icon::Network),
                    false,
                    vec2(148., 38.),
                )
                .clicked()
                {
                    self.nav_to(Page::Network);
                }
                if action(
                    ui,
                    t,
                    "Notifications",
                    Some(Icon::Bell),
                    false,
                    vec2(126., 38.),
                )
                .clicked()
                {
                    self.nav_to(Page::Inbox);
                }
            });
            card(ui, t, 20, |ui| {
                ui.label(heading("About CAIRN", 18., t.ink));
                ui.label(format!(
                    "Wallet {} · Rust core 0.3.0",
                    env!("CARGO_PKG_VERSION")
                ));
            });
            self.inline_error(ui, t);
        });
    }

    pub(super) fn inbox(&mut self, ui: &mut Ui, t: Theme) {
        ui.label(heading("Notifications", 24., t.ink));
        let notices = self.forms.notices["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if notices.is_empty() {
            ui.label(RichText::new("No notifications yet.").color(t.quiet));
        }
        for event in notices {
            card(ui, t, 15, |ui| {
                ui.label(heading(
                    str_field(&event, "title"),
                    16.,
                    if event["read"] == true {
                        t.quiet
                    } else {
                        t.ink
                    },
                ));
                ui.label(
                    RichText::new(date(event["time"].as_u64(), true).unwrap_or_default())
                        .color(t.quiet),
                );
            });
        }
        if action(
            ui,
            t,
            "Mark all as read",
            Some(Icon::Check),
            false,
            vec2(151., 39.),
        )
        .clicked()
        {
            self.call("read-notifications", json!({"op":"read-notifications"}));
        }
    }
}
