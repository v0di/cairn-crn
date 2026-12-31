use super::*;

pub(super) fn sync_summary(node: &Value) -> String {
    let sync = &node["walletSync"];
    let height = node["chain"]["height"].as_u64();
    if node["state"] != "connected" {
        return height.map_or_else(
            || "Waiting for a connection".into(),
            |h| format!("Last known node height {h}"),
        );
    }
    if sync["problem"] == "wallet-checkpoint-locked" {
        return "Unlock to resume the encrypted checkpoint".into();
    }
    if sync["problem"] == "wallet-node-behind" {
        let previous = sync["previousVerifiedHeight"].as_u64();
        return match (height, previous) {
            (Some(h), Some(p)) => format!("Node height {h} · Previously verified {p}"),
            _ => "Waiting for a node with the verified chain work".into(),
        };
    }
    match sync["problem"].as_str() {
        Some("wallet-filter-quorum-unavailable") => {
            return "Waiting for another wallet-sync node".into();
        }
        Some("wallet-history-pruned") => {
            return "History unavailable · Connect to a full node".into();
        }
        Some("wallet-filter-scan-unavailable") => {
            return "Scan unavailable · Check the connection".into();
        }
        Some(_) => return "Check sync details".into(),
        None => {}
    }
    if let (Some(verified), Some(scanned)) = (
        sync["verifiedHeight"].as_u64(),
        sync["scannedHeight"].as_u64(),
    ) {
        let mut text = match height {
            Some(tip) if verified <= tip && scanned <= verified && sync["problem"].is_null() => {
                let verify = tip - verified;
                let scan = tip - scanned;
                match (verify, scan) {
                    (0, 0) if sync["complete"] == true => "Wallet synced".to_owned(),
                    (0, 0) => "Checking wallet status".to_owned(),
                    (0, 1) => "1 block to scan".to_owned(),
                    (0, scan) => format!("{scan} blocks to scan"),
                    (1, scan) => format!("1 block to verify · {scan} to scan"),
                    (verify, scan) => format!("{verify} blocks to verify · {scan} to scan"),
                }
            }
            _ => "Checking wallet status".to_owned(),
        };
        if let Some(total) = sync["backgroundTotal"].as_u64().filter(|n| *n > 0)
            && let Some(done) = sync["backgroundSynced"].as_u64()
            && done < total
        {
            text.push_str(&format!(" · Other wallets {done}/{total}"));
        }
        return text;
    }
    height.map_or_else(
        || "Waiting for node height".into(),
        |h| format!("Node height {h}"),
    )
}

#[test]
fn overview_distinguishes_scanned_verified_and_previous_heights() {
    let mut node = json!({"state":"connected","chain":{"height":90}});
    assert_eq!(sync_summary(&node), "Node height 90");
    node["walletSync"] =
        json!({"verifiedHeight":80,"scannedHeight":52,"backgroundTotal":3,"backgroundSynced":1});
    assert_eq!(
        sync_summary(&node),
        "10 blocks to verify · 38 to scan · Other wallets 1/3"
    );
    node["walletSync"] = json!({"verifiedHeight":90,"scannedHeight":89,"complete":false});
    assert_eq!(sync_summary(&node), "1 block to scan");
    node["walletSync"]["scannedHeight"] = json!(90);
    assert_eq!(sync_summary(&node), "Checking wallet status");
    node["walletSync"]["complete"] = json!(true);
    assert_eq!(sync_summary(&node), "Wallet synced");
    node["walletSync"]["problem"] = json!("wallet-filter-quorum-unavailable");
    assert_eq!(sync_summary(&node), "Waiting for another wallet-sync node");
    node["walletSync"]["problem"] = Value::Null;
    node["walletSync"]["verifiedHeight"] = json!(91);
    assert_eq!(sync_summary(&node), "Checking wallet status");
    node["walletSync"]["problem"] = json!("wallet-node-behind");
    node["walletSync"]["previousVerifiedHeight"] = json!(125);
    assert_eq!(
        sync_summary(&node),
        "Node height 90 · Previously verified 125"
    );
    node["state"] = json!("disconnected");
    assert_eq!(sync_summary(&node), "Last known node height 90");
}

impl Wallet {
    pub(super) fn overview(&mut self, ui: &mut Ui, theme: Theme) {
        self.account_card(ui, theme);
        self.connection_card(ui, theme);
        self.history(ui, theme, true);
    }

