use super::*;
use eframe::egui::{Align, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use presentation::{icon_button, network_name};

const FEES: [(&str, &str); 4] = [
    ("Economy", "economy"),
    ("Standard", "standard"),
    ("Priority", "priority"),
    ("Custom", "custom"),
];

fn button(ui: &mut Ui, t: Theme, label: &str, glyph: Option<Icon>, primary: bool) -> bool {
    action(ui, t, label, glyph, primary, vec2(0., 36.)).clicked()
}

fn centered(ui: &mut Ui, max_width: f32, body: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().min(max_width);
    ui.vertical_centered(|ui| {
        ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            body(ui);
        });
    });
}

fn field(ui: &mut Ui, t: Theme, title: &str, value: &mut String, hint: &str) {
    let label = ui.label(heading(title, 13., t.ink));
    ui.add_sized(
        vec2(ui.available_width(), 40.),
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .align(egui::Align2::LEFT_CENTER),
    )
    .labelled_by(label.id);
}

fn info(ui: &mut Ui, t: Theme, label: &str, value: &str) {
    if ui.available_width() < 280. {
        ui.label(RichText::new(label).color(t.quiet));
        ui.label(value);
    } else {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(t.quiet));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(value);
            });
        });
    }
}

fn chain_facts(ui: &mut Ui, t: Theme, chain: &Value, local: bool) {
    for (label, key) in [
        ("Chain height", "height"),
        ("Peer sessions", "connections"),
        ("Queued transactions", "mempool"),
        ("Next block work", "nextBlockWork"),
        ("Cumulative work", "chainWork"),
    ] {
        let value = chain[key]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| chain[key].as_str().map(str::to_owned));
        if let Some(value) = value {
            info(ui, t, label, &value);
        } else if local {
            info(ui, t, label, "—");
        }
    }
    if let Some(time) = chain["lastPeerCheck"].as_u64() {
        info(ui, t, "Last peer check", &timestamp(&json!({"time":time})));
    }
}

fn caption(row: &Value, value: i64) -> (&'static str, Icon) {
    if row["coinbase"] == true {
        ("Mining reward", Icon::Reward)
    } else if value < 0 {
        ("Sent", Icon::Send)
    } else {
        ("Received", Icon::Receive)
    }
}

fn status(row: &Value) -> &'static str {
    match row["status"].as_str() {
        Some("immature") => "Awaiting maturity",
        Some("pending") => "Awaiting confirmation",
        Some("confirmed") => "Confirmed",
        _ => "Status unavailable",
    }
}

fn timestamp(row: &Value) -> String {
    row["time"]
        .as_u64()
        .and_then(|value| i64::try_from(value).ok())
        .and_then(|value| time::OffsetDateTime::from_unix_timestamp(value).ok())
        .map_or_else(
            || "—".into(),
            |date| {
                let month = date.month().to_string();
                format!(
                    "{} {} · {:02}:{:02}",
                    &month[..3],
                    date.day(),
                    date.hour(),
                    date.minute()
                )
            },
        )
}

