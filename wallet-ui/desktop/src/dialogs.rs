use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthDialog {
    Lock,
    Unlock,
    Switch,
    RetryPayment,
}

#[derive(Default)]
pub(super) struct RemoteNodeForm {
    name: String,
    address: String,
    fingerprint: String,
    confirmed_change: bool,
    connection_mode: usize,
}

enum LocalNodeChoice {
    Create,
    Open,
}

impl Wallet {
    pub(super) fn notice(&mut self, text: String, error: bool) {
        self.notice = Some((Instant::now(), text, error));
    }

    pub(super) fn feedback(&mut self, text: &str) {
        self.notice(text.into(), false);
    }

    pub(super) fn fail(&mut self, code: &str) {
        self.error = code.into();
        self.notice(public_error(code).into(), true);
    }

    pub(super) fn toast(&self, ctx: &egui::Context, t: Theme) {
        let Some((start, text, error)) = &self.notice else {
            return;
        };
        let age = start.elapsed().as_secs_f32();
        if age >= 6. {
            return;
        }
        egui::Area::new(egui::Id::unique("system-message"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0., -13.))
            .order(egui::Order::Tooltip)
            .interactable(false)
            .show(ctx, |ui| {
                t.apply(ui);
                ui.set_opacity((6. - age).clamp(0., 1.));
                ui.set_max_width((ctx.content_rect().width() - 34.).min(525.));
                egui::Frame::new()
                    .fill(t.paper)
                    .stroke(Stroke::new(1., t.line))
                    .corner_radius(style::CARD_RADIUS)
                    .inner_margin(Margin::symmetric(12, 7))
                    .show(ui, |ui| {
                        style::signal(ui, t, text, if *error { t.red } else { t.green }, 13.);
                    });
            });
        if age > 5. {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_secs_f32(5. - age));
        }
    }

    pub(super) fn open_auth(&mut self, dialog: AuthDialog) {
        self.password.zeroize();
        self.reveal = false;
        self.error.clear();
        self.focus_password = matches!(dialog, AuthDialog::Unlock | AuthDialog::RetryPayment);
        self.auth = Some(dialog);
    }

    pub(super) fn select_saved_wallet(&mut self, id: &str) {
        if id == str_field(&self.profile, "walletId") {
            if self.locked() {
                self.open_auth(AuthDialog::Unlock);
            } else {
                self.auth = None;
            }
        } else if self.busy.is_none() {
            self.call("select-wallet", json!({"op":"select-wallet","id":id}));
        }
    }

    pub(super) fn dismiss_auth(&mut self) {
        if self.auth == Some(AuthDialog::Unlock) && self.page_needs_unlock() {
            self.nav_to(Page::Network);
        }
        self.auth = None;
        self.password.zeroize();
        self.reveal = false;
        self.focus_password = false;
    }

    pub(super) fn open_phone_details(&mut self, id: &str, network: &str) {
        if self.busy.is_none() {
            self.phone_details = true;
            self.error.clear();
            self.phone_target = Some((id.into(), network.into()));
            self.phone_address.clear();
            self.phone_fingerprint.clear();
            self.phone_code.clear();
            self.phone_qr = None;
            self.send("phone-info", Command::PhoneInfo(id.into(), network.into()));
        }
    }

    pub(super) fn close_phone_details(&mut self) {
        self.phone_details = false;
        self.phone_target = None;
        self.phone_address.clear();
        self.phone_fingerprint.clear();
        self.phone_code.clear();
        self.phone_qr = None;
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context, t: Theme) {
        if self.phone_details {
            self.phone_details_dialog(ctx, t);
        } else if self.auth.is_some() {
            self.auth_dialog(ctx, t);
        } else if self.remote_form.is_some() {
            self.remote_node_dialog(ctx, t);
        } else if self.local_node_picker {
            self.local_node_dialog(ctx, t);
        } else if self.node_rename.is_some() {
            self.node_rename_dialog(ctx, t);
        } else if self.node_detail.is_some() {
            self.node_detail_dialog(ctx, t);
        } else if self.sync_open {
            let response = style::dialog(ctx, t, "chain-synchronization", 355., |ui| {
                ui.label(heading("Chain synchronization", 22., t.ink));
                self.connection_details(ui, t);
                let phase = super::node_view::sync_label(&self.node);
                if phase == Some("Peers checked") {
                    ui.label("Connected peers offered no further blocks.");
                } else if phase.is_none() {
                    ui.label("Synchronization information is unavailable.");
                }
                if let Some(progress) = self.node["chain"]["sync"]["lastProgress"].as_u64() {
                    self.data_row(
                        ui,
                        t,
                        "Last chain progress",
                        &super::model::last_contact(Some(progress)),
                        false,
                    );
                }
                action(ui, t, "Close", None, false, vec2(92., 36.)).clicked()
            });
            if response.inner || response.should_close() {
                self.sync_open = false;
            }
        } else if self.traffic_open {
            let response = style::dialog(ctx, t, "transfer-activity", 300., |ui| {
                ui.label(heading("Transfer activity", 22., t.ink));
                ui.label(crate::node_view::traffic_status(&self.node));
                action(ui, t, "Close", None, false, vec2(92., 36.)).clicked()
            });
            if response.inner || response.should_close() {
                self.traffic_open = false;
            }
        } else if self.forms.detail_open {
            let response = style::dialog(ctx, t, "transaction-detail", 440., |ui| {
                self.transaction(ui, t);
                action(ui, t, "Close", None, false, vec2(95., 38.)).clicked()
            });
            if response.inner || response.should_close() {
                self.forms.detail_open = false;
            }
        } else if self.forms.add_wallet {
            let response = style::dialog(ctx, t, "add-wallet", 312., |ui| self.setup(ui, t));
            if (response.inner || response.should_close()) && self.busy.is_none() {
                self.forms.add_wallet = false;
                self.pending_network = None;
                self.forms.reset_setup();
                self.password.zeroize();
                self.reveal = false;
            }
        } else {
            self.wallet_dialog(ctx, t);
            self.operator_windows(ctx, t);
        }
    }

    fn local_node_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let response = style::dialog(ctx, t, "connect-local-node", 328., |ui| {
            ui.label(heading("Connect to a local node", 22., t.ink));
            let mut choice = None;
            ui.add_enabled_ui(self.busy.is_none(), |ui| {
                ui.add_space(8.);
                let width = ui.available_width();
                if action(
                    ui,
                    t,
                    "Create node",
                    Some(Icon::Plus),
                    true,
                    vec2(width, 38.),
                )
                .clicked()
                {
                    choice = Some(LocalNodeChoice::Create);
                }
                ui.label(RichText::new("Configure a new node on this computer").color(t.quiet));
                ui.add_space(6.);
                if action(
                    ui,
                    t,
                    "Open local profile",
                    Some(Icon::Folder),
                    false,
                    vec2(width, 38.),
                )
                .clicked()
                {
                    choice = Some(LocalNodeChoice::Open);
                }
                ui.label(
                    RichText::new("Save an existing node folder for later use").color(t.quiet),
                );
            });
            ui.add_space(8.);
            let closed = action(ui, t, "Cancel", None, false, vec2(92., 34.)).clicked();
            (choice, closed)
        });
        if response.inner.1 || response.should_close() {
            self.local_node_picker = false;
            return;
        }
        match response.inner.0 {
            Some(LocalNodeChoice::Create) => {
                self.local_node_picker = false;
                self.node_options = Some(NodeOptions::new(&self.root, &self.network));
            }
            Some(LocalNodeChoice::Open) => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.local_node_picker = false;
                    self.send("save-local-profile", Command::SaveLocalProfile(path));
                }
            }
            None => {}
        }
    }

    pub(super) fn open_remote_form(&mut self) {
        if self.busy.is_none() {
            self.error.clear();
            self.remote_form = Some(RemoteNodeForm::default());
        }
    }

    fn remote_node_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let mut unlock_identity = false;
        let Some(form) = &mut self.remote_form else {
            return;
        };
        let busy = self.busy.is_some();
        let require_confirmation = self.error == "node-trust-confirmation";
        let panel = style::dialog(ctx, t, "connect-external-node", 436., |ui| {
            ui.label(heading("Connect to wallet endpoint", 22., t.ink));
            ui.label(
                RichText::new(format!("Wallet endpoint · {}", network_name(&self.network)))
                    .color(t.quiet),
            );
            let mut changed = false;
            ui.add_enabled_ui(!busy, |ui| {
                for (label, value, hint, limit) in [
                    ("Node address", &mut form.address, "192.0.2.1:39491", 262),
                    ("Node name", &mut form.name, "Optional", 48),
                    (
                        "Node identity fingerprint",
                        &mut form.fingerprint,
                        "128 hexadecimal characters",
                        128,
                    ),
                ] {
                    ui.add_space(5.);
                    ui.label(label);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(value)
                                .hint_text(hint)
                                .char_limit(limit)
                                .desired_width(ui.available_width()),
                        )
                        .changed();
                }
                egui::ComboBox::from_id_salt("wallet-connection-mode")
                    .selected_text(["Public network", "Trusted node only", "Authorized node"][form.connection_mode])
                    .show_ui(ui, |ui| {
                        for (index, label) in ["Public network", "Trusted node only", "Authorized node"].iter().enumerate() {
                            changed |= ui.selectable_value(&mut form.connection_mode, index, *label).changed();
                        }
                    });
                if form.connection_mode != 2 {
                    let explanation = if form.connection_mode == 1 {
                        "Use only this node. It supplies the filters used to find wallet transactions."
                    } else {
                        "Verify the chain locally and compare filters from multiple wallet-sync nodes."
                    };
                    ui.label(RichText::new(explanation).color(t.quiet));
                }
                if changed {
                    form.confirmed_change = false;
                }
                if require_confirmation && !changed {
                    ui.checkbox(
                        &mut form.confirmed_change,
                        "I verified the new trust details with the operator",
                    );
                }
            });
            if busy {
                ui.spinner();
                ui.label("Verifying the node’s identity and chain…");
            } else if !self.error.is_empty() && !changed {
                style::signal(ui, t, public_error(&self.error), t.red, 13.);
            }
            if form.connection_mode == 2 && !self.profile["connectionIdentity"].is_null() {
                ui.label(heading("Wallet connection identity", 12., t.quiet));
                if style::copy_value(
                    ui,
                    t,
                    str_field(&self.profile, "connectionIdentity"),
                    "Copy wallet connection identity",
                ) {
                    self.notice =
                        Some((Instant::now(), "Connection identity copied".into(), false));
                }
            }
            if form.connection_mode == 2 && !self.identity_ready {
                ui.label("The node operator must authorize your wallet connection identity.");
                ui.label("Connection identity password");
                let password = ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(true)
                        .char_limit(1024)
                        .desired_width(ui.available_width()),
                );
                clear_password_undo(ui, password.id);
                unlock_identity = ui
                    .add_enabled_ui(!busy && !self.password.is_empty(), |ui| {
                        action(
                            ui,
                            t,
                            "Unlock or create identity",
                            None,
                            false,
                            vec2(155., 36.),
                        )
                    })
                    .inner
                    .clicked();
            }
            style::control_row(ui, |ui| {
                let can_connect = !busy
                    && (form.connection_mode != 2 || self.identity_ready)
                    && !form.address.trim().is_empty()
                    && form.fingerprint.trim().len() == 128
                    && (!require_confirmation || form.confirmed_change || changed);
                let connect = ui
                    .add_enabled_ui(can_connect, |ui| {
                        action(
                            ui,
                            t,
                            if require_confirmation && !changed {
                                "Update trust and connect"
                            } else {
                                "Connect"
                            },
                            None,
                            true,
                            vec2(106., 38.),
                        )
                    })
                    .inner
                    .clicked();
                let cancel = ui
                    .add_enabled_ui(!busy, |ui| {
                        action(ui, t, "Cancel", None, false, vec2(88., 38.))
                    })
                    .inner
                    .clicked();
                (connect, cancel, changed)
            })
            .inner
        });
        if panel.inner.2 {
            self.error.clear();
        }
        if unlock_identity {
            self.authorize("connection-identity", json!({"op":"connection-identity"}));
        } else if panel.inner.0 {
            let name = form.name.trim();
            let operation = if require_confirmation && form.confirmed_change {
                "replace-node-trust"
            } else {
                "connect-node"
            };
            let request = json!({"op":operation,"name":if name.is_empty() {"Wallet endpoint"} else {name},
                "address":form.address.trim(),"fingerprint":form.fingerprint.trim(),
                "mode":(["public","trusted","authorized"][form.connection_mode])});
            form.confirmed_change = false;
            self.call("connect-node", request);
        } else if !busy && (panel.inner.1 || panel.should_close()) {
            self.remote_form = None;
            self.password.zeroize();
            self.error.clear();
        }
    }

    fn phone_details_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let response = style::dialog(ctx, t, "phone-connection-details", 345., |ui| {
            style::control_row(ui, |ui| {
                ui.label(heading("Wallet connection details", 20., t.ink));
                if let Some((_, network)) = &self.phone_target {
                    ui.label(
                        RichText::new(network_name(network))
                            .size(12.)
                            .color(t.quiet),
                    );
                }
            });
            let has_endpoint = !self.phone_address.is_empty();
            if has_endpoint {
                ui.add_space(4.);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    for (label, value, hint, feedback) in [
                        (
                            "Wallet endpoint",
                            &self.phone_address,
                            "Copy node address",
                            "Node address copied",
                        ),
                        (
                            "Node identity fingerprint",
                            &self.phone_fingerprint,
                            "Copy node identity fingerprint",
                            "Fingerprint copied",
                        ),
                    ] {
                        ui.label(heading(label, 12., t.quiet));
                        if !value.is_empty() && style::copy_value(ui, t, value, hint) {
                            self.notice = Some((Instant::now(), feedback.into(), false));
                        }
                    }
                });
                if let Some(texture) = &self.phone_qr {
                    qr::show(ui, texture);
                }
            } else if self.busy == Some("phone-info") {
                ui.spinner();
            } else if !self.error.is_empty() {
                ui.label(public_error(&self.error));
            }
            ui.add_space(4.);
            let (toggle, close) = style::control_row(ui, |ui| {
                let toggle = has_endpoint
                    && action(
                        ui,
                        t,
                        if self.phone_qr.is_some() {
                            "Hide QR"
                        } else {
                            "Show QR"
                        },
                        Some(Icon::Scan),
                        false,
                        vec2(94., 34.),
                    )
                    .clicked();
                let close = action(ui, t, "Close", None, false, vec2(70., 34.)).clicked();
                (toggle, close)
            })
            .inner;
            if toggle {
                if self.phone_qr.is_some() {
                    self.phone_qr = None;
                } else {
                    let code = qr::encode(&self.phone_code);
                    match code {
                        Ok(image) => {
                            self.phone_qr = Some(ctx.load_texture(
                                "connection QR",
                                image,
                                egui::TextureOptions::NEAREST,
                            ))
                        }
                        Err(_) => self.fail("qr-encode"),
                    }
                }
            }
            close
        });
        if response.inner || response.should_close() {
            self.close_phone_details();
        }
    }

    fn auth_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some(state) = self.auth else {
            return;
        };
        let modal = match state {
            AuthDialog::Lock => "wallet-lock-confirmation",
            AuthDialog::Unlock => "wallet-unlock",
            AuthDialog::Switch => "wallet-session",
            AuthDialog::RetryPayment => "retry-payment",
        };
        let width = if state == AuthDialog::Switch {
            420.
        } else {
            392.
        };
        let response = style::dialog(ctx, t, modal, width, |ui| {
            if state == AuthDialog::Unlock {
                self.mark(ui, 66.);
                ui.add_space(6.);
            }
            let label = match state {
                AuthDialog::Lock => "Lock this wallet?",
                AuthDialog::Unlock => "Unlock wallet",
                AuthDialog::Switch => "Choose wallet",
                AuthDialog::RetryPayment => "Retry signed payment",
            };
            let title_size = if state == AuthDialog::Switch {
                23.
            } else {
                27.
            };
            ui.label(heading(label, title_size, t.ink));
            let identity = if state == AuthDialog::Switch {
                network_name(&self.network).into()
            } else {
                format!(
                    "{} · {}",
                    str_field(&self.profile, "name"),
                    network_name(&self.network)
                )
            };
            ui.label(RichText::new(identity).color(t.quiet));
            match state {
                AuthDialog::Lock => {
                    ui.label("Locking hides your wallet data and clears your payment draft.");
                    if action(
                        ui,
                        t,
                        "Lock wallet",
                        Some(Icon::Lock),
                        true,
                        vec2(136., 42.),
                    )
                    .clicked()
                    {
                        self.lock_wallet();
                    }
                }
                AuthDialog::Unlock => {
                    let enabled = self.busy.is_none() && !self.password.is_empty();
                    let entered = self.password_field(ui, t, true);
                    let unlocking = self.busy == Some("unlock");
                    if !self.error.is_empty() && !unlocking {
                        style::signal(ui, t, public_error(&self.error), t.red, 13.);
                    }
                    if (ui
                        .add_enabled_ui(enabled, |ui| {
                            action(
                                ui,
                                t,
                                if unlocking {
                                    "Verifying…"
                                } else {
                                    "Unlock wallet"
                                },
                                None,
                                true,
                                vec2(ui.available_width(), 42.),
                            )
                        })
                        .inner
                        .clicked()
                        || entered)
                        && self.busy.is_none()
                        && !self.password.is_empty()
                    {
                        self.authorize("unlock", json!({"op":"unlock"}));
                    }
                }
                AuthDialog::Switch => {
                    if !self.error.is_empty() {
                        style::signal(ui, t, public_error(&self.error), t.red, 13.);
                    }
                    return ui
                        .add_enabled_ui(self.busy.is_none(), |ui| self.wallet_management(ui, t))
                        .inner;
                }
                AuthDialog::RetryPayment => {
                    let entered = self.password_field(ui, t, true);
                    if !self.error.is_empty() {
                        style::signal(ui, t, public_error(&self.error), t.red, 13.);
                    }
                    let enabled = self.busy.is_none() && !self.password.is_empty();
                    let clicked = ui
                        .add_enabled_ui(enabled, |ui| {
                            action(
                                ui,
                                t,
                                "Authorize retry",
                                None,
                                true,
                                vec2(ui.available_width(), 42.),
                            )
                        })
                        .inner
                        .clicked();
                    if enabled && (entered || clicked) {
                        self.authorize(
                            "rebroadcast",
                            json!({"op":"rebroadcast","txid":self.forms.outgoing["txid"]}),
                        );
                    }
                }
            }
            let close_text = if state == AuthDialog::Unlock && self.page_needs_unlock() {
                "Continue to Network"
            } else {
                "Close"
            };
            action(ui, t, close_text, None, false, vec2(90., 35.)).clicked()
        });
        if (response.inner || response.should_close())
            && !matches!(self.busy, Some("unlock" | "select-wallet" | "lock"))
        {
            self.dismiss_auth();
        }
    }
}