    fn account_card(&mut self, ui: &mut Ui, theme: Theme) {
        style::panel(ui, theme, theme.balance_fill, 13, |ui| {
            let cached = self.balance.is_object()
                && (self.showing_snapshot || self.node["state"] != "connected");
            let title = if cached {
                "Last known available"
            } else {
                "Available balance"
            };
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
            let wide = ui.available_width() >= 565.;
            let available = |wallet: &mut Self, ui: &mut Ui| {
                ui.label(heading(title, 14., theme.balance_quiet));
                style::amount(
                    ui,
                    wallet.money(&wallet.balance, "spendable"),
                    33.,
                    theme.balance_ink,
                    theme.balance_quiet,
                );
                if !wide {
                    ui.label(RichText::new(&caption).color(theme.balance_quiet).size(12.));
                }
            };
            let payments = |wallet: &mut Self, ui: &mut Ui| {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (label, glyph, page) in [
                            ("Receive CRN", Icon::Receive, Page::Receive),
                            ("Send CRN", Icon::Send, Page::Details),
                        ] {
                            if action(
                                ui,
                                theme,
                                label,
                                Some(glyph),
                                page == Page::Details,
                                vec2(0., 36.),
                            )
                            .clicked()
                            {
                                wallet.nav_to(page);
                            }
                        }
                    });
                    if wide {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&caption).color(theme.balance_quiet).size(12.),
                            )
                            .wrap(),
                        );
                    }
                });
            };
            if wide {
                style::split(ui, self, 565., 0.53, available, payments);
            } else {
                available(self, ui);
                payments(self, ui);
            }
            ui.separator();
            ui.label(heading("Balance breakdown", 12., theme.balance_quiet));
            style::metrics(
                ui,
                theme,
                &[
                    ("Confirmed", self.money(&self.balance, "confirmed")),
                    ("Pending", self.money(&self.balance, "unconfirmed")),
                    (
                        "Waiting for maturity",
                        self.money(&self.balance, "immature"),
                    ),
                    ("Reserved", self.money(&self.balance, "reserved")),
                ],
                138.,
            );
        });
    }

    fn connection_card(&mut self, ui: &mut Ui, theme: Theme) {
        let (status, tone) = self.connection_indicator(theme);
        let progress = sync_summary(&self.node);
        let fallback = self.node["usingFallback"] == true;
        let name = if fallback {
            format!("Backup · {}", str_field(&self.node, "endpoint"))
        } else {
            self.active_node()
                .map(|node| str_field(node, "name"))
                .filter(|name| !name.is_empty())
                .unwrap_or(status)
                .to_owned()
        };
        let connected = self.node["state"] == "connected";
        let mut open = false;
        style::panel(ui, theme, theme.paper, 10, |ui| {
            let wide = ui.available_width() >= 630.;
            ui.horizontal(|ui| {
                let width = ui.available_width();
                let name_width = if wide {
                    width * 0.27
                } else {
                    (width - 144.).max(40.)
                };
                ui.allocate_ui_with_layout(
                    vec2(name_width, 32.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let glyph = if self.active_node().is_some_and(|n| n["local"] == false) {
                            Icon::Lightning
                        } else {
                            Icon::Network
                        };
                        let (slot, _) =
                            ui.allocate_exact_size(vec2(17., 17.), egui::Sense::hover());
                        icon(ui.painter(), slot.center(), 16., glyph, theme.teal);
                        ui.add(egui::Label::new(heading(&name, 13., theme.ink)).truncate())
                            .on_hover_text(&name);
                    },
                );
                if wide {
                    ui.add_sized(
                        vec2((width - name_width - 150.).max(0.), 32.),
                        egui::Label::new(RichText::new(&progress).size(13.).color(theme.quiet))
                            .truncate(),
                    )
                    .on_hover_text(&progress);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    open = action(
                        ui,
                        theme,
                        if connected {
                            "Sync details"
                        } else {
                            "Open network"
                        },
                        None,
                        false,
                        vec2(0., 32.),
                    )
                    .clicked();
                });
            });
            if !wide {
                ui.label(RichText::new(progress).color(theme.quiet).size(13.));
            }
            if !connected && name != status {
                style::signal(ui, theme, status, tone, 13.);
            }
        });
        if open {
            if connected {
                self.sync_open = true;
            } else {
                self.nav_to(Page::Network);
            }
        }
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
        ui.horizontal(|ui| {
            ui.label(heading("Review payment", 21., theme.ink));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("Step 2 of 3").color(theme.quiet).size(13.));
            });
        });
        style::split(
            ui,
            self,
            700.,
            0.50,
            |wallet, left| {
                style::panel(left, theme, theme.paper, 14, |ui| {
                    style::reading(
                        ui,
                        theme,
                        network_name(&wallet.network),
                        str_field(&wallet.profile, "name"),
                    );
                    if wallet.reviewed["recipients"]
                        .as_array()
                        .is_some_and(|rows| rows.len() > 1)
                    {
                        wallet.reviewed_recipients(ui, theme);
                        return;
                    }
                    ui.separator();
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
                style::panel(right, theme, theme.balance_fill, 14, |ui| {
                    ui.label(heading("Total debit", 14., theme.balance_quiet));
                    style::amount(
                        ui,
                        wallet.money(&wallet.reviewed, "total"),
                        28.,
                        theme.balance_ink,
                        theme.balance_quiet,
                    );
                    ui.separator();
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
                    if let Some(inputs) = wallet.reviewed["inputs"].as_u64() {
                        wallet.data_row(
                            ui,
                            theme,
                            "Inputs used",
                            &format!("{inputs} of {}", cairn::transaction::MAX_ITEMS),
                            false,
                        );
                    }
                    let selection = &wallet.reviewed["feeSelection"];
                    if let Some(rate) = wallet.reviewed["feeRate"].as_str() {
                        wallet.data_row(
                            ui,
                            theme,
                            "Effective fee rate",
                            &format!("{} CRN/kB", format_amount(Some(rate))),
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
                });
            },
        );
        let width = ui.available_width();
        style::control_row(ui, |ui| {
            if action(ui, theme, "Edit", None, false, vec2(80., 40.)).clicked() {
                self.reviewed = Value::Null;
                self.call("cancel", json!({"op":"cancel"}));
                self.nav_to(Page::Details);
            }
            if action(
                ui,
                theme,
                "Continue to authorization",
                None,
                true,
                vec2((width - 88.).max(218.), 40.),
            )
            .clicked()
            {
                self.page = Page::Authorize;
            }
        });
    }
}