fn activity_icon(ui: &mut Ui, t: Theme, glyph: Icon) {
    let (bounds, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
    let ink = match glyph {
        Icon::Reward => t.amber,
        Icon::Receive => t.green,
        _ => t.red,
    };
    ui.painter().rect_filled(
        bounds,
        style::CONTROL_RADIUS,
        t.paper.lerp_to_gamma(ink, 0.13),
    );
    style::icon(ui.painter(), bounds.center(), 16., glyph, ink);
}

fn table_cells(ui: &mut Ui, t: Theme, cells: &[&str; 4], direction: Option<Icon>) {
    let width = (ui.available_width() - 3. * ui.spacing().item_spacing.x).max(0.);
    ui.horizontal(|ui| {
        for ((index, text), fraction) in cells.iter().enumerate().zip([0.24, 0.27, 0.30, 0.19]) {
            let align = if index >= 2 {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            };
            let (bounds, _) = ui.allocate_exact_size(
                vec2(
                    width * fraction,
                    if direction.is_some() { 36. } else { 23. },
                ),
                egui::Sense::hover(),
            );
            let mut cell = ui.new_child(UiBuilder::new().max_rect(bounds).layout(align));
            cell.set_clip_rect(ui.clip_rect().intersect(bounds));
            if index == 1
                && let Some(glyph) = direction
            {
                activity_icon(&mut cell, t, glyph);
            }
            let style = if direction.is_none() {
                RichText::new(*text).color(t.quiet).size(12.)
            } else if index == 2 {
                heading(*text, 13., t.ink)
            } else {
                RichText::new(*text).color(t.ink).size(13.)
            };
            cell.add(egui::Label::new(style).truncate());
        }
    });
}

impl App {
    pub(super) fn screen(&mut self, ui: &mut Ui, t: Theme) {
        match self.page {
            Page::Overview => self.overview(ui, t),
            Page::Activity => {
                headline(ui, t, "Activity");
                self.activity_rows(ui, t, false);
            }
            Page::Network => self.network_screen(ui, t),
            Page::Mining => self.mining_screen(ui, t),
            Page::Settings => centered(ui, 710., |ui| self.settings_screen(ui, t)),
            Page::Send => {
                let width = if self.authorize_review {
                    590.
                } else if self.outcome.is_object() || self.profile["uncertain"].is_string() {
                    740.
                } else {
                    735.
                };
                centered(ui, width, |ui| self.send_screen(ui, t));
            }
            Page::Receive => centered(ui, 692., |ui| {
                headline(ui, t, "Receive CRN");
                self.receive_screen(ui, t);
            }),
        }
    }

    fn lock_prompt(&mut self, ui: &mut Ui, t: Theme) {
        let exists = self.profile["hasWallet"] == true;
        ui.label(
            RichText::new(if exists {
                "Unlock your wallet to see balances and make payments."
            } else {
                "Choose or create a wallet to get started."
            })
            .color(t.quiet),
        );
        if button(
            ui,
            t,
            if exists {
                "Unlock wallet"
            } else {
                "Choose wallet"
            },
            Some(if exists { Icon::Lock } else { Icon::Wallet }),
            true,
        ) {
            self.open_overlay(if exists {
                Overlay::Unlock
            } else {
                Overlay::Wallets
            });
        }
    }

    fn money(&self, value: &Value) -> String {
        if self.hidden {
            "••••".into()
        } else {
            amount_label(value)
        }
    }

    fn overview(&mut self, ui: &mut Ui, t: Theme) {
        headline(ui, t, "Your account");
        style::split(
            ui,
            self,
            790.,
            0.64,
            |app, ui| {
                let balance = &app.wallet["balance"];
                style::panel(ui, t, t.balance_fill, 19, |ui| {
                    ui.label(heading("Available balance", 14., t.balance_quiet));
                    if let Some(name) = app.profile["name"].as_str().filter(|name| !name.is_empty())
                    {
                        ui.add(
                            egui::Label::new(RichText::new(name).size(13.).color(t.balance_quiet))
                                .wrap(),
                        );
                    }
                    ui.add_space(7.);
                    let amount = if app.profile["locked"] == false {
                        app.money(&balance["spendable"])
                    } else {
                        "—".into()
                    };
                    style::amount(ui, amount, 52., t.balance_ink, t.balance_quiet);
                    let caption = if app.profile["locked"] != false {
                        "Wallet locked".into()
                    } else if balance.is_null() {
                        if app.refreshing {
                            "Loading balance".into()
                        } else {
                            "Balance unavailable".into()
                        }
                    } else if let Some(contact) = app.contact {
                        if app.node["state"] == "connected" {
                            format!("Updated {} s ago", contact.elapsed().as_secs())
                        } else {
                            format!("Cached balance · {} s ago", contact.elapsed().as_secs())
                        }
                    } else {
                        "Balance unavailable".into()
                    };
                    ui.label(RichText::new(caption).size(12.).color(t.balance_quiet));
                });
                card(ui, t, 10, |ui| {
                    ui.label(heading("Balance breakdown", 14., t.ink));
                    let values = [
                        ("Confirmed", "confirmed"),
                        ("Pending", "unconfirmed"),
                        ("Waiting for maturity", "immature"),
                        ("Reserved", "reserved"),
                    ];
                    for row in values.chunks(2) {
                        ui.columns(2, |columns| {
                            for (column, (title, key)) in columns.iter_mut().zip(row) {
                                column.label(RichText::new(*title).size(12.).color(t.quiet));
                                let amount = if app.profile["locked"] == false {
                                    app.money(&balance[key])
                                } else {
                                    "—".into()
                                };
                                column.add(
                                    egui::Label::new(style::figure(amount, 15., t.ink)).wrap(),
                                );
                            }
                        });
                        if row[0].1 != "immature" {
                            ui.add(egui::Separator::default().spacing(14.));
                        }
                    }
                });
            },
            |app, ui| {
                card(ui, t, 18, |ui| {
                    ui.label(heading("Payments", 19., t.ink));
                    ui.add_space(4.);
                    let width = ui.available_width();
                    if action(ui, t, "Send CRN", Some(Icon::Send), true, vec2(width, 43.)).clicked()
                    {
                        app.navigate(Page::Send);
                    }
                    if action(
                        ui,
                        t,
                        "Receive CRN",
                        Some(Icon::Receive),
                        false,
                        vec2(width, 43.),
                    )
                    .clicked()
                    {
                        app.navigate(Page::Receive);
                    }
                });
                ui.add_space(12.);
                card(ui, t, 18, |ui| {
                    ui.label(heading("Wallet connection", 17., t.ink));
                    let (label, tone) = match app.node["state"].as_str() {
                        Some("connected") => ("Connected", t.green),
                        Some("disconnected") => ("Offline", t.red),
                        _ => ("No node configured", t.quiet),
                    };
                    style::signal(ui, t, label, tone, 13.);
                    if let Some(name) = app.profile["nodes"]
                        .as_array()
                        .and_then(|rows| rows.iter().find(|row| row["active"] == true))
                        .and_then(|row| row["name"].as_str())
                    {
                        ui.add(egui::Label::new(RichText::new(name).color(t.quiet)).wrap());
                    }
                    if action(ui, t, "Open network", None, false, vec2(120., 34.)).clicked() {
                        app.navigate(Page::Network);
                    }
                });
            },
        );
        ui.add_space(14.);
        ui.horizontal(|ui| {
            ui.label(heading("Recent activity", 21., t.ink));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, t, "View all activity", None, false, vec2(104., 32.)).clicked() {
                    self.navigate(Page::Activity);
                }
            });
        });
        card(ui, t, 16, |ui| self.activity_rows(ui, t, true));
    }

    fn activity_rows(&mut self, ui: &mut Ui, t: Theme, recent: bool) {
        if self.profile["locked"] != false {
            if !recent {
                self.lock_prompt(ui, t);
            } else {
                ui.label("Unlock your wallet to view recent activity.");
            }
            return;
        }
        let Some(first) = self.wallet["history"]["entries"].as_array() else {
            style::signal(
                ui,
                t,
                "Activity is unavailable until the node responds.",
                t.amber,
                13.,
            );
            return;
        };
        if !recent {
            style::control_row(ui, |ui| {
                for (index, title) in ["All", "Sent", "Received", "Mining rewards"]
                    .into_iter()
                    .enumerate()
                {
                    if button(ui, t, title, None, self.activity_filter == index) {
                        self.activity_filter = index;
                    }
                }
            });
            field(
                ui,
                t,
                "Search activity",
                &mut self.activity_search,
                "Transaction ID",
            );
            ui.add_space(6.);
        }
        let search = if recent {
            ""
        } else {
            self.activity_search.trim()
        };
        let rows: Vec<_> = first
            .iter()
            .chain(&self.activity)
            .filter(|row| {
                let net = row["net"]
                    .as_str()
                    .and_then(|n| n.parse::<i64>().ok())
                    .unwrap_or(0);
                let included = recent
                    || match self.activity_filter {
                        1 => net < 0,
                        2 => net >= 0 && row["coinbase"] != true,
                        3 => row["coinbase"] == true,
                        _ => true,
                    };
                included && row["txid"].as_str().is_some_and(|id| id.contains(search))
            })
            .take(if recent { 4 } else { 544 })
            .collect();
        if rows.is_empty() {
            ui.label(if first.is_empty() {
                "No activity for this wallet yet."
            } else {
                "No transactions match these filters."
            });
            return;
        }
        if ui.available_width() >= 570. {
            table_cells(ui, t, &["Date", "Type", "Amount", "Status"], None);
            ui.add(egui::Separator::default().spacing(10.));
        }
        let mut selected = None;
        let hidden = self.hidden;
        if recent {
            for row in &rows {
                if Self::activity_row(ui, t, row, hidden) {
                    selected = Some((*row).clone());
                }
            }
        } else {
            let row_height = if ui.available_width() >= 570. {
                48.
            } else {
                57.
            };
            let height = ui
                .ctx()
                .content_rect()
                .height()
                .mul_add(0.53, 0.)
                .clamp(165., 470.);
            let scoped = egui::ScrollArea::vertical()
                .id_salt(("activity-rows", self.activity_filter, search))
                .min_scrolled_height(
                    height.min(rows.len() as f32 * (row_height + ui.spacing().item_spacing.y)),
                )
                .max_height(height)
                .show_rows(ui, row_height, rows.len(), |ui, visible| {
                    let near_end = visible.end >= rows.len().saturating_sub(3);
                    for index in visible {
                        if Self::activity_row(ui, t, rows[index], hidden) {
                            selected = Some(rows[index].clone());
                        }
                    }
                    near_end
                });
            if let (Some(tip), Some(cursor)) = (&self.activity_tip, &self.history_cursor)
                && self.activity.len() < 512
                && (scoped.inner || button(ui, t, "Load older activity", None, false))
            {
                self.request(json!({"op":"history","cursor":cursor,"tip":tip}));
            }
        }
        if let Some(row) = selected {
            self.open_overlay(Overlay::Transaction);
            self.selected_detail = row;
        }
    }

    fn activity_row(ui: &mut Ui, t: Theme, row: &Value, hidden: bool) -> bool {
        let net = row["net"]
            .as_str()
            .and_then(|n| n.parse::<i64>().ok())
            .unwrap_or(0);
        let (label, glyph) = caption(row, net);
        let wide = ui.available_width() >= 570.;
        let (bounds, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), if wide { 48. } else { 57. }),
            egui::Sense::click(),
        );
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(bounds, style::CONTROL_RADIUS, t.hover_fill(t.fill));
        }
        let value = if hidden {
            "•••• CRN".into()
        } else {
            format!(
                "{}{} CRN",
                if net > 0 { "+" } else { "" },
                amount_label(&row["net"])
            )
        };
        let mut inner = ui.new_child(
            UiBuilder::new()
                .max_rect(bounds.shrink2(vec2(0., 5.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        inner.set_clip_rect(ui.clip_rect().intersect(bounds));
        if wide {
            table_cells(
                &mut inner,
                t,
                &[&timestamp(row), label, &value, status(row)],
                Some(glyph),
            );
        } else {
            activity_icon(&mut inner, t, glyph);
            inner.vertical(|ui| {
                ui.label(heading(label, 13., t.ink));
                ui.label(
                    RichText::new(format!("{} · {}", timestamp(row), status(row)))
                        .color(t.quiet)
                        .size(11.),
                );
            });
            inner.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(style::figure(value, 13., t.ink)).truncate());
            });
        }
        ui.painter().hline(
            bounds.x_range(),
            bounds.bottom(),
            egui::Stroke::new(1., t.line),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled(),
                format!("{label}, {}", status(row)),
            )
        });
        response.clicked()
    }

    fn receive_screen(&mut self, ui: &mut Ui, t: Theme) {
        if self.profile["locked"] != false {
            self.lock_prompt(ui, t);
            return;
        }
        let Some(address) = self.profile["address"].as_str().map(str::to_owned) else {
            self.lock_prompt(ui, t);
            return;
        };
        card(ui, t, 17, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(heading(network_name(&self.network), 15., t.ink));
                ui.add_space(6.);
                qr(ui, &address, &mut self.qr_cache);
            });
            ui.add_space(10.);
            if copy_value(ui, t, &address, "Copy receiving address") {
                self.notify("Address copied", false);
            }
        });
    }

    fn send_screen(&mut self, ui: &mut Ui, t: Theme) {
        if self.profile["locked"] != false {
            self.lock_prompt(ui, t);
            return;
        }
        if let Some(txid) = self.profile["uncertain"].as_str().map(str::to_owned) {
            card(ui, t, 17, |ui| {
                style::signal(
                    ui,
                    t,
                    "Check the previous payment before sending again.",
                    t.amber,
                    14.,
                );
                copy_value(ui, t, &txid, "Copy transaction ID");
                if button(ui, t, "Check transaction status", None, true) {
                    self.request(json!({"op":"payment-status","txid":txid}));
                }
                let entered = self.credentials(ui, t, "Wallet password", false);
                if (entered || button(ui, t, "Retry the same transaction", None, false))
                    && !self.password.is_empty()
                {
                    self.authenticate(json!({"op":"rebroadcast","txid":txid}));
                }
            });
            return;
        }
        if self.review["approval"].is_string() {
            self.review_payment(ui, t);
            return;
        }
        if let Some(txid) = self.outcome["txid"].as_str().map(str::to_owned) {
            card(ui, t, 17, |ui| {
                ui.label(heading("Payment result", 18., t.ink));
                ui.label(self.outcome["state"].as_str().unwrap_or("Submitted"));
                copy_value(ui, t, &txid, "Copy transaction ID");
                if button(ui, t, "New payment", None, false) {
                    self.outcome = Value::Null;
                    self.recipient.clear();
                    self.amount.clear();
                }
            });
            return;
        }
        ui.label(RichText::new("Step 1 of 3").color(t.quiet).size(13.));
        headline(ui, t, "Send CRN");
        style::split(
            ui,
            self,
            800.,
            0.67,
            |app, ui| {
                card(ui, t, 17, |ui| {
                    ui.label(heading("Payment details", 18., t.ink));
                    field(
                        ui,
                        t,
                        "Recipient address",
                        &mut app.recipient,
                        "Enter or paste a CRN address",
                    );
                    field(ui, t, "Amount in CRN", &mut app.amount, "0.00");
                    let with_fees =
                        app.fees_for
                            .as_ref()
                            .is_some_and(|(recipient, amount, fee)| {
                                recipient == &app.recipient
                                    && amount == &app.amount
                                    && fee == &app.fee
                            });
                    ui.label(heading("Network fee", 13., t.ink));
                    style::control_row(ui, |ui| {
                        for (index, (label, key)) in FEES.iter().enumerate() {
                            let text = app.fees["options"][key]["fee"]
                                .as_str()
                                .filter(|_| with_fees && !app.hidden)
                                .map_or_else(
                                    || label.to_string(),
                                    |amount| format!("{label} · {amount} grains"),
                                );
                            if button(ui, t, &text, None, app.fee_choice == index) {
                                app.fee_choice = index;
                            }
                        }
                    });
                    if app.fee_choice == 3 {
                        field(ui, t, "Custom fee per KiB", &mut app.fee, "Grains per KiB");
                    }
                    style::control_row(ui, |ui| {
                        if button(ui, t, "Estimate fees", None, false) {
                            app.fees_for =
                                Some((app.recipient.clone(), app.amount.clone(), app.fee.clone()));
                            app.request(app.payment_request("fee-preview"));
                        }
                        if button(ui, t, "Review transfer", Some(Icon::Send), true) {
                            app.request(app.payment_request("prepare"));
                        }
                    });
                })
            },
            |app, ui| {
                card(ui, t, 17, |ui| {
                    ui.label(heading("Available balance", 15., t.ink));
                    style::amount(
                        ui,
                        app.money(&app.wallet["balance"]["spendable"]),
                        25.,
                        t.teal,
                        t.quiet,
                    );
                    ui.label(
                        RichText::new("The fee and total debit appear before signing.")
                            .color(t.quiet),
                    );
                })
            },
        );
    }

    fn review_payment(&mut self, ui: &mut Ui, t: Theme) {
        let review = self.review.clone();
        if self.authorize_review {
            card(ui, t, 24, |ui| {
                ui.label(heading("Authorize payment", 24., t.ink));
                info(
                    ui,
                    t,
                    "Total debit",
                    &format!("{} CRN", self.money(&review["total"])),
                );
                ui.label(
                    RichText::new(
                        "Use your wallet password to sign and submit the reviewed transaction.",
                    )
                    .color(t.quiet),
                );
                let enter = self.credentials(ui, t, "Wallet password", false);
                if (button(ui, t, "Sign and submit", Some(Icon::Lock), true) || enter)
                    && !self.password.is_empty()
                {
                    self.authenticate(json!({"op":"send","approval":review["approval"]}));
                }
                if button(ui, t, "Back to review", None, false) {
                    self.clear_credentials();
                    self.authorize_review = false;
                }
            });
            return;
        }
        ui.label(
            RichText::new("Send CRN · Step 2 of 3")
                .color(t.quiet)
                .size(13.),
        );
        headline(ui, t, "Review payment");
        style::split(
            ui,
            self,
            730.,
            0.56,
            |app, ui| {
                card(ui, t, 22, |ui| {
                    ui.label(heading("Sender and recipient", 19., t.ink));
                    ui.add_space(7.);
                    ui.label(heading("From wallet", 13., t.quiet));
                    ui.label(string(&app.profile, "name"));
                    ui.label(RichText::new(network_name(&app.network)).color(t.quiet));
                    ui.add(egui::Separator::default().spacing(17.));
                    ui.label(heading("Recipient address", 13., t.quiet));
                    if copy_value(ui, t, string(&review, "address"), "Copy recipient address") {
                        app.notify("Address copied", false);
                    }
                })
            },
            |app, ui| {
                style::panel(ui, t, t.balance_fill, 22, |ui| {
                    ui.label(heading("Total debit", 14., t.balance_quiet));
                    style::amount(
                        ui,
                        app.money(&review["total"]),
                        38.,
                        t.balance_ink,
                        t.balance_quiet,
                    );
                });
                card(ui, t, 18, |ui| {
                    for (name, key) in [("You send", "amount"), ("Network fee", "fee")] {
                        info(ui, t, name, &format!("{} CRN", app.money(&review[key])));
                    }
                    if let Some(n) = review["inputs"].as_u64() {
                        info(ui, t, "Inputs", &n.to_string());
                    }
                    if button(ui, t, "Continue to authorization", None, true) {
                        app.authorize_review = true;
                        app.focus_password = true;
                    }
                });
            },
        );
        ui.add_space(8.);
        if button(ui, t, "Edit payment", None, false) {
            self.review = Value::Null;
            self.request(json!({"op":"cancel"}));
        }
    }

    fn payment_request(&self, op: &str) -> Value {
        json!({"op":op,"address":self.recipient.trim(),"amount":self.amount.trim(),
            "feePriority":FEES[self.fee_choice].1,"feeRate":self.fee.trim()})
    }

    fn wallet_rows(&mut self, ui: &mut Ui, t: Theme) {
        let wallets = self.profile["wallets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(code) = self.profile["walletDirectoryIssue"].as_str() {
            style::signal(ui, t, &presentation::error_text(code), t.amber, 13.);
        }
        if wallets.is_empty() {
            ui.label("There are no wallets in this directory.");
        }
        egui::ScrollArea::vertical()
            .id_salt("saved-wallets")
            .max_height(390.)
            .show(ui, |ui| {
                for row in wallets
                    .iter()
                    .filter(|row| row["active"] == true)
                    .chain(wallets.iter().filter(|row| row["active"] != true))
                {
                    let selected = row["active"] == true;
                    style::panel(
                        ui,
                        t,
                        if selected { t.selected } else { t.paper },
                        6,
                        |ui| {
                            ui.horizontal(|ui| {
                                let controls_width = 5. * 29. + 4. * ui.spacing().item_spacing.x;
                                let width = (ui.available_width()
                                    - controls_width
                                    - ui.spacing().item_spacing.x)
                                    .max(40.);
                                ui.allocate_ui_with_layout(
                                    vec2(width, 34.),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(width);
                                        ui.spacing_mut().item_spacing.y = 1.;
                                        ui.add(
                                            egui::Label::new(heading(
                                                string(row, "name"),
                                                14.,
                                                t.ink,
                                            ))
                                            .truncate(),
                                        )
                                        .on_hover_text(string(row, "name"));
                                        if let Some(address) = row["address"].as_str() {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(address)
                                                        .monospace()
                                                        .size(11.)
                                                        .color(t.quiet),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(address);
                                        } else {
                                            ui.label(
                                                RichText::new("Address available after unlock")
                                                    .color(t.quiet)
                                                    .size(11.),
                                            );
                                        }
                                    },
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    for (glyph, label, dialog, color) in [
                                        (
                                            Icon::Trash,
                                            "Delete wallet",
                                            Some(Overlay::Delete),
                                            t.red,
                                        ),
                                        (
                                            Icon::Backup,
                                            "Back up wallet",
                                            Some(Overlay::CopyBackup),
                                            t.ink,
                                        ),
                                        (
                                            Icon::Pencil,
                                            "Rename wallet",
                                            Some(Overlay::Rename),
                                            t.ink,
                                        ),
                                        (Icon::Copy, "Copy address", None, t.quiet),
                                        (
                                            if selected && self.profile["locked"] == false {
                                                Icon::LockOpen
                                            } else {
                                                Icon::Lock
                                            },
                                            "Lock or unlock wallet",
                                            None,
                                            t.ink,
                                        ),
                                    ] {
                                        if ui
                                            .add_enabled_ui(
                                                !matches!(glyph, Icon::Copy)
                                                    || row["address"].is_string(),
                                                |ui| {
                                                    icon_button(
                                                        ui,
                                                        t,
                                                        glyph,
                                                        label,
                                                        color,
                                                        vec2(29., 32.),
                                                    )
                                                },
                                            )
                                            .inner
                                            .clicked()
                                        {
                                            if let Some(dialog) = dialog {
                                                self.open_overlay(dialog);
                                                self.selected_detail = row.clone();
                                                self.pending_name = string(row, "name").to_owned();
                                                self.backup_path = None;
                                            } else if matches!(glyph, Icon::Copy) {
                                                if let Some(address) = row["address"].as_str() {
                                                    ui.ctx().copy_text(address.to_owned());
                                                    self.notify("Address copied", false);
                                                }
                                            } else if selected {
                                                self.open_overlay(
                                                    if self.profile["locked"] == false {
                                                        Overlay::Lock
                                                    } else {
                                                        Overlay::Unlock
                                                    },
                                                );
                                            } else {
                                                self.request(
                                                    json!({"op":"select-wallet","id":row["id"]}),
                                                );
                                            }
                                        }
                                    }
                                });
                            });
                        },
                    );
                    ui.add_space(4.);
                }
            });
        ui.horizontal(|ui| {
            if button(ui, t, "Close", None, false) {
                self.overlay = None;
                self.clear_credentials();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, t, "Add wallet", Some(Icon::Plus), true) {
                    self.open_overlay(Overlay::AddWallet);
                }
            });
        });
    }

    fn add_wallet_dialog(&mut self, ui: &mut Ui, t: Theme) {
        let width = ui.available_width();
        if action(
            ui,
            t,
            "Create wallet",
            Some(Icon::Plus),
            true,
            vec2(width, 38.),
        )
        .clicked()
        {
            self.wallet_name.clear();
            self.open_overlay(Overlay::Create);
        }
        if action(
            ui,
            t,
            "Restore wallet",
            Some(Icon::Backup),
            false,
            vec2(width, 38.),
        )
        .clicked()
        {
            self.wallet_name.clear();
            self.backup_path = None;
            self.open_overlay(Overlay::Restore);
        }
    }

    fn settings_screen(&mut self, ui: &mut Ui, t: Theme) {
        headline(ui, t, "Settings");
        card(ui, t, 16, |ui| {
            ui.label(heading("Appearance", 17., t.ink));
            style::control_row(ui, |ui| {
                for (value, label) in ["System", "Light", "Dark"].into_iter().enumerate() {
                    if button(ui, t, label, None, self.theme == value as u8) {
                        self.theme = value as u8;
                        self.preferences.theme = self.theme;
                        self.save_preferences();
                    }
                }
            });
        });
        ui.add_space(8.);
        card(ui, t, 16, |ui| {
            ui.label(heading("Wallet security", 17., t.ink));
            let response = style::slider(
                ui,
                t,
                "Auto-lock after inactivity (minutes)",
                &mut self.preferences.idle_minutes,
                1..=60,
            );
            if (response.changed() && !response.dragged()) || response.drag_stopped() {
                self.save_preferences();
            }
        });
        ui.add_space(8.);
        card(ui, t, 16, |ui| {
            ui.label(heading("Wallet directory", 17., t.ink));
            style::control_row(ui, |ui| {
                for net in [Network::Mainnet, Network::Testnet, Network::Regtest] {
                    if button(
                        ui,
                        t,
                        network_name(net.name()),
                        None,
                        net == self.wallet_directory_network,
                    ) {
                        self.wallet_directory_network = net;
                    }
                }
            });
            if self.wallet_directory_network.name() == self.network {
                ui.add(egui::Label::new(string(&self.profile, "walletDirectory")).wrap());
            }
            style::control_row(ui, |ui| {
                if button(ui, t, "Choose folder", Some(Icon::Folder), false)
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    self.submit(Job::WalletDirectory(
                        self.wallet_directory_network,
                        Some(path),
                    ));
                }
                if button(ui, t, "Use default folder", None, false) {
                    self.submit(Job::WalletDirectory(self.wallet_directory_network, None));
                }
            });
        });
    }

    fn save_preferences(&mut self) {
        if self.preferences.save(&self.root).is_err() {
            self.notify("Could not save appearance preferences", true);
        }
    }
}

fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn choose_network(ui: &mut Ui, id: &'static str, selected: &mut Network) {
    egui::ComboBox::from_id_salt(id)
        .width(114.)
        .selected_text(network_name(selected.name()))
        .show_ui(ui, |ui| {
            for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
                ui.selectable_value(selected, network, network_name(network.name()));
            }
        });
}

fn filter_choice(ui: &mut Ui, id: &'static str, selected: &mut usize, options: &[&str]) {
    egui::ComboBox::from_id_salt(id)
        .width(118.)
        .selected_text(options[*selected])
        .show_ui(ui, |ui| {
            for (index, label) in options.iter().enumerate() {
                ui.selectable_value(selected, index, *label);
            }
        });
}

impl App {
    pub(super) fn credentials(
        &mut self,
        ui: &mut Ui,
        t: Theme,
        label: &str,
        centered: bool,
    ) -> bool {
        let name = ui.label(heading(label, 13., t.ink));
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
                .id_salt((label, centered))
                .max_rect(input_box)
                .layout(Layout::top_down(Align::Center)),
        );
        let bg = ui.painter().add(egui::Shape::Noop);
        let field = input
            .add_sized(
                input_box.size(),
                egui::TextEdit::singleline(&mut *self.password)
                    .password(!self.show_password)
                    .hint_text("Enter your password")
                    .align(if centered {
                        egui::Align2::CENTER_CENTER
                    } else {
                        egui::Align2::LEFT_CENTER
                    })
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO),
            )
            .labelled_by(name.id);
        self.password_widget = Some((ui.ctx().clone(), field.id));
        if std::mem::take(&mut self.focus_password) {
            field.request_focus();
        }
        ui.painter().set(
            bg,
            egui::Shape::rect_filled(
                bounds,
                style::CONTROL_RADIUS,
                if ui.rect_contains_pointer(bounds) {
                    t.hover_fill(t.canvas)
                } else {
                    t.canvas
                },
            ),
        );
        ui.painter().rect_stroke(
            bounds,
            style::CONTROL_RADIUS,
            egui::Stroke::new(
                if field.has_focus() { 1.6 } else { 1. },
                if field.has_focus() { t.teal } else { t.line },
            ),
            egui::StrokeKind::Inside,
        );
        let eye = Rect::from_min_max(pos2(bounds.right() - 43., bounds.top()), bounds.max);
        let toggle = ui.interact(
            eye,
            ui.scope_id().with(("password visibility", label)),
            egui::Sense::click(),
        );
        let hint = if self.show_password {
            "Hide password"
        } else {
            "Show password"
        };
        toggle.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), hint));
        style::icon(
            ui.painter(),
            eye.center(),
            18.,
            if self.show_password {
                Icon::EyeOff
            } else {
                Icon::Eye
            },
            if toggle.hovered() || toggle.has_focus() {
                t.teal
            } else {
                t.ink
            },
        );
        if toggle.on_hover_text(hint).clicked() {
            self.show_password = !self.show_password;
        }
        field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context, t: Theme) {
        let Some(dialog) = self.overlay else { return };
        let (title, width) = match dialog {
            Overlay::Unlock => ("Unlock wallet", 392.),
            Overlay::Lock => ("Lock this wallet?", 392.),
            Overlay::Wallets => ("Choose wallet", 420.),
            Overlay::AddWallet => ("Add wallet", 328.),
            Overlay::Create => ("Create wallet", 420.),
            Overlay::Restore => ("Restore wallet", 420.),
            Overlay::CopyBackup => ("Back up wallet", 420.),
            Overlay::Rename => ("Rename wallet", 420.),
            Overlay::Delete => ("Permanently delete wallet?", 480.),
            Overlay::NodeStatus => ("Connection details", 450.),
            Overlay::LocalNode => ("Connect to a local node", 328.),
            Overlay::CreateNode if self.launch_existing => ("Start saved node", 490.),
            Overlay::CreateNode => ("Create a node", 490.),
            Overlay::RenameLocalNode => ("Rename node", 360.),
            Overlay::RemoveLocalNode => ("Remove saved node?", 386.),
            Overlay::RemoteNode => ("Connect to a wallet endpoint", 520.),
            Overlay::ConnectionDetails => ("Wallet connection details", 460.),
            Overlay::Transaction => ("Transaction details", 490.),
            Overlay::SavedNode => ("Saved node details", 466.),
        };
        let response = style::dialog(ctx, t, title, width, |ui| {
            if dialog == Overlay::Unlock {
                self.mark(ui, 66.);
                ui.add_space(6.);
            }
            if dialog != Overlay::SavedNode {
                ui.label(heading(
                    title,
                    if dialog == Overlay::Unlock { 27. } else { 23. },
                    t.ink,
                ));
            }
            ui.add_space(5.);
            ui.add_enabled_ui(!self.busy, |ui| match dialog {
                Overlay::Unlock | Overlay::Lock => self.auth_dialog(ui, t, dialog),
                Overlay::Wallets => self.wallet_rows(ui, t),
                Overlay::AddWallet => self.add_wallet_dialog(ui, t),
                Overlay::Create | Overlay::Restore => {
                    self.setup_dialog(ui, t, dialog == Overlay::Restore)
                }
                Overlay::CopyBackup | Overlay::Rename | Overlay::Delete => {
                    self.wallet_action_dialog(ui, t, dialog)
                }
                Overlay::NodeStatus => self.node_status_dialog(ui, t),
                Overlay::LocalNode => self.local_picker(ui, t),
                Overlay::CreateNode => self.local_dialog(ui, t),
                Overlay::RenameLocalNode | Overlay::RemoveLocalNode => {
                    self.local_profile_action(ui, t, dialog)
                }
                Overlay::RemoteNode => self.remote_dialog(ui, t),
                Overlay::ConnectionDetails => self.connection_dialog(ui, t),
                Overlay::Transaction => self.transaction_dialog(ui, t),
                Overlay::SavedNode => self.saved_node_dialog(ui, t),
            });
            if self.busy {
                ui.spinner();
            }
            ui.add_space(4.);
            ui.add_enabled_ui(!self.busy && dialog != Overlay::Wallets, |ui| {
                dialog != Overlay::Wallets
                    && button(
                        ui,
                        t,
                        if matches!(
                            dialog,
                            Overlay::LocalNode | Overlay::AddWallet | Overlay::CreateNode
                        ) {
                            "Cancel"
                        } else {
                            "Close"
                        },
                        None,
                        false,
                    )
            })
            .inner
        });
        if (response.inner || response.should_close()) && !self.busy && self.overlay == Some(dialog)
        {
            self.overlay = None;
            self.clear_credentials();
        }
    }

    fn auth_dialog(&mut self, ui: &mut Ui, t: Theme, dialog: Overlay) {
        ui.label(
            RichText::new(format!(
                "{} · {}",
                string(&self.profile, "name"),
                network_name(&self.network)
            ))
            .color(t.quiet),
        );
        if dialog == Overlay::Lock {
            ui.label("Locking hides your wallet data and clears your payment draft.");
            if button(ui, t, "Lock wallet", Some(Icon::Lock), true) {
                self.lock_now();
            }
            return;
        }
        let enter = self.credentials(ui, t, "Wallet password", true);
        if let Some(error) = &self.wallet_error {
            style::signal(ui, t, error, t.red, 13.);
        }
        let enabled = !self.password.is_empty();
        let clicked = ui
            .add_enabled_ui(enabled, |ui| {
                action(
                    ui,
                    t,
                    "Unlock wallet",
                    None,
                    true,
                    vec2(ui.available_width(), 42.),
                )
                .clicked()
            })
            .inner;
        if (clicked || enter) && enabled {
            self.authenticate(json!({"op":"unlock"}));
        }
    }

    fn setup_dialog(&mut self, ui: &mut Ui, t: Theme, restore: bool) {
        ui.label(RichText::new(network_name(&self.network)).color(t.quiet));
        field(
            ui,
            t,
            "Wallet name",
            &mut self.wallet_name,
            "Name your wallet",
        );
        if restore {
            if button(ui, t, "Choose encrypted backup", Some(Icon::Folder), false) {
                self.backup_path = rfd::FileDialog::new()
                    .add_filter("Cairn wallet", &["wallet", "cpw"])
                    .pick_file();
            }
            if let Some(name) = self.backup_path.as_ref().and_then(|path| path.file_name()) {
                ui.label(name.to_string_lossy());
            }
        }
        let enter = self.credentials(ui, t, "Wallet password", false);
        let valid = !self.wallet_name.trim().is_empty()
            && !self.password.is_empty()
            && (!restore || self.backup_path.is_some());
        let title = if restore {
            "Restore wallet"
        } else {
            "Create wallet"
        };
        if (ui
            .add_enabled_ui(valid, |ui| button(ui, t, title, None, true))
            .inner
            || enter)
            && valid
        {
            if restore {
                if let Some(path) = self.backup_path.take() {
                    let secret = self.secret();
                    self.submit(Job::Import(
                        path,
                        self.wallet_name.trim().to_owned(),
                        secret,
                    ));
                }
            } else {
                self.authenticate(json!({"op":"create-wallet","name":self.wallet_name.trim()}));
            }
        }
    }

    fn wallet_action_dialog(&mut self, ui: &mut Ui, t: Theme, dialog: Overlay) {
        let item = self.selected_detail.clone();
        ui.label(heading(string(&item, "name"), 15., t.ink));
        if let Some(address) = item["address"].as_str() {
            copy_value(ui, t, address, "Copy wallet address");
        }
        if dialog == Overlay::Rename {
            field(ui, t, "Wallet name", &mut self.pending_name, "Wallet name");
            if button(ui, t, "Save name", Some(Icon::Pencil), true) {
                self.request(
                    json!({"op":"rename-wallet","id":item["id"],"name":self.pending_name.trim()}),
                );
            }
            return;
        }
        if dialog == Overlay::Delete {
            style::signal(
                ui,
                t,
                "Deleting the wallet file without a valid backup may permanently lose access to funds. Back up the wallet before continuing.",
                t.red,
                13.,
            );
            if !item["address"].is_string() {
                ui.label("Unlock this wallet once to verify its address before deletion.");
                return;
            }
        }
        let enter = self.credentials(ui, t, "Wallet password", false);
        if dialog == Overlay::Delete {
            if (button(ui, t, "Permanently delete wallet", Some(Icon::Trash), true) || enter)
                && !self.password.is_empty()
            {
                self.authenticate(json!({"op":"remove-wallet","id":item["id"],"fileRef":item["fileRef"],"address":item["address"]}));
            }
        } else if (button(ui, t, "Save encrypted backup", Some(Icon::Backup), true) || enter)
            && !self.password.is_empty()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name("cairn-backup.wallet")
                .save_file()
        {
            let secret = self.secret();
            self.submit(Job::Backup(path, string(&item, "id").to_owned(), secret));
        }
    }

    pub(super) fn lock_now(&mut self) {
        self.request(json!({"op":"lock"}));
        self.clear_private();
        // Cover the wallet on this frame while the worker clears its in-memory key.
        self.profile["locked"] = json!(true);
        self.profile["address"] = Value::Null;
    }

    fn transaction_dialog(&mut self, ui: &mut Ui, t: Theme) {
        if self.profile["locked"] != false {
            return;
        }
        let row = &self.selected_detail;
        let net = row["net"]
            .as_str()
            .and_then(|n| n.parse::<i64>().ok())
            .unwrap_or(0);
        let (name, _) = caption(row, net);
        style::amount(
            ui,
            if self.hidden {
                "••••".into()
            } else {
                format!(
                    "{}{}",
                    if net > 0 { "+" } else { "" },
                    amount_label(&row["net"])
                )
            },
            31.,
            t.ink,
            t.quiet,
        );
        style::signal(
            ui,
            t,
            status(row),
            if row["status"] == "confirmed" {
                t.green
            } else {
                t.amber
            },
            13.,
        );
        info(ui, t, "Type", name);
        info(ui, t, "Network", network_name(&self.network));
        info(ui, t, "Date", &timestamp(row));
        info(
            ui,
            t,
            "Confirmations",
            &row["confirmations"].as_u64().unwrap_or(0).to_string(),
        );
        ui.label(heading("Transaction ID", 13., t.ink));
        if copy_value(ui, t, string(row, "txid"), "Copy transaction ID") {
            self.notify("Transaction ID copied", false);
        }
    }

    fn node_status_dialog(&mut self, ui: &mut Ui, t: Theme) {
        info(ui, t, "Network", network_name(&self.network));
        let state = if self.node["state"] == "connected" {
            "Connected"
        } else {
            "Offline"
        };
        style::signal(
            ui,
            t,
            state,
            if state == "Connected" { t.green } else { t.red },
            14.,
        );
        self.connection_facts(ui, t);
        if let Some(endpoint) = self.node["endpoint"].as_str() {
            ui.label("Endpoint");
            copy_value(ui, t, endpoint, "Copy endpoint");
        }
        if let Some(tip) = self.node["chain"]["tip"].as_str() {
            ui.label("Chain tip");
            copy_value(ui, t, tip, "Copy chain tip");
        }
        if button(ui, t, "Refresh connection", None, false) {
            self.submit(Job::Refresh(self.wallet_revision.clone()));
        }
    }

    fn connection_facts(&self, ui: &mut Ui, t: Theme) {
        let active = self
            .local_profiles
            .iter()
            .find(|row| row["active"] == true)
            .or_else(|| {
                self.profile["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["active"] == true)
            });
        info(
            ui,
            t,
            "Active node",
            active
                .map(|row| string(row, "name"))
                .unwrap_or("No active node"),
        );
        if let Some(row) = active {
            info(
                ui,
                t,
                "Connection",
                if row["local"] == true {
                    "Local node"
                } else {
                    "Wallet endpoint"
                },
            );
        }
        chain_facts(ui, t, &self.node["chain"], false);
        if let Some(time) = self.node["lastContact"].as_u64() {
            info(ui, t, "Last contact", &timestamp(&json!({"time":time})));
        }
        if let Some(problem) = self.node["problem"].as_str() {
            ui.add(egui::Label::new(presentation::error_text(problem)).wrap());
        }
    }

    fn network_screen(&mut self, ui: &mut Ui, t: Theme) {
        centered(ui, 1020., |ui| self.network_contents(ui, t));
    }

    fn network_contents(&mut self, ui: &mut Ui, t: Theme) {
        headline(ui, t, "Node connections");
        card(ui, t, 18, |ui| {
            ui.label(heading("Wallet connection", 18., t.ink));
            let (label, tone) = match self.node["state"].as_str() {
                Some("connected") => ("Connected", t.green),
                Some("disconnected") => ("Offline", t.red),
                _ => ("No node configured", t.quiet),
            };
            style::signal(ui, t, label, tone, 13.);
            ui.add(egui::Separator::default().spacing(13.));
            self.connection_facts(ui, t);
            style::control_row(ui, |ui| {
                ui.label("App network");
                let mut network = Network::named(&self.network).unwrap_or(Network::Regtest);
                let previous = network;
                choose_network(ui, "active-wallet-network", &mut network);
                if previous != network {
                    self.request(json!({"op":"switch-network","network":network.name()}));
                }
                if self.profile["endpoint"].is_string() && button(ui, t, "Reconnect", None, false) {
                    self.submit(Job::Refresh(self.wallet_revision.clone()));
                }
            });
        });
        ui.add_space(12.);
        card(ui, t, 16, |ui| {
            ui.label(heading("Saved nodes", 18., t.ink));
            style::control_row(ui, |ui| {
                if button(ui, t, "Connect to a local node", Some(Icon::Network), true) {
                    self.launch_network = Network::named(&self.network).unwrap_or(Network::Regtest);
                    self.bind = format!("127.0.0.1:{}", self.launch_network.port());
                    self.open_overlay(Overlay::LocalNode);
                }
                if button(
                    ui,
                    t,
                    "Connect to a wallet endpoint",
                    Some(Icon::Lightning),
                    false,
                ) {
                    self.open_overlay(Overlay::RemoteNode);
                }
            });
        });
        if self.local_profiles_unavailable {
            style::signal(ui, t, "Couldn’t read saved local profiles.", t.amber, 13.);
        }
        let mut nodes = self.profile["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        nodes.extend(self.local_profiles.iter().cloned());
        nodes.sort_by_key(|row| (row["active"] != true, row["local"] != true));
        if nodes.is_empty() {
            ui.label("No saved nodes yet.");
            return;
        }
        let filters = [
            self.node_network_filter,
            self.node_type_filter,
            self.node_status_filter,
        ];
        style::control_row(ui, |ui| {
            filter_choice(
                ui,
                "saved-node-network",
                &mut self.node_network_filter,
                &["All networks", "Mainnet", "Testnet", "Regtest"],
            );
            filter_choice(
                ui,
                "saved-node-type",
                &mut self.node_type_filter,
                &["All types", "Local node", "Wallet endpoint"],
            );
            filter_choice(
                ui,
                "saved-node-status",
                &mut self.node_status_filter,
                &["All statuses", "Running", "Stopped", "Saved endpoint"],
            );
            if [
                self.node_network_filter,
                self.node_type_filter,
                self.node_status_filter,
            ] != [0; 3]
                && button(ui, t, "Clear filters", None, false)
            {
                self.node_network_filter = 0;
                self.node_type_filter = 0;
                self.node_status_filter = 0;
            }
        });
        if filters
            != [
                self.node_network_filter,
                self.node_type_filter,
                self.node_status_filter,
            ]
        {
            self.node_page = 0;
        }
        const PAGE_SIZE: usize = 12;
        let pinned = nodes.iter().find(|row| row["active"] == true);
        let matching: Vec<_> = nodes
            .iter()
            .filter(|row| row["active"] != true && self.node_matches(row))
            .collect();
        let pages = matching.len().div_ceil(PAGE_SIZE);
        self.node_page = self.node_page.min(pages.saturating_sub(1));
        for row in pinned.into_iter().chain(
            matching
                .into_iter()
                .skip(self.node_page * PAGE_SIZE)
                .take(PAGE_SIZE),
        ) {
            self.node_card(ui, t, row);
            ui.add_space(5.);
        }
        if pages == 0 {
            ui.label(if pinned.is_some() {
                "No other saved nodes match these filters."
            } else {
                "No saved nodes match these filters."
            });
        }
        if pages > 1 {
            style::control_row(ui, |ui| {
                if ui
                    .add_enabled_ui(self.node_page > 0, |ui| {
                        button(ui, t, "Previous", None, false)
                    })
                    .inner
                {
                    self.node_page -= 1;
                }
                ui.label(format!("Page {} of {pages}", self.node_page + 1));
                if ui
                    .add_enabled_ui(self.node_page + 1 < pages, |ui| {
                        button(ui, t, "Next", None, false)
                    })
                    .inner
                {
                    self.node_page += 1;
                }
            });
        }
    }

    fn node_matches(&self, row: &Value) -> bool {
        let local = row["local"] == true;
        let network = ["", "mainnet", "testnet", "regtest"][self.node_network_filter];
        row["active"] == true
            || (network.is_empty() || row["network"] == network)
                && (self.node_type_filter == 0 || (self.node_type_filter == 1) == local)
                && match self.node_status_filter {
                    1 => row["state"] == "running",
                    2 => row["state"] == "stopped",
                    3 => !local,
                    _ => true,
                }
    }

    fn node_card(&mut self, ui: &mut Ui, t: Theme, row: &Value) {
        let local = row["local"] == true;
        let selected = row["active"] == true;
        let (state, tint, glyph) = match (local, selected, self.node["state"].as_str()) {
            (true, _, _) if row["state"] == "stopped" => ("Stopped", t.red, Icon::NetworkOff),
            (true, true, Some("disconnected")) => ("Node unreachable", t.red, Icon::NetworkOff),
            (true, _, _) => ("Running", t.green, Icon::Network),
            (false, true, Some("connected")) => ("Connected", t.green, Icon::Lightning),
            (false, true, Some("disconnected")) => ("Unreachable", t.red, Icon::LightningOff),
            _ => ("Saved connection", t.quiet, Icon::Lightning),
        };
        let fill = if selected {
            t.paper.lerp_to_gamma(t.teal, 0.13)
        } else {
            t.paper
        };
        let mut frame = egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(1., t.line))
            .corner_radius(style::CARD_RADIUS)
            .inner_margin(9)
            .begin(ui);
        let (focused, clicked) = {
            let ui = &mut frame.content_ui;
            ui.set_min_width(ui.available_width());
            let summary = ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let (slot, _) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::hover());
                    style::icon(ui.painter(), slot.center(), 21., glyph, tint);
                    ui.label(heading(string(row, "name"), 17., t.ink));
                    ui.label(heading(network_name(string(row, "network")), 12., t.quiet));
                    ui.label(heading(
                        if local {
                            "Local node"
                        } else {
                            "Wallet endpoint"
                        },
                        12.,
                        t.quiet,
                    ));
                    if selected {
                        ui.label(heading("Selected", 12., t.teal));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    style::signal(ui, t, state, tint, 13.);
                    ui.label(RichText::new("Details").color(t.teal).size(12.));
                });
            });
            let hit = ui.interact(
                summary.response.rect,
                ui.scope_id()
                    .with(("saved-node", string(row, "network"), string(row, "id"))),
                egui::Sense::click(),
            );
            let hint = format!("Details for {}", string(row, "name"));
            hit.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &hint)
            });
            (hit.has_focus(), hit.on_hover_text(hint).clicked())
        };
        if ui.rect_contains_pointer(frame.frame.widget_rect(frame.content_ui.min_rect())) {
            frame.frame.fill = t.hover_fill(fill);
        } else if focused {
            frame.frame.fill = fill.lerp_to_gamma(t.teal, 0.10);
        }
        frame.end(ui);
        if clicked {
            self.open_overlay(Overlay::SavedNode);
            self.selected_detail = row.clone();
            self.pending_name = string(row, "name").to_owned();
        }
    }

    fn saved_node_dialog(&mut self, ui: &mut Ui, t: Theme) {
        let row = self
            .local_profiles
            .iter()
            .find(|row| {
                self.selected_detail["local"] == true && row["id"] == self.selected_detail["id"]
            })
            .unwrap_or(&self.selected_detail)
            .clone();
        ui.label(heading(string(&row, "name"), 21., t.ink));
        ui.label(heading(
            if row["local"] == true {
                "Local node"
            } else {
                "Wallet endpoint"
            },
            13.,
            t.quiet,
        ));
        info(ui, t, "Network", network_name(string(&row, "network")));
        let chain = if row["local"] != true
            && row["active"] == true
            && self.node["state"] == "connected"
            && row["endpoint"] == self.node["endpoint"]
            && self.node["chain"].is_object()
        {
            &self.node["chain"]
        } else {
            &row["chain"]
        };
        chain_facts(ui, t, chain, row["local"] == true);
        if let Some(tip) = chain["tip"].as_str() {
            ui.label(heading("Chain tip", 13., t.ink));
            copy_value(ui, t, tip, "Copy chain tip");
        }
        if row["local"] == true {
            let Ok(network) = Network::named(string(&row, "network")) else {
                return;
            };
            let running = row["state"] == "running";
            style::signal(
                ui,
                t,
                if running { "Running" } else { "Stopped" },
                if running { t.green } else { t.red },
                13.,
            );
            if let Some(bytes) = row["bytes"].as_u64() {
                info(
                    ui,
                    t,
                    "Database size",
                    &format!("{} KiB", bytes.div_ceil(1024)),
                );
            }
            if let Some(listen) = row["listen"].as_str() {
                info(ui, t, "Listening on", listen);
            }
            if let Some(endpoint) = row["endpoint"].as_str() {
                ui.label(heading("Wallet endpoint", 13., t.ink));
                copy_value(ui, t, endpoint, "Copy wallet endpoint");
            }
            if let Some(folder) = row["configuration"]["directory"].as_str() {
                ui.label(heading("Data folder", 13., t.ink));
                ui.add(
                    egui::Label::new(RichText::new(folder).monospace())
                        .wrap()
                        .selectable(true),
                );
            }
            style::control_row(ui, |ui| {
                if running
                    && row["active"] != true
                    && button(ui, t, "Use this node", Some(Icon::Network), true)
                {
                    self.submit(Job::UseLocal(network));
                }
                if running && button(ui, t, "Wallet connection details", None, false) {
                    self.open_overlay(Overlay::ConnectionDetails);
                    self.inspected_connection = row["code"].as_str().map(str::to_owned);
                }
                if running && button(ui, t, "Stop", None, false) {
                    self.submit(Job::StopNode(network));
                }
                if !running
                    && button(ui, t, "Configure and start", Some(Icon::Network), true)
                    && let Ok(profile) =
                        serde_json::from_value::<LocalProfile>(row["configuration"].clone())
                {
                    self.launch_network = network;
                    self.launch_name = profile.name;
                    self.directory = Some(profile.directory);
                    self.bind = profile.bind.to_string();
                    self.advert = profile
                        .advertise
                        .map(|value| value.to_string())
                        .unwrap_or_default();
                    self.seed = profile.bootstrap.join("\n");
                    self.allowed = profile.wallet_ids.join(" ");
                    self.public = profile.open_peers;
                    self.launch_existing = true;
                    self.launch_advanced = false;
                    self.open_overlay(Overlay::CreateNode);
                }
                if button(ui, t, "Rename", Some(Icon::Pencil), false) {
                    self.open_overlay(Overlay::RenameLocalNode);
                    self.selected_detail = row.clone();
                    self.pending_name = string(&row, "name").to_owned();
                }
                if button(ui, t, "Remove", Some(Icon::Trash), false) {
                    self.open_overlay(Overlay::RemoveLocalNode);
                    self.selected_detail = row.clone();
                }
            });
            return;
        }
        ui.label("Wallet endpoint");
        copy_value(ui, t, string(&row, "endpoint"), "Copy wallet endpoint");
        ui.label("Node identity fingerprint");
        copy_value(ui, t, string(&row, "fingerprint"), "Copy node fingerprint");
        field(
            ui,
            t,
            "Node name",
            &mut self.pending_name,
            "Wallet endpoint",
        );
        style::control_row(ui, |ui| {
            if button(ui, t, "Save name", Some(Icon::Pencil), false) {
                self.request(
                    json!({"op":"rename-node","id":row["id"],"name":self.pending_name.trim()}),
                );
            }
            if button(ui, t, "Test connection", None, false) {
                self.request(json!({"op":"test-node","id":row["id"]}));
            }
            if row["active"] != true && button(ui, t, "Use this node", Some(Icon::Lightning), true)
            {
                self.request(json!({"op":"use-node","id":row["id"]}));
            }
            if button(ui, t, "Remove saved endpoint", Some(Icon::Trash), false) {
                self.request(json!({"op":"remove-node","id":row["id"]}));
            }
        });
    }

    fn local_profile_action(&mut self, ui: &mut Ui, t: Theme, dialog: Overlay) {
        let id = string(&self.selected_detail, "id").to_owned();
        if dialog == Overlay::RenameLocalNode {
            field(ui, t, "Node name", &mut self.pending_name, "Local node");
            if button(ui, t, "Save name", Some(Icon::Pencil), true) {
                self.submit(Job::RenameLocal(id, self.pending_name.trim().to_owned()));
            }
        } else {
            ui.label(heading(string(&self.selected_detail, "name"), 16., t.ink));
            ui.add(egui::Label::new("A running node will shut down before its profile is removed. Its database and identity files stay in the data folder.").wrap());
            if button(ui, t, "Remove saved profile", Some(Icon::Trash), false) {
                self.submit(Job::RemoveLocal(id));
            }
        }
    }

    fn local_picker(&mut self, ui: &mut Ui, t: Theme) {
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
            self.launch_network = Network::named(&self.network).unwrap_or(Network::Regtest);
            self.launch_name = "Local node".into();
            self.launch_existing = false;
            self.launch_advanced = false;
            self.directory = None;
            self.bind = format!("127.0.0.1:{}", self.launch_network.port());
            self.advert.clear();
            self.allowed.clear();
            self.seed.clear();
            self.public = false;
            self.open_overlay(Overlay::CreateNode);
        }
        ui.label(RichText::new("Configure a new node on this computer").color(t.quiet));
        ui.add_space(8.);
        if action(
            ui,
            t,
            "Open local profile",
            Some(Icon::Folder),
            false,
            vec2(width, 38.),
        )
        .clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
        {
            self.submit(Job::SaveLocal(path));
        }
        ui.label(RichText::new("Save an existing node folder for later use").color(t.quiet));
    }

    fn local_dialog(&mut self, ui: &mut Ui, t: Theme) {
        let before = self.launch_network;
        ui.horizontal_wrapped(|ui| {
            for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
                if button(
                    ui,
                    t,
                    network_name(network.name()),
                    None,
                    self.launch_network == network,
                ) && !self.launch_existing
                {
                    self.launch_network = network;
                }
            }
        });
        if before != self.launch_network {
            self.bind = format!("127.0.0.1:{}", self.launch_network.port());
        }
        field(ui, t, "Node name", &mut self.launch_name, "Local node");
        if !self.launch_existing
            && button(ui, t, "Choose data folder", Some(Icon::Folder), false)
            && let Some(path) = rfd::FileDialog::new().pick_folder()
        {
            self.directory = Some(path);
        }
        let directory = self
            .directory
            .clone()
            .unwrap_or_else(|| self.root.join("nodes").join(self.launch_network.name()));
        ui.add(
            egui::Label::new(
                RichText::new(directory.display().to_string())
                    .small()
                    .color(t.quiet),
            )
            .wrap(),
        );
        ui.label(
            RichText::new("Wallet connection details are available after the node starts.")
                .color(t.quiet),
        );
        style::toggle(ui, t, &mut self.public, "Accept network peers");
        if button(
            ui,
            t,
            if self.launch_advanced {
                "Hide advanced settings"
            } else {
                "Advanced settings"
            },
            None,
            false,
        ) {
            self.launch_advanced = !self.launch_advanced;
        }
        if self.launch_advanced {
            field(ui, t, "Bind address", &mut self.bind, "127.0.0.1:39701");
            field(
                ui,
                t,
                "Advertised address",
                &mut self.advert,
                "Optional reachable IP and port",
            );
            field(
                ui,
                t,
                "Bootstrap peer",
                &mut self.seed,
                "Optional connection code",
            );
            field(
                ui,
                t,
                "Allow wallet identity",
                &mut self.allowed,
                "Optional public wallet connection identity",
            );
        }
        let enter = self.credentials(ui, t, "Node identity password", false);
        if (button(
            ui,
            t,
            if self.launch_existing {
                "Start node"
            } else {
                "Create and start"
            },
            Some(Icon::Network),
            true,
        ) || enter)
            && !self.password.is_empty()
        {
            match self.launch() {
                Ok(config) => {
                    let password = self.secret();
                    self.submit(Job::Start(
                        config,
                        self.launch_name.trim().to_owned(),
                        self.launch_existing,
                        password,
                    ));
                }
                Err(error) => self.notify(
                    presentation::error_text(public_error(&error.to_string())),
                    true,
                ),
            }
        }
    }

    fn remote_dialog(&mut self, ui: &mut Ui, t: Theme) {
        ui.label(network_name(&self.network));
        if let Some(identity) = self.profile["connectionIdentity"].as_str() {
            ui.label("Wallet connection identity");
            copy_value(ui, t, identity, "Copy wallet connection identity");
        } else {
            ui.label(
                "The node operator uses your public connection identity to authorize this wallet.",
            );
            let enter = self.credentials(ui, t, "Connection identity password", false);
            if (button(
                ui,
                t,
                "Create or unlock connection identity",
                Some(Icon::LockOpen),
                true,
            ) || enter)
                && !self.password.is_empty()
            {
                self.authenticate(json!({"op":"connection-identity"}));
            }
        }
        field(ui, t, "Node name", &mut self.node_name, "Wallet endpoint");
        field(
            ui,
            t,
            "Wallet endpoint",
            &mut self.endpoint,
            "IP address and port",
        );
        field(
            ui,
            t,
            "Node identity fingerprint",
            &mut self.fingerprint,
            "128 hexadecimal characters",
        );
        if button(
            ui,
            t,
            "Connect to wallet endpoint",
            Some(Icon::Lightning),
            true,
        ) {
            self.request(json!({"op":"connect-node","name":if self.node_name.trim().is_empty(){"Wallet endpoint"}else{self.node_name.trim()},
                "endpoint":self.endpoint.trim(),"fingerprint":self.fingerprint.trim()}));
        }
    }

    fn connection_dialog(&mut self, ui: &mut Ui, t: Theme) {
        let Some(code) = &self.inspected_connection else {
            ui.label("Start a local node to get wallet connection details.");
            return;
        };
        if let Ok(peer) = node::parse_invitation(code) {
            ui.label(network_name(peer.network.name()));
            ui.label("Wallet endpoint");
            copy_value(ui, t, &peer.endpoint.to_string(), "Copy wallet endpoint");
            ui.label("Node identity fingerprint");
            copy_value(ui, t, &hex::encode(peer.id), "Copy node fingerprint");
            ui.add_space(7.);
            qr(ui, code, &mut self.qr_cache);
            if button(ui, t, "Copy connection code", Some(Icon::Copy), false) {
                ui.ctx().copy_text(code.clone());
            }
        }
    }

    pub(super) fn mining_banner(&mut self, ui: &mut Ui, t: Theme) {
        let running = self
            .mining
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter(|row| row["running"] == true)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if running.is_empty() {
            return;
        }
        egui::Panel::top("mining session")
            .frame(
                egui::Frame::new()
                    .fill(t.paper)
                    .inner_margin(egui::Margin::symmetric(16, 5)),
            )
            .show(ui, |ui| {
                for row in running {
                    style::control_row(ui, |ui| {
                        if let Ok(network) = Network::named(string(&row, "network"))
                            && ui
                                .add_enabled_ui(!self.busy, |ui| {
                                    button(ui, t, "Stop mining", None, false)
                                })
                                .inner
                        {
                            self.submit(Job::StopMining(network));
                        }
                        style::signal(
                            ui,
                            t,
                            &format!("{} · CPU mining", network_name(string(&row, "network"))),
                            t.green,
                            13.,
                        );
                        let seconds = row["seconds"].as_u64().unwrap_or(0);
                        let attempts = row["attempts"].as_u64().unwrap_or(0);
                        ui.monospace(format!(
                            "{:02}:{:02}:{:02}",
                            seconds / 3600,
                            seconds / 60 % 60,
                            seconds % 60
                        ));
                        if seconds > 0 {
                            ui.label(format!("{:.1} H/s", attempts as f64 / seconds as f64));
                        }
                        ui.label(format!(
                            "{} accepted",
                            row["accepted"].as_u64().unwrap_or(0)
                        ));
                    });
                }
            });
    }

    fn mining_screen(&mut self, ui: &mut Ui, t: Theme) {
        headline(ui, t, "Mining");
        let running = self
            .mining
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row["network"] == self.network && row["running"] == true);
        style::split(
            ui,
            self,
            850.,
            0.65,
            |app, ui| {
                card(ui, t, 16, |ui| {
                    ui.label(heading("Mining settings", 17., t.ink));
                    field(
                        ui,
                        t,
                        "Reward address",
                        &mut app.reward,
                        "Cairn receiving address",
                    );
                    if let Some(address) = app.profile["address"].as_str()
                        && button(
                            ui,
                            t,
                            "Use this wallet's address",
                            Some(Icon::Wallet),
                            false,
                        )
                    {
                        app.reward = address.into();
                    }
                    style::slider(ui, t, "CPU workers", &mut app.workers, 1..=64);
                    style::slider(ui, t, "Memory budget (MiB)", &mut app.memory, 64..=4096);
                    style::control_row(ui, |ui| {
                        if ui
                            .add_enabled_ui(app.local.is_some() && !running, |ui| {
                                button(ui, t, "Start mining", Some(Icon::Cpu), true)
                            })
                            .inner
                        {
                            app.submit(Job::Mine(
                                app.reward.trim().to_owned(),
                                app.workers,
                                app.memory,
                            ));
                        }
                        if running
                            && button(ui, t, "Stop mining", None, false)
                            && let Ok(network) = Network::named(&app.network)
                        {
                            app.submit(Job::StopMining(network));
                        }
                    });
                })
            },
            |app, ui| {
                card(ui, t, 16, |ui| {
                    ui.label(heading("Hardware and session", 16., t.ink));
                    info(ui, t, "Engine", "CPU");
                    info(ui, t, "Memory per worker", "64 MiB");
                    info(
                        ui,
                        t,
                        "Available logical processors",
                        &thread::available_parallelism()
                            .map_or(1, |n| n.get())
                            .to_string(),
                    );
                    if app.local.is_none() {
                        style::signal(
                            ui,
                            t,
                            "Start a local node on this network to mine.",
                            t.amber,
                            13.,
                        );
                    }
                })
            },
        );
    }
}
