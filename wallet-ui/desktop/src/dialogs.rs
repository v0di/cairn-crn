use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthDialog {
    Lock,
    Locked,
    Unlock,
    Switch,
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
        self.focus_password = dialog == AuthDialog::Unlock;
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
            self.clear_private();
            self.open_auth(AuthDialog::Unlock);
            self.call("select-wallet", json!({"op":"select-wallet","id":id}));
        }
    }

    pub(super) fn begin_pairing(&mut self, id: &str, network: &str) {
        if self.busy.is_none() {
            self.pairing = true;
            self.error.clear();
            self.pairing_target = Some((id.into(), network.into()));
            self.pairing_address.clear();
            self.pairing_qr = None;
            self.pairing_expires = 0;
            self.send(
                "issue-invitation",
                Command::InviteNode(id.into(), network.into()),
            );
        }
    }

    pub(super) fn close_pairing(&mut self) {
        self.pairing = false;
        self.pairing_target = None;
        self.pairing_address.clear();
        self.pairing_qr = None;
        self.pairing_expires = 0;
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context, t: Theme) {
        if self.pairing {
            self.pairing_dialog(ctx, t);
        } else if self.auth.is_some() {
            self.auth_dialog(ctx, t);
        } else if self.node_rename.is_some() {
            self.node_rename_dialog(ctx, t);
        } else if self.node_detail.is_some() {
            self.node_detail_dialog(ctx, t);
        } else if self.forms.detail_open {
            let response = style::dialog(ctx, t, "transaction-detail", 440., |ui| {
                self.transaction(ui, t);
                action(ui, t, "Close", None, false, vec2(95., 38.)).clicked()
            });
            if response.inner || response.should_close() {
                self.forms.detail_open = false;
            }
        } else if self.forms.add_wallet {
            let response = style::dialog(ctx, t, "add-wallet", 416., |ui| {
                self.setup(ui, t);
                action(ui, t, "Close", None, false, vec2(92., 37.)).clicked()
            });
            if (response.inner || response.should_close()) && self.busy.is_none() {
                self.forms.add_wallet = false;
                self.forms.reset_setup();
                self.password.zeroize();
                self.reveal = false;
            }
        } else {
            self.wallet_dialog(ctx, t);
            self.operator_windows(ctx, t);
        }
    }

    fn pairing_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let remaining = self.pairing_expires.saturating_sub(cairn_rust::now());
        if remaining == 0 {
            self.pairing_qr = None;
        }
        let target = self.pairing_target.clone();
        let response = style::dialog(ctx, t, "phone-pairing-code", 355., |ui| {
            ui.label(heading("Pair with your phone", 22., t.ink));
            ui.label(
                RichText::new(format!(
                    "{} · Scan in Cairn Wallet",
                    network_name(
                        target
                            .as_ref()
                            .map_or(self.network.as_str(), |(_, net)| net)
                    )
                ))
                .color(t.quiet),
            );
            if !self.pairing_address.is_empty() {
                ui.label(
                    RichText::new(&self.pairing_address)
                        .monospace()
                        .color(t.quiet),
                );
            }
            if let Some(qr) = &self.pairing_qr {
                qr::show(ui, qr);
                ui.label(RichText::new(format!("Expires in {remaining} seconds")).color(t.quiet));
            } else if self.busy == Some("issue-invitation") {
                ui.spinner();
                ui.label("Preparing the pairing code…");
            } else {
                ui.label(if self.pairing_expires > 0 {
                    "The pairing code expired."
                } else if self.error.is_empty() {
                    "A pairing code is unavailable."
                } else {
                    public_error(&self.error)
                });
                if let Some((id, network)) = &target
                    && action(ui, t, "Get a new code", None, true, vec2(140., 40.)).clicked()
                {
                    self.begin_pairing(id, network);
                }
            }
            action(ui, t, "Close", None, false, vec2(92., 36.)).clicked()
        });
        if response.inner || response.should_close() {
            self.close_pairing();
        }
    }

    fn auth_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let Some(state) = self.auth else {
            return;
        };
        let mut exit = false;
        let modal = match state {
            AuthDialog::Lock => "wallet-lock-confirmation",
            AuthDialog::Locked => "wallet-locked",
            AuthDialog::Unlock => "wallet-unlock",
            AuthDialog::Switch => "wallet-session",
        };
        let response = style::dialog(ctx, t, modal, 392., |ui| {
            if matches!(state, AuthDialog::Locked | AuthDialog::Unlock) {
                self.mark(ui, 66.);
                ui.add_space(6.);
            }
            let label = match state {
                AuthDialog::Lock => "Lock this wallet?",
                AuthDialog::Locked => "Wallet locked",
                AuthDialog::Unlock => "Unlock wallet",
                AuthDialog::Switch => "Choose wallet",
            };
            ui.label(heading(label, 27., t.ink));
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
                AuthDialog::Locked => {
                    ui.label("Unlock to see your balance, activity, and payments.");
                    if !self.error.is_empty() {
                        style::signal(ui, t, public_error(&self.error), t.red, 13.);
                    }
                    ui.add_space(4.);
                    if ui
                        .add_enabled_ui(self.busy.is_none(), |ui| {
                            action(
                                ui,
                                t,
                                "Unlock wallet",
                                Some(Icon::LockOpen),
                                true,
                                vec2(ui.available_width(), 43.),
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.open_auth(AuthDialog::Unlock);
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
                    if action(
                        ui,
                        t,
                        "Switch wallet",
                        Some(Icon::Wallet),
                        false,
                        vec2(132., 37.),
                    )
                    .clicked()
                    {
                        self.open_auth(AuthDialog::Switch);
                    }
                }
                AuthDialog::Switch => {
                    let rows = self.profile["wallets"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    for row in rows {
                        let label = str_field(&row, "name");
                        let active = row["active"] == true;
                        let label = if label.chars().count() > 26 {
                            format!("{}…", label.chars().take(25).collect::<String>())
                        } else {
                            label.into()
                        };
                        let response = action(
                            ui,
                            t,
                            &label,
                            Some(Icon::Wallet),
                            active,
                            vec2(ui.available_width(), 41.),
                        );
                        if active {
                            response.clone().on_hover_text("Current wallet");
                        }
                        if response.clicked() {
                            self.select_saved_wallet(str_field(&row, "id"));
                        }
                    }
                    if action(
                        ui,
                        t,
                        "Manage wallets",
                        None,
                        false,
                        vec2(ui.available_width(), 39.),
                    )
                    .clicked()
                    {
                        self.auth = None;
                        self.nav_to(Page::Wallets);
                    }
                }
            }
            let close_text = if state == AuthDialog::Locked {
                "Continue locked"
            } else {
                "Close"
            };
            exit = action(ui, t, close_text, None, false, vec2(90., 35.)).clicked();
        });
        if (exit || response.should_close())
            && !matches!(self.busy, Some("unlock" | "select-wallet" | "lock"))
        {
            self.auth = None;

            self.password.zeroize();
            self.reveal = false;
            self.focus_password = false;
        }
    }
}
