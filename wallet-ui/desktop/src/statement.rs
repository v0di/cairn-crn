use super::*;

impl Wallet {
    pub(super) fn overview(&mut self, ui: &mut Ui, theme: Theme) {
        style::headline(ui, theme, "Your account");
        style::split(
            ui,
            self,
            790.,
            0.64,
            |wallet, left| {
                wallet.account_card(left, theme);
            },
            |wallet, right| {
                wallet.transfer_card(right, theme);
                right.add_space(12.);
                wallet.connection_card(right, theme);
            },
        );
        ui.add_space(14.);
        self.history(ui, theme, true);
    }

    fn account_card(&self, ui: &mut Ui, theme: Theme) {
        style::panel(ui, theme, theme.balance_fill, 19, |ui| {
            let cached = self.balance.is_object()
                && (self.showing_snapshot || self.node["state"] != "connected");
            let title = if cached {
                "Last known available"
            } else {
                "Available balance"
            };
            ui.label(heading(title, 14., theme.balance_quiet));
            if let Some(name) = self.profile["name"]
                .as_str()
                .filter(|name| !name.is_empty())
            {
                ui.add(
                    egui::Label::new(RichText::new(name).size(13.).color(theme.balance_quiet))
                        .wrap(),
                );
            }
            let caption = if self.balance.is_null() {
                if self.refresh_pending {
                    "Loading balance".into()
                } else {
                    "Balance unavailable".into()
                }
            } else if cached {
                let age = model::last_contact(self.contact);
                self.balance_height.map_or_else(
                    || format!("Cached balance · {age}"),
                    |height| format!("Cached balance · Height {height} · {age}"),
                )
            } else if let Some(phase) =
                node_view::sync_label(&self.node).filter(|phase| *phase != "Peers checked")
            {
                format!("Local chain balance · {phase}")
            } else {
                format!("Updated {}", model::last_contact(self.contact))
            };
            ui.add_space(7.);
            style::amount(
                ui,
                self.money(&self.balance, "spendable"),
                52.,
                theme.balance_ink,
                theme.balance_quiet,
            );
            ui.label(RichText::new(caption).color(theme.balance_quiet).size(12.));
        });
        style::panel(ui, theme, theme.paper, 10, |ui| {
            ui.label(heading("Balance breakdown", 14., theme.ink));
            let values = [
                ("Confirmed", "confirmed"),
                ("Pending", "unconfirmed"),
                ("Waiting for maturity", "immature"),
                ("Reserved", "reserved"),
            ];
            for row in values.chunks(2) {
                ui.columns(2, |columns| {
                    for (column, (title, key)) in columns.iter_mut().zip(row) {
                        column.label(RichText::new(*title).size(12.).color(theme.quiet));
                        column.add(
                            egui::Label::new(style::figure(
                                self.money(&self.balance, key),
                                15.,
                                theme.ink,
                            ))
                            .wrap(),
                        );
                    }
                });
                if row[0].1 != "immature" {
                    ui.add(egui::Separator::default().spacing(14.));
                }
            }
        });
    }

    fn transfer_card(&mut self, ui: &mut Ui, theme: Theme) {
        style::panel(ui, theme, theme.paper, 18, |ui| {
            ui.label(heading("Payments", 19., theme.ink));
            ui.add_space(4.);
            let width = ui.available_width();
            if action(
                ui,
                theme,
                "Send CRN",
                Some(Icon::Send),
                true,
                vec2(width, 43.),
            )
            .clicked()
            {
                self.nav_to(Page::Details);
            }
            if action(
                ui,
                theme,
                "Receive CRN",
                Some(Icon::Receive),
                false,
                vec2(width, 43.),
            )
            .clicked()
            {
                self.nav_to(Page::Receive);
            }
        });
    }

    fn connection_card(&mut self, ui: &mut Ui, theme: Theme) {
        style::panel(ui, theme, theme.paper, 18, |ui| {
            ui.label(heading("Wallet connection", 17., theme.ink));
            let (status, tone) = self.connection_indicator(theme);
            style::signal(ui, theme, status, tone, 13.);
            if let Some(node) = self.active_node() {
                ui.add(
                    egui::Label::new(RichText::new(str_field(node, "name")).color(theme.quiet))
                        .wrap(),
                );
            }
            if action(ui, theme, "Open network", None, false, vec2(120., 34.)).clicked() {
                self.nav_to(Page::Network);
            }
        });
    }

