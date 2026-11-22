use std::time::{Duration, Instant};

use cairn_rust::rpc::Endpoint;
use eframe::egui::{self, Align, Frame, Layout, Margin, Stroke, Ui, vec2};
use qrcode::QrCode;
use serde_json::json;
use zeroize::Zeroizing;

use super::{
    Cairn, Notice, Refresh, Update, View, crn, draw_address_code, files::Picker, wallet_name,
};
use crate::theme::{self, Icon, Theme};

const NAVIGATION: [(View, &str, Icon); 6] = [
    (View::Overview, "Overview", Icon::Overview),
    (View::History, "Activity", Icon::Activity),
    (View::Send, "Send", Icon::Send),
    (View::Receive, "Receive", Icon::Receive),
    (View::Wallet, "Wallet & backup", Icon::Shield),
    (View::Node, "Node & mining", Icon::Node),
];

pub(super) fn network_name(network: &str) -> &str {
    match network {
        "regtest" => "Regtest",
        "testnet" => "Testnet",
        "mainnet" => "Mainnet",
        other => other,
    }
}

impl Cairn {
    pub(super) fn render(&mut self, ui: &mut Ui) {
        self.collect(ui.ctx());
        let t = Theme::new(self.dark);
        t.apply(ui);
        ui.painter().rect_filled(ui.max_rect(), 0, t.canvas);

        let narrow = ui.available_width() < 890.0;
        egui::Panel::top("account_bar")
            .frame(
                Frame::new()
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.line))
                    .inner_margin(Margin::symmetric(if narrow { 12 } else { 28 }, 12)),
            )
            .show(ui, |ui| {
                let width = ui.available_width().min(1204.0);
                ui.vertical_centered(|ui| {
                    theme::column(ui, width, |ui| self.account_bar(ui, t, narrow))
                });
            });
        let tabs_frame = Frame::new()
            .fill(t.surface)
            .stroke(Stroke::new(1.0, t.line))
            .inner_margin(Margin::symmetric(if narrow { 8 } else { 28 }, 8));
        if narrow {
            egui::Panel::bottom("compact_navigation")
                .frame(tabs_frame)
                .show(ui, |ui| self.compact_navigation(ui, t));
        } else {
            egui::Panel::right("workspace_tools")
                .exact_size(222.0)
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(t.surface)
                        .stroke(Stroke::new(1.0, t.line))
                        .inner_margin(Margin::symmetric(13, 22)),
                )
                .show(ui, |ui| self.workspace_tools(ui, t));
        }
        let notification_bounds = ui.available_rect_before_wrap();
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(self.view)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(1260.0);
                    ui.vertical_centered(|ui| {
                        theme::column(ui, width, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(if narrow { 12 } else { 28 }, 22))
                                .show(ui, |ui| self.page(ui, t));
                        });
                    });
                });
        });
        self.notification(ui.ctx(), t, notification_bounds);
        self.lock_status(ui.ctx(), t, notification_bounds);
        self.pairing_dialog(ui.ctx(), t);
        self.wallet_picker_dialog(ui.ctx(), t);
        self.create_wallet_dialog(ui.ctx(), t);
    }

    fn notification(&mut self, ctx: &egui::Context, t: Theme, bounds: egui::Rect) {
        let opacity = self.notification_opacity(ctx, Instant::now());
        if self.task.is_none() && self.notice.is_none() {
            return;
        }
        let (ink, icon, message) = match self.notice_content() {
            Some(Notice::Success(message)) => (t.green, Icon::Check, message.as_str()),
            Some(Notice::Info(message)) => (t.muted, Icon::Notice, message.as_str()),
            Some(Notice::Warning(message)) => (t.amber, Icon::Notice, message.as_str()),
            Some(Notice::Error(message)) => (t.error, Icon::Notice, message.as_str()),
            None => (
                t.purple,
                Icon::Notice,
                if self.mining.is_some() {
                    "Mining to your wallet…"
                } else {
                    "Working…"
                },
            ),
        };
        let width = (bounds.width() - 32.0).clamp(80.0, 360.0);
        egui::Area::new(egui::Id::unique("notification"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(bounds.right_bottom() - vec2(15.0, 13.0))
            .constrain_to(bounds)
            .default_size(vec2(width, 0.0))
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                ui.set_max_width(width);
                Frame::new()
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.line))
                    .inner_margin(Margin::symmetric(11, 7))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if self.task.is_some() {
                                ui.add(egui::Spinner::new().size(16.0));
                            } else {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                                theme::draw_icon(ui.painter(), rect.center(), 16.0, icon, ink);
                            }
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(message).size(13.0).color(ink),
                                )
                                .wrap(),
                            );
                        });
                    });
            });
    }

    fn workspace_tools(&mut self, ui: &mut Ui, t: Theme) {
        ui.label(theme::title("Wallet workspace", 18.0));
        ui.add_space(8.0);
        for ((view, name, icon), index) in NAVIGATION.into_iter().zip(0..) {
            if index == 2 || index == 4 {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
            }
            if theme::navigation(ui, t, icon, name, self.view == view).clicked() {
                self.view = view;
            }
        }
        ui.add_space(9.0);
        ui.separator();
        ui.add_space(7.0);
        if theme::navigation(ui, t, Icon::Phone, "Connect my phone", false).clicked() {
            self.connect_phone(ui.ctx());
        }
        ui.add_space(10.0);
        self.connection_status(ui, t);
    }

    fn compact_navigation(&mut self, ui: &mut Ui, t: Theme) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.columns(6, |columns| {
                for ((view, name, icon), column) in NAVIGATION.into_iter().zip(columns) {
                    let short = match view {
                        View::Wallet => "Wallet",
                        View::Node => "Node",
                        _ => name,
                    };
                    if theme::compact_tab(column, t, icon, short, name, self.view == view).clicked()
                    {
                        self.view = view;
                    }
                }
            });
        });
    }

    fn account_bar(&mut self, ui: &mut Ui, t: Theme, narrow: bool) {
        if narrow {
            ui.horizontal(|ui| {
                theme::brand(ui, t);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.connection_status(ui, t)
                });
            });
        }
        ui.horizontal_wrapped(|ui| {
            if !narrow {
                theme::brand(ui, t);
                ui.add_space(14.0);
            }
            let detail = (!narrow).then(|| {
                if self.address.is_empty() {
                    if self.wallet.path().is_file() {
                        "Wallet locked".into()
                    } else {
                        "Select or create a wallet".into()
                    }
                } else {
                    let start = self.address.get(..12).unwrap_or(&self.address);
                    let end = self
                        .address
                        .get(self.address.len().saturating_sub(6)..)
                        .unwrap_or("");
                    format!("{start}…{end}")
                }
            });
            ui.add_enabled_ui(self.task.is_none(), |ui| {
                let response = theme::wallet_control(ui, t, detail.as_deref());
                if response.clicked() {
                    self.wallet_picker = true;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (icon, label) = if self.dark {
                    (Icon::Sun, "Switch to light mode")
                } else {
                    (Icon::Moon, "Switch to dark mode")
                };
                if theme::control(ui, t, icon, label).clicked() {
                    self.dark = !self.dark;
                    ui.ctx().request_repaint();
                }
                self.visibility_control(ui, t);
                ui.add_enabled_ui(self.task.is_none(), |ui| {
                    if !narrow && theme::control(ui, t, Icon::Refresh, "Refresh wallet").clicked() {
                        self.refresh(ui.ctx(), Refresh::Wallet);
                    }
                    let before = self.network;
                    egui::ComboBox::from_id_salt("account_network")
                        .width(77.0)
                        .selected_text(theme::title(network_name(self.network), 14.0).color(
                            match self.network {
                                "mainnet" => t.green,
                                "testnet" => t.blue,
                                _ => t.purple,
                            },
                        ))
                        .show_ui(ui, |ui| {
                            for network in ["regtest", "testnet", "mainnet"] {
                                ui.selectable_value(
                                    &mut self.network,
                                    network,
                                    network_name(network),
                                );
                            }
                        });
                    if before != self.network {
                        self.select_network();
                        self.refresh(ui.ctx(), Refresh::Background);
                    }
                });
                if !narrow && ui.available_width() >= 155.0 {
                    self.connection_status(ui, t);
                }
            });
        });
    }

    fn wallet_picker_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        if !self.wallet_picker {
            return;
        }
        enum Choice {
            Saved(std::path::PathBuf),
            Browse,
            Create,
            Restore,
            Cancel,
        }
        let current = self.wallet.path();
        let dialog = egui::Modal::new(egui::Id::unique("wallet_picker"))
            .frame(t.panel())
            .show(ctx, |ui| {
                t.apply(ui);
                ui.set_width((ctx.content_rect().width() - 72.0).clamp(210.0, 385.0));
                ui.label(theme::title("Choose a wallet", 24.0));
                theme::caption(ui, t, network_name(self.network));
                ui.add_space(3.0);
                ui.label(theme::title("Saved wallets", 15.0));
                if self.saved_wallets.is_empty() {
                    theme::caption(ui, t, "Wallets you unlock on this network appear here.");
                } else {
                    let selected = egui::ScrollArea::vertical()
                        .id_salt("wallet_picker_saved")
                        .max_height(174.0)
                        .show(ui, |ui| {
                            self.saved_wallets.iter().find_map(|path| {
                                let label = ui
                                    .selectable_label(path == &current, wallet_name(path))
                                    .on_hover_text(path.to_string_lossy().into_owned());
                                label.clicked().then(|| Choice::Saved(path.clone()))
                            })
                        })
                        .inner;
                    if selected.is_some() {
                        return selected;
                    }
                }
                if theme::action(ui, t, "Browse wallets…", false).clicked() {
                    return Some(Choice::Browse);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if theme::action(ui, t, "Create wallet…", true).clicked() {
                        Some(Choice::Create)
                    } else if theme::action(ui, t, "Restore backup…", false).clicked() {
                        Some(Choice::Restore)
                    } else if theme::action(ui, t, "Cancel", false).clicked() {
                        Some(Choice::Cancel)
                    } else {
                        None
                    }
                })
                .inner
            });
        let cancelled = dialog.should_close();
        let choice = dialog.inner.or(cancelled.then_some(Choice::Cancel));
        if let Some(choice) = choice {
            self.wallet_picker = false;
            match choice {
                Choice::Saved(path) => {
                    if path != current {
                        self.select_wallet(path);
                    }
                    self.open_wallet_page();
                }
                Choice::Browse => self.picker = Some(Picker::OpenWallet),
                Choice::Create => self.begin_wallet_creation(),
                Choice::Restore => self.picker = Some(Picker::NewWallet),
                Choice::Cancel => {}
            }
        }
    }

    fn visibility_control(&mut self, ui: &mut Ui, t: Theme) {
        let (icon, label) = if self.hide {
            (Icon::EyeOff, "Show balances")
        } else {
            (Icon::Eye, "Hide balances")
        };
        if theme::control(ui, t, icon, label).clicked() {
            self.hide = !self.hide;
        }
    }

    fn page(&mut self, ui: &mut Ui, t: Theme) {
        if self.view != View::Wallet || self.wallet_picker || self.creation.is_some() {
            self.wallet_password_visible = false;
        }
        if self.view != View::Send || self.wallet_picker || self.creation.is_some() {
            self.send_password_visible = false;
        }
        let heading = match self.view {
            View::Send => "Send CRN",
            View::Receive => "Receive CRN",
            view => {
                NAVIGATION
                    .iter()
                    .find(|(item, _, _)| *item == view)
                    .expect("listed view")
                    .1
            }
        };
        ui.label(theme::title(
            heading,
            if ui.available_width() < 450.0 {
                29.0
            } else {
                34.0
            },
        ));
        ui.add_space(11.0);
        if self.view == View::Node
            && let Some(job) = &self.mining
        {
            theme::card(ui, t, |ui| {
                ui.horizontal(|ui| {
                    theme::badge(ui, Icon::Reward, t.amber_soft, t.amber);
                    ui.label(theme::title(
                        format!("Mining with {}", self.miner.label()),
                        22.0,
                    ));
                });
                let completed = job.completed();
                ui.add(
                    egui::ProgressBar::new(completed as f32 / self.count as f32)
                        .text(format!("{completed} of {} blocks added", self.count)),
                );
                if job.stopping() {
                    theme::caption(ui, t, "Stopping after the current mining operation…");
                } else if theme::action(ui, t, "Stop mining", false).clicked() {
                    job.stop();
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            });
            return;
        }
        ui.add_enabled_ui(self.task.is_none(), |ui| match self.view {
            View::Overview => self.overview_page(ui, t),
            View::History => self.history_view(ui),
            View::Send => self.send(ui),
            View::Receive => self.receive_page(ui, t),
            View::Wallet => self.wallet_view(ui),
            View::Node => self.node_view(ui),
        });
    }

    pub(super) fn private_balance(&self, key: &str) -> String {
        if self.hide {
            "••••••".into()
        } else {
            self.balance[key]
                .as_str()
                .and_then(|value| value.parse::<u64>().ok())
                .map_or_else(
                    || "—".into(),
                    |amount| crn(amount).trim_end_matches(" CRN").to_owned(),
                )
        }
    }

    pub(super) fn balance_number(&self, ui: &mut Ui, t: Theme, key: &str, size: f32) {
        ui.horizontal_wrapped(|ui| {
            let value = self.private_balance(key);
            let font_size = if value.chars().count() > 11 && ui.available_width() < 425.0 {
                size.min(29.0)
            } else {
                size
            };
            let color = if self.hide
                || self.balance[key]
                    .as_str()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or_default()
                    == 0
            {
                t.text
            } else if matches!(key, "spendable" | "confirmed") {
                t.green
            } else {
                t.amber
            };
            ui.label(theme::title(value, font_size).color(color));
            ui.add(
                egui::Label::new(
                    theme::title("CRN", (size * 0.40).clamp(11.0, 17.0)).color(t.muted),
                )
                .extend(),
            );
        });
    }

    fn overview_page(&mut self, ui: &mut Ui, t: Theme) {
        if ui.available_width() >= 677.0 {
            let width = ui.available_width() - ui.spacing().item_spacing.x;
            let account_width = (width * 0.56).floor();
            ui.horizontal_top(|ui| {
                theme::column(ui, account_width, |ui| self.balance_card(ui, t));
                theme::column(ui, width - account_width, |ui| self.funds_card(ui, t));
            });
        } else {
            self.balance_card(ui, t);
            ui.add_space(3.0);
            self.funds_card(ui, t);
        }
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::title("Recent activity", 22.0));
            if theme::action(ui, t, "View activity", false).clicked() {
                self.view = View::History;
            }
        });
        if let Some(rows) = self.history["entries"]
            .as_array()
            .filter(|rows| !rows.is_empty())
        {
            self.activity_rows(ui, t, &rows[..rows.len().min(3)], false);
        } else {
            theme::card(ui, t, |ui| {
                theme::caption(
                    ui,
                    t,
                    if self.address.is_empty() {
                        "Unlock a wallet to see its activity."
                    } else if self.status.is_null() {
                        "Connect your node to see confirmed payments."
                    } else if self.history.is_null() {
                        "Open Activity to load confirmed payments."
                    } else {
                        "No confirmed activity for this wallet."
                    },
                );
            });
        }
        ui.add_space(8.0);
        self.connection_cards(ui, t);
        self.recovery_card(ui, t);
    }

    fn funds_card(&self, ui: &mut Ui, t: Theme) {
        theme::card(ui, t, |ui| {
            ui.label(theme::title("Funds breakdown", 20.0));
            for (label, key) in [
                ("Confirmed", "confirmed"),
                ("Unconfirmed", "unconfirmed"),
                ("Awaiting maturity", "immature"),
                ("Reserved", "reserved"),
            ] {
                ui.separator();
                if ui.available_width() >= 242.0 {
                    ui.horizontal(|ui| {
                        theme::caption(ui, t, label);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // The value uses a left-to-right layout to keep the unit after the number.
                            ui.horizontal(|ui| self.balance_number(ui, t, key, 17.0));
                        });
                    });
                } else {
                    theme::caption(ui, t, label);
                    self.balance_number(ui, t, key, 17.0);
                }
            }
        });
    }

    fn balance_card(&mut self, ui: &mut Ui, t: Theme) {
        let t = theme::portfolio_theme(t);
        theme::accent_card(ui, t, t.purple, t.surface, |ui| {
            t.apply(ui);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(theme::title("Spendable balance", 16.0).color(t.muted));
                self.visibility_control(ui, t);
            });
            ui.add_space(8.0);
            self.balance_number(ui, t, "spendable", 48.0);
            theme::caption(
                ui,
                t,
                if self.address.is_empty() {
                    "Unlock or create a wallet to get started."
                } else if self.balance.is_null() {
                    "Connect your node to load your balance."
                } else {
                    "Total available across your wallet"
                },
            );
            ui.add_space(9.0);
            ui.horizontal_wrapped(|ui| {
                if self.address.is_empty() {
                    let saved = self.wallet.path().is_file();
                    if theme::action(
                        ui,
                        t,
                        if saved {
                            "Unlock wallet"
                        } else {
                            "Choose a wallet"
                        },
                        true,
                    )
                    .clicked()
                    {
                        if saved {
                            self.open_wallet_page();
                        } else {
                            self.wallet_picker = true;
                        }
                    }
                } else {
                    if theme::action(ui, t, "Send", true).clicked() {
                        self.view = View::Send;
                    }
                    if theme::action(ui, t, "Receive", false).clicked() {
                        self.view = View::Receive;
                    }
                }
            });
        });
    }

    fn recovery_card(&mut self, ui: &mut Ui, t: Theme) {
        theme::card(ui, t, |ui| {
            theme::badge(ui, Icon::Shield, t.soft, t.purple);
            ui.label(theme::title("Backup & recovery", 21.0));
            theme::caption(
                ui,
                t,
                "Keep a copy of your encrypted wallet and its password so you can recover your coins.",
            );
            ui.add_space(4.0);
            if theme::action(ui, t, "Manage backup", false).clicked() {
                self.view = View::Wallet;
            }
        });
    }

    fn connection_cards(&mut self, ui: &mut Ui, t: Theme) {
        let width = ui.available_width();
        if width >= 630.0 {
            ui.columns(2, |columns| {
                self.node_card(&mut columns[0], t);
                self.phone_card(&mut columns[1], t);
            });
        } else {
            self.node_card(ui, t);
            self.phone_card(ui, t);
        }
    }

    fn node_card(&mut self, ui: &mut Ui, t: Theme) {
        theme::card(ui, t, |ui| {
            ui.horizontal(|ui| {
                theme::badge(ui, Icon::Node, t.soft, t.purple);
                ui.vertical(|ui| {
                    ui.label(theme::title("Your node", 18.0));
                    self.connection_status(ui, t);
                });
            });
            if theme::action(ui, t, "Node & mining", false).clicked() {
                self.view = View::Node;
            }
        });
    }

    fn phone_card(&mut self, ui: &mut Ui, t: Theme) {
        theme::card(ui, t, |ui| {
            ui.horizontal(|ui| {
                theme::badge(ui, Icon::Phone, t.soft, t.purple);
                ui.vertical(|ui| {
                    ui.label(theme::title("Connect my phone", 18.0));
                    theme::caption(ui, t, "Show a one-time pairing QR code.");
                });
            });
            if theme::action(ui, t, "Pair a phone", false).clicked() {
                self.connect_phone(ui.ctx());
            }
        });
    }

    pub(super) fn connection_status(&self, ui: &mut Ui, t: Theme) {
        let (label, ink) = if self.status.is_null() {
            ("Not connected", t.amber)
        } else {
            ("Node connected", t.green)
        };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(6.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 3.0, ink);
            ui.label(theme::title(label, 13.0).color(ink));
        });
    }

    fn receive_page(&mut self, ui: &mut Ui, t: Theme) {
        theme::card(ui, t, |ui| {
            if self.address.is_empty() {
                theme::badge(ui, Icon::Receive, t.soft, t.purple);
                ui.label(theme::title("Set up a wallet to receive CRN", 22.0));
                theme::caption(
                    ui,
                    t,
                    "Your address and receiving QR appear once the wallet is open.",
                );
                if theme::action(ui, t, "Open wallet setup", true).clicked() {
                    self.view = View::Wallet;
                }
                return;
            }
            ui.vertical_centered(|ui| {
                ui.label(theme::title(network_name(self.network), 14.0).color(t.purple));
                ui.label(theme::title("Your receiving address", 24.0));
                theme::caption(ui, t, "Share your address or have the sender scan this QR.");
                ui.add_space(8.0);
                if let Ok(code) = QrCode::new(self.address.as_bytes()) {
                    Frame::new()
                        .fill(t.inset)
                        .stroke(Stroke::new(1.0, t.line))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            draw_address_code(ui, &code, 230.0, "Receiving address QR code");
                        });
                }
                ui.add_space(10.0);
                ui.scope(|ui| {
                    ui.set_width(ui.available_width().min(510.0));
                    theme::readonly(ui, &self.address);
                });
                ui.add_space(4.0);
                if theme::action(ui, t, "Copy address", true).clicked() {
                    ui.ctx().copy_text(self.address.clone());
                    self.notify(Notice::Success("Address copied.".into()));
                    ui.ctx().request_repaint();
                }
            });
        });
    }

    fn connect_phone(&mut self, ctx: &egui::Context) {
        self.invite = None;
        let (net, dir, _) = self.paths();
        self.start(ctx, move || {
            let endpoint = Endpoint::for_profile(&dir, net).map_err(|_| "Start or select your node before pairing a phone.")?;
            let invite = endpoint.call("phone-invite", json!({})).map_err(|error| {
                if error.to_string() == "phone-listener-disabled" {
                    "Phone access is off for this node. In Node & mining, stop it and start it again from Cairn.".into()
                } else { error }
            })?;
            Ok(Update::Invitation(Zeroizing::new(cairn_rust::wire::text(&invite, "invitation")?.to_owned())))
        });
    }

    fn pairing_dialog(&mut self, ctx: &egui::Context, t: Theme) {
        let now = Instant::now();
        if self
            .invite
            .as_ref()
            .is_some_and(|(_, expiry)| *expiry <= now)
        {
            self.invite = None;
        }
        let Some((invite, expiry)) = &self.invite else {
            return;
        };
        ctx.request_repaint_after(
            expiry
                .saturating_duration_since(now)
                .min(Duration::from_secs(1)),
        );
        let max_width = (ctx.content_rect().width() - 78.0).clamp(180.0, 334.0);
        let modal = egui::Modal::new(egui::Id::unique("pair_phone"))
            .frame(t.panel())
            .show(ctx, |ui| {
                t.apply(ui);
                ui.set_width(max_width);
                ui.vertical_centered(|ui| {
                    theme::badge(ui, Icon::Phone, t.soft, t.purple);
                    ui.label(theme::title("Connect my phone", 24.0));
                    theme::caption(
                        ui,
                        t,
                        "In Cairn on your phone, open Settings and scan this invitation.",
                    );
                    ui.add_space(6.0);
                    if let Ok(code) = QrCode::new(invite.as_bytes()) {
                        draw_address_code(ui, &code, 252.0, "Private phone pairing QR code");
                    }
                    let seconds = expiry.saturating_duration_since(now).as_secs();
                    theme::caption(
                        ui,
                        t,
                        format!(
                            "{}  ·  Expires in {}:{:02}",
                            network_name(self.network),
                            seconds / 60,
                            seconds % 60
                        ),
                    );
                    theme::action(ui, t, "Close", true).clicked()
                })
                .inner
            });
        if modal.inner || modal.should_close() {
            self.invite = None;
        }
    }
}