    pub(super) fn connection_indicator(&self, theme: Theme) -> (&'static str, egui::Color32) {
        let configured = self.active_node().is_some();
        let label = node_label(&self.node, configured);
        let tone = match self.node["state"].as_str() {
            Some("connected") => theme.green,
            Some("disconnected") => theme.red,
            Some("behind") => theme.amber,
            _ if configured => theme.amber,
            _ => theme.quiet,
        };
        (label, tone)
    }

    pub(super) fn review(&mut self, ui: &mut Ui, theme: Theme) {
        ui.label(
            RichText::new("Send CRN · Step 2 of 3")
                .color(theme.quiet)
                .size(13.),
        );
        style::headline(ui, theme, "Review payment");
        style::split(
            ui,
            self,
            730.,
            0.56,
            |wallet, left| {
                style::panel(left, theme, theme.paper, 22, |ui| {
                    ui.label(heading("Sender and recipient", 19., theme.ink));
                    ui.add_space(7.);
                    ui.label(heading("From wallet", 13., theme.quiet));
                    ui.label(str_field(&wallet.profile, "name"));
                    ui.label(RichText::new(network_name(&wallet.network)).color(theme.quiet));
                    ui.add(egui::Separator::default().spacing(17.));
                    ui.horizontal(|ui| {
                        ui.label(heading("Recipient address", 13., theme.quiet));
                        if wallet
                            .toolbar_icon(ui, theme, Icon::Copy, "Copy recipient address")
                            .clicked()
                        {
                            ui.ctx()
                                .copy_text(str_field(&wallet.reviewed, "address").to_owned());
                            wallet.feedback("Address copied");
                        }
                    });
                    ui.add(
                        egui::Label::new(
                            RichText::new(str_field(&wallet.reviewed, "address")).monospace(),
                        )
                        .wrap()
                        .selectable(true),
                    );
                });
            },
            |wallet, right| {
                style::panel(right, theme, theme.balance_fill, 22, |ui| {
                    ui.label(heading("Total debit", 14., theme.balance_quiet));
                    style::amount(
                        ui,
                        wallet.money(&wallet.reviewed, "total"),
                        38.,
                        theme.balance_ink,
                        theme.balance_quiet,
                    );
                });
                style::panel(right, theme, theme.paper, 18, |ui| {
                    wallet.data_row(
                        ui,
                        theme,
                        if wallet.reviewed["maximum"] == true {
                            "Maximum"
                        } else {
                            "You send"
                        },
                        &format!("{} CRN", wallet.money(&wallet.reviewed, "amount")),
                        true,
                    );
                    wallet.data_row(
                        ui,
                        theme,
                        "Network fee",
                        &format!("{} CRN", wallet.money(&wallet.reviewed, "fee")),
                        true,
                    );
                    let selection = &wallet.reviewed["feeSelection"];
                    if let Some(rate) = wallet.reviewed["feeRate"].as_str() {
                        wallet.data_row(
                            ui,
                            theme,
                            "Effective fee rate",
                            &format!("{rate} grains/kB"),
                            true,
                        );
                    }
                    if let Some(priority) = selection["priority"].as_str() {
                        let label = match priority {
                            "economy" => "Economy",
                            "priority" => "Priority",
                            "custom" => "Custom",
                            _ => "Standard",
                        };
                        wallet.data_row(ui, theme, "Fee option", label, false);
                        let target = match (
                            selection["targetBlocks"].as_u64(),
                            selection["targetSeconds"].as_u64(),
                        ) {
                            (Some(blocks), Some(seconds)) if selection["provisional"] == false => {
                                format!("{blocks} block(s) · about {} min", seconds.div_ceil(60))
                            }
                            (Some(blocks), _) => format!("{blocks} block(s) · provisional"),
                            _ => "Unavailable".to_owned(),
                        };
                        wallet.data_row(ui, theme, "Confirmation target", &target, false);
                        if let Some(warning) = selection["warning"].as_str() {
                            style::signal(ui, theme, warning, theme.amber, 13.);
                        }
                    }
                    ui.add_space(8.);
                    if action(
                        ui,
                        theme,
                        "Continue to authorization",
                        None,
                        true,
                        vec2(ui.available_width(), 44.),
                    )
                    .clicked()
                    {
                        wallet.page = Page::Authorize;
                    }
                });
            },
        );
    }
}
