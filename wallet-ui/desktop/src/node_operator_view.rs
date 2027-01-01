use std::{sync::Arc, time::Duration};

use cairn::{
    Network,
    node::{BlockInspection, BlockQuery},
    transaction::Transaction,
};
use cairn_wallet_desktop::{
    operator_shell,
    style::{self, Icon, Theme},
};
use eframe::egui::{self, RichText, Ui, vec2};

use super::{Inspection, NodeApp, Phase, Removal, Screen, Snapshot};

const DESTINATIONS: [(Screen, &str, Icon); 4] = [
    (Screen::Overview, "Overview", Icon::Dashboard),
    (Screen::Network, "Network", Icon::Network),
    (Screen::Blockchain, "Blockchain", Icon::Activity),
    (Screen::Settings, "Settings", Icon::Settings),
];

pub(super) fn show(app: &mut NodeApp, ui: &mut Ui) {
    let theme = Theme::new(ui.visuals().dark_mode);
    theme.apply(ui);
    let frame = egui::Frame::new().fill(theme.canvas).inner_margin(16.);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(1120.));
        header(app, ui, theme);
        ui.add_space(2.);
        style::control_row(ui, |ui| {
            let compact = ui.available_width() < 490.;
            for (screen, label, icon) in DESTINATIONS {
                if style::action(
                    ui,
                    theme,
                    label,
                    (!compact).then_some(icon),
                    app.screen == screen,
                    vec2(0., 33.),
                )
                .clicked()
                {
                    if screen != Screen::Network {
                        app.close_setup();
                    }
                    app.screen = screen;
                    app.reveal_password = false;
                    app.connection_qr = None;
                }
            }
        });
        ui.add_space(2.);
        egui::ScrollArea::vertical()
            .id_salt(app.screen)
            .show(ui, |ui| {
                match app.screen {
                    Screen::Overview => overview(app, ui, theme),
                    Screen::Network => network(app, ui, theme),
                    Screen::Blockchain => blockchain(app, ui, theme),
                    Screen::Settings => settings(app, ui, theme),
                }
                ui.add_space(8.);
            });
    });
    removal_dialog(app, ui, theme);
    if let Some(message) = app.wallet_notice.take() {
        app.notice.set(message, theme.green);
    }
    if !app.error.is_empty() {
        app.notice.set(std::mem::take(&mut app.error), theme.red);
    }
    app.notice.show(ui.ctx(), theme);
}

fn removal_dialog(app: &mut NodeApp, ui: &Ui, theme: Theme) {
    let (index, pending) = match app.removal {
        Some(Removal::Confirm(index)) => (index, None),
        Some(Removal::Stopping(index)) => (index, Some("Stopping this node…")),
        Some(Removal::Saving(index, _)) => (index, Some("Updating saved nodes…")),
        None => return,
    };
    let node = &app.nodes.0[index];
    let dialog = style::dialog(ui.ctx(), theme, "remove-node", 420., |ui| {
        ui.label(style::heading("Remove saved node?", 20., theme.ink));
        ui.label(network_name(node.config.network));
        ui.label(node.config.directory.display().to_string());
        if let Some(status) = pending {
            ui.label(status);
            return false;
        }
        if node.job.is_some() {
            ui.label("Cairn will stop this node before removing it.");
        }
        ui.label("The node disappears from this list. Its database and identity stay on disk. You can reopen the folder later.");
        style::control_row(ui, |ui| {
            if style::action(ui, theme, "Cancel", None, false, vec2(0., 34.)).clicked() {
                app.removal = None;
            }
            style::action(
                ui,
                theme,
                "Remove node",
                Some(Icon::Trash),
                false,
                vec2(0., 34.),
            )
            .clicked()
        })
        .inner
    });
    if dialog.inner {
        app.confirm_removal();
    } else if pending.is_none() && dialog.should_close() {
        app.removal = None;
    }
}

fn header(app: &NodeApp, ui: &mut Ui, theme: Theme) {
    let phase = app.phase();
    let (label, hue) = match phase {
        Phase::Stopped => ("Stopped", theme.quiet),
        Phase::Starting => ("Starting", theme.amber),
        Phase::Running => ("Running", theme.green),
        Phase::Stopping => ("Stopping", theme.amber),
    };
    let narrow = ui.available_width() < 560.;
    ui.horizontal(|ui| {
        ui.heading(style::heading("CAIRN Node", 24., theme.ink));
        if let Some(node) = app.selected_node() {
            let folder = &node.config.directory;
            let name = folder
                .file_name()
                .map_or_else(|| folder.to_string_lossy(), |name| name.to_string_lossy());
            let controls = if phase == Phase::Stopped { 0. } else { 108. };
            let status = if narrow { 0. } else { 195. };
            let width = (ui.available_width() - controls - status).clamp(50., 210.);
            ui.add_sized(
                vec2(width, 33.),
                egui::Label::new(style::heading(name.into_owned(), 14., theme.ink)).truncate(),
            )
            .on_hover_text(folder.to_string_lossy());
            if !narrow {
                ui.label(RichText::new(network_name(node.config.network)).color(theme.quiet));
                style::signal(ui, theme, label, hue, 13.);
            }
        } else {
            ui.label(RichText::new("No node selected").color(theme.quiet));
        }
        if phase != Phase::Stopped {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(phase != Phase::Stopping, |ui| {
                    if style::action(ui, theme, "Stop node", None, false, vec2(96., 34.)).clicked()
                    {
                        app.stop();
                    }
                });
            });
        }
    });
    if narrow
        && (app.screen != Screen::Overview || app.setup_open)
        && let Some(node) = app.selected_node()
    {
        ui.horizontal(|ui| {
            ui.label(RichText::new(network_name(node.config.network)).color(theme.quiet));
            style::signal(ui, theme, label, hue, 13.);
        });
    }
}

fn blockchain(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    let height = app
        .selected_node()
        .and_then(|node| node.snapshot.status.as_ref())
        .map(|status| status.status.height);
    let can_submit = app.phase() == Phase::Running && app.inspection.waiting.is_none();
    style::card(ui, theme, 12, |ui| {
        if app.phase() != Phase::Running {
            ui.label("Select a running local node to inspect its chain.");
        }
        let wide = ui.available_width() >= 570.;
        let mut submit = false;
        let mut latest = false;
        let mut content = |ui: &mut Ui| {
            let label = ui.label(style::heading("Block lookup", 15., theme.ink));
            let width = if wide {
                (ui.available_width() - 260.).max(100.)
            } else {
                ui.available_width()
            };
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut app.inspection.input)
                        .char_limit(128)
                        .desired_width(width)
                        .hint_text("Height or 128-character block ID"),
                )
                .labelled_by(label.id);
            submit = input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.add_enabled_ui(can_submit, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if style::action(ui, theme, "Inspect block", None, true, vec2(120., 34.))
                        .clicked()
                    {
                        submit = true;
                    }
                    if height.is_some()
                        && style::action(ui, theme, "Latest block", None, false, vec2(120., 34.))
                            .clicked()
                    {
                        latest = true;
                    }
                });
            });
        };
        if wide {
            ui.horizontal(content);
        } else {
            content(ui);
        }
        if let Some(height) = height.filter(|_| latest) {
            app.inspection.input = height.to_string();
            app.inspect(BlockQuery::Height(height));
        } else if can_submit && submit {
            match Inspection::query(&app.inspection.input) {
                Ok(query) => app.inspect(query),
                Err(error) => app.inspection.result = Some(Err(error.into())),
            }
        }
        if app.inspection.waiting.is_some() {
            ui.label("Reading the selected node’s archive…");
        }
    });
    match &app.inspection.result {
        Some(Ok(block)) => block_details(ui, theme, block, &mut app.inspection.page),
        Some(Err(error)) => {
            let message = match error.as_str() {
                "unknown-active-height" => "The selected chain does not have that height.",
                "block-body-unavailable" => "The selected node does not have that block body.",
                "block-pruned" => {
                    "This node discarded the block body. Use an archival node to inspect it."
                }
                _ => error,
            };
            app.notice.set(message, theme.amber);
            app.inspection.result = None;
        }
        None => {}
    }
}

fn block_details(ui: &mut Ui, theme: Theme, inspection: &BlockInspection, page: &mut usize) {
    let block = &inspection.block;
    let header = &block.header;
    let transactions = block.transactions();
    style::card(ui, theme, 12, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(style::heading(
                format!("Block {}", header.height),
                17.,
                theme.ink,
            ));
            let (label, color) = if inspection.active {
                ("Active at lookup", theme.green)
            } else {
                ("Outside the active chain at lookup", theme.amber)
            };
            style::signal(ui, theme, label, color, 13.);
            ui.label(
                RichText::new(format!("Tip at lookup · {}", inspection.tip_height))
                    .color(theme.quiet),
            );
        });
        ui.separator();
        let timestamp = i64::try_from(header.time)
            .ok()
            .and_then(|value| time::OffsetDateTime::from_unix_timestamp(value).ok())
            .map_or_else(
                || header.time.to_string(),
                |time| {
                    format!(
                        "{} · {:02}:{:02}:{:02}",
                        time.date(),
                        time.hour(),
                        time.minute(),
                        time.second()
                    )
                },
            );
        let work =
            cairn::pow::work(&header.target).map_or_else(|_| "—".into(), |value| value.to_string());
        style::metrics(
            ui,
            theme,
            &[
                ("Block time · UTC", timestamp),
                (
                    "Encoded size",
                    format!("{} bytes", inspection.encoded_bytes),
                ),
                ("Nonce", header.nonce.to_string()),
                ("Block work", work),
                ("Transactions", transactions.len().to_string()),
            ],
            165.,
        );
        ui.separator();
        style::identity(ui, theme, "Block ID", &hex::encode(inspection.id));
        egui::CollapsingHeader::new("Parent, witness root and target")
            .id_salt(inspection.id)
            .show(ui, |ui| {
                for (label, id) in [
                    ("Parent ID", &header.parent),
                    ("Witness root", &header.witness_root),
                    ("Target", &header.target),
                ] {
                    identifier(ui, theme, label, &hex::encode(id));
                }
                if let Some(next) = inspection.next {
                    identifier(ui, theme, "Next active block", &hex::encode(next));
                }
                style::reading(ui, theme, "Unix timestamp", &header.time.to_string());
            });
    });
    const PAGE_SIZE: usize = 16;
    style::card(ui, theme, 12, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(style::heading(
                format!("Transactions ({})", transactions.len()),
                16.,
                theme.ink,
            ));
            let rewards = transactions
                .iter()
                .filter(|tx| tx.body().is_coinbase())
                .count();
            if !transactions.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "{rewards} rewards · {} transfers",
                        transactions.len() - rewards
                    ))
                    .color(theme.quiet),
                );
            }
        });
        if transactions.is_empty() {
            ui.label("This block has no transactions.");
            return;
        }
        let pages = transactions.len().div_ceil(PAGE_SIZE);
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                if *page > 0
                    && style::action(ui, theme, "Previous page", None, false, vec2(0., 32.))
                        .clicked()
                {
                    *page -= 1;
                }
                ui.label(format!("Page {} of {pages}", *page + 1));
                if *page + 1 < pages
                    && style::action(ui, theme, "Next page", None, false, vec2(0., 32.)).clicked()
                {
                    *page += 1;
                }
            });
        }
        for (index, transaction) in transactions
            .iter()
            .enumerate()
            .skip(*page * PAGE_SIZE)
            .take(PAGE_SIZE)
        {
            let body = transaction.body();
            let kind = if body.is_coinbase() {
                "Coinbase"
            } else {
                "Transfer"
            };
            egui::CollapsingHeader::new(format!(
                "{} · {kind} · {} outputs · {}…{}",
                index + 1,
                body.outputs.len(),
                hex::encode(&transaction.id()[..4]),
                hex::encode(&transaction.id()[60..])
            ))
            .id_salt((inspection.id, index))
            .show(ui, |ui| transaction_details(ui, theme, transaction));
        }
    });
}

fn transaction_details(ui: &mut Ui, theme: Theme, transaction: &Transaction) {
    let body = transaction.body();
    identifier(ui, theme, "Transaction ID", &hex::encode(transaction.id()));
    identifier(
        ui,
        theme,
        "Witness ID",
        &hex::encode(transaction.witness_id()),
    );
    row(ui, theme, "Inputs", &body.inputs.len().to_string());
    for point in &body.inputs {
        identifier(
            ui,
            theme,
            "Spent output",
            &format!("{}:{}", hex::encode(point.txid), point.index),
        );
    }
    for output in &body.outputs {
        identifier(
            ui,
            theme,
            &format!("Output · {} grains", output.amount),
            &cairn::crypto::address(body.network, &output.owner),
        );
    }
}

fn identifier(ui: &mut Ui, theme: Theme, label: &str, value: &str) {
    ui.label(RichText::new(label).color(theme.quiet));
    ui.add(
        egui::Label::new(RichText::new(value).monospace())
            .wrap()
            .selectable(true),
    );
}

fn overview(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    if app.setup_open {
        inline_setup(app, ui, theme);
        return;
    }
    node_cards(app, ui, theme);
    let Some((index, node)) = app.selected.zip(app.selected_node()) else {
        return;
    };
    let snapshot = Arc::clone(&node.snapshot);
    let status = snapshot.status.as_deref();
    let phase = node.phase();
    let directory = node.config.directory.to_string_lossy().into_owned();
    let prune = node.config.prune;
    let services = public_services(node);
    let bootstraps = snapshot
        .connection
        .as_ref()
        .map_or(node.config.bootstrap.len(), |connection| {
            connection.bootstrap_count
        });
    style::card(ui, theme, 12, |ui| {
        ui.horizontal(|ui| {
            ui.label(style::heading("Node details", 16., theme.ink));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if phase == Phase::Stopped {
                    if style::action(ui, theme, "Set up restart", None, false, vec2(0., 32.))
                        .clicked()
                    {
                        app.prepare_restart(index);
                    }
                } else if let Some(status) = status
                    && style::action(ui, theme, "Inspect tip", None, false, vec2(0., 32.)).clicked()
                {
                    app.screen = Screen::Blockchain;
                    app.inspection.input = status.status.height.to_string();
                    app.inspect(BlockQuery::Id(status.status.tip));
                }
                if style::action(ui, theme, "Connection details", None, false, vec2(0., 32.))
                    .clicked()
                {
                    app.screen = Screen::Network;
                }
            });
        });
        ui.separator();
        if phase != Phase::Stopped {
            if snapshot.status_stale(std::time::Instant::now()) {
                let age = snapshot
                    .status_at
                    .unwrap_or_else(std::time::Instant::now)
                    .elapsed()
                    .as_secs();
                style::signal(
                    ui,
                    theme,
                    &format!("Last known · {age} s ago"),
                    theme.amber,
                    13.,
                );
            }
            if let Some(status) = status
                && !snapshot.status_stale(std::time::Instant::now())
            {
                let progress = match status.sync {
                    cairn::node::PeerSync::Checked => {
                        Some("Peers checked · no further blocks offered".to_owned())
                    }
                    cairn::node::PeerSync::Downloading { reported_height } => {
                        let remaining = reported_height
                            .and_then(|tip| tip.checked_sub(status.status.height))
                            .filter(|n| *n > 0);
                        Some(match remaining {
                            Some(1) => "Syncing · about 1 block left by peer height".to_owned(),
                            Some(n) => format!("Syncing · about {n} blocks left by peer height"),
                            None => "Checking offered blocks".to_owned(),
                        })
                    }
                    cairn::node::PeerSync::Unknown => None,
                };
                if let Some(progress) = progress {
                    ui.label(RichText::new(progress).color(theme.quiet).size(13.));
                }
            }
            let missing = || "—".to_owned();
            style::metrics(
                ui,
                theme,
                &[
                    (
                        "Uptime",
                        snapshot
                            .connection
                            .as_ref()
                            .map_or_else(missing, |c| elapsed(c.started.elapsed())),
                    ),
                    (
                        "Peer sessions",
                        status.map_or_else(missing, |s| s.peer_sessions.to_string()),
                    ),
                    ("Outbound check", peer_check(status)),
                    ("Chain database", snapshot.bytes.map_or_else(missing, bytes)),
                    (
                        "Cumulative work",
                        status.map_or_else(missing, |s| s.chain_work.clone()),
                    ),
                    (
                        "Next block work",
                        status.map_or_else(missing, |s| s.next_block_work.clone()),
                    ),
                ],
                115.,
            );
            if let Some(issue) = status.and_then(|s| s.peer_issue.as_deref()) {
                ui.add(egui::Label::new(RichText::new(issue).color(theme.amber)).wrap());
            }
            ui.separator();
        }
        style::split(
            ui,
            app,
            740.,
            0.53,
            |app, ui| {
                if let Some(status) = status
                    && style::identity(ui, theme, "Tip block ID", &hex::encode(status.status.tip))
                {
                    record_copy(app, ui);
                }
                style::reading(ui, theme, "Profile folder", &directory);
            },
            |_, ui| {
                style::reading(ui, theme, "Public services", &services);
                style::reading(
                    ui,
                    theme,
                    "Bootstrap nodes",
                    &format!("{bootstraps} configured"),
                );
            },
        );
        if let Some(storage) = status.and_then(|s| s.pruned_storage) {
            style::reading(
                ui,
                theme,
                "Retained block data",
                &format!(
                    "{} / {} MiB · {} discarded",
                    bytes(storage.retained_bytes),
                    storage.limit.mib(),
                    storage.discarded_blocks
                ),
            );
        } else if let Some(limit) = prune {
            style::reading(
                ui,
                theme,
                "Retained block limit",
                &format!("{} MiB", limit.mib()),
            );
        }
    });
}

fn public_services(node: &super::NodeSession) -> String {
    let enabled = [
        (node.config.open_peers, "Peers"),
        (node.services.wallet_sync, "Wallet sync"),
        (node.services.mining, "Mining"),
    ]
    .into_iter()
    .filter_map(|(enabled, label)| enabled.then_some(label))
    .collect::<Vec<_>>();
    if enabled.is_empty() {
        "None".into()
    } else {
        enabled.join(" · ")
    }
}

fn peer_check(status: Option<&cairn::node::LocalStatus>) -> String {
    status.and_then(|s| s.last_peer_check).map_or_else(
        || "—".to_owned(),
        |at| {
            let seconds = cairn::now().saturating_sub(at);
            if seconds < 60 {
                format!("{seconds} s ago")
            } else {
                elapsed(Duration::from_secs(seconds))
            }
        },
    )
}

fn card_metrics(ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    let counts = snapshot.status.as_ref().map_or_else(
        || "Height —  ·  Peers —  ·  Pending —".into(),
        |status| {
            format!(
                "Height {}  ·  Peers {}  ·  Pending {}",
                status.status.height, status.peer_count, status.pending
            )
        },
    );
    let traffic = snapshot.traffic.aggregate;
    let stale = snapshot.status_stale(std::time::Instant::now());
    ui.horizontal(|ui| {
        let counts = if stale {
            format!("Last known · {counts}")
        } else {
            counts
        };
        let remaining = ui.available_width();
        ui.add_sized(
            vec2((remaining - 196.).max(100.), 16.),
            egui::Label::new(RichText::new(counts).size(12.).color(if stale {
                theme.amber
            } else {
                theme.ink
            }))
            .truncate(),
        )
        .on_hover_text("Validated block height, distinct peers, and pending transactions");
        for (label, glyph, rate, total) in [
            (
                "Download",
                Icon::Download,
                traffic.per_second.map(|value| value.downloaded),
                traffic.total.downloaded,
            ),
            (
                "Upload",
                Icon::Upload,
                traffic.per_second.map(|value| value.uploaded),
                traffic.total.uploaded,
            ),
        ] {
            let value = rate.map_or_else(
                || "—".into(),
                |rate| format!("{}/s", cairn::traffic::format_bytes(rate)),
            );
            let description = format!(
                "{label} {value} · {} this session",
                cairn::traffic::format_bytes(total)
            );
            ui.allocate_ui_with_layout(
                vec2(91., 16.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 3.;
                    let (slot, _) = ui.allocate_exact_size(vec2(13., 13.), egui::Sense::hover());
                    style::icon(ui.painter(), slot.center(), 12., glyph, theme.teal);
                    let response =
                        ui.add(egui::Label::new(style::figure(value, 12., theme.ink)).truncate());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Label, true, &description)
                    });
                },
            )
            .response
            .on_hover_text(description);
        }
    });
}

fn card_endpoint(ui: &mut Ui, theme: Theme, endpoint: std::net::SocketAddr) -> bool {
    ui.label(RichText::new("Advertised").size(12.).color(theme.quiet));
    let address = endpoint.to_string();
    let width = ui
        .painter()
        .layout_no_wrap(address.clone(), egui::FontId::monospace(12.), theme.ink)
        .size()
        .x;
    let available = (ui.available_width() - 24. - ui.spacing().item_spacing.x).max(12.);
    ui.add_sized(
        vec2(width.min(available), 18.),
        egui::Label::new(RichText::new(&address).monospace().size(12.)).truncate(),
    )
    .on_hover_text(&address);
    let (rect, button) = ui.allocate_exact_size(vec2(24., 18.), egui::Sense::click());
    let label = "Copy advertised IP and port";
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let color = if button.hovered() || button.has_focus() {
        theme.teal
    } else {
        theme.quiet
    };
    style::icon(ui.painter(), rect.center(), 13., Icon::Copy, color);
    if button.on_hover_text(label).clicked() {
        ui.ctx().copy_text(address);
        return true;
    }
    false
}

#[cfg(test)]
#[test]
fn advertised_copy_preserves_the_full_ipv6_address_under_truncation() {
    let ctx = egui::Context::default();
    style::fonts(&ctx);
    let endpoint = "[2001:db8:1234:5678:9abc:def0:1234:5678]:49371"
        .parse()
        .unwrap();
    let pos = std::cell::Cell::new(egui::Pos2::ZERO);
    let draw = |events| {
        cairn_wallet_desktop::headless_frame(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(240., 120.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let row = ui.horizontal(|ui| card_endpoint(ui, Theme::new(false), endpoint));
                pos.set(row.response.rect.right_center() - vec2(12., 0.));
            },
        )
    };
    draw(Vec::new());
    let click = pos.get();
    let mut events = vec![egui::Event::PointerMoved(click)];
    for pressed in [true, false] {
        events.push(egui::Event::PointerButton {
            pos: click,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    let output = draw(events);
    assert!(
        output
            .platform_output
            .commands
            .iter()
            .any(|command| matches!(command,
                egui::OutputCommand::CopyText(text) if text == &endpoint.to_string()
            ))
    );
}

fn node_cards(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    ui.horizontal(|ui| {
        ui.label(style::heading("Local nodes", 17., theme.ink));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if style::action(ui, theme, "Add node", Some(Icon::Plus), true, vec2(0., 32.)).clicked()
            {
                app.add_node();
            }
        });
    });
    if app.nodes.0.is_empty() {
        ui.label(RichText::new("Create a node or open an existing profile.").color(theme.quiet));
    }
    let mut select = None;
    let mut restart = None;
    let mut remove = None;
    let mut copied = false;
    let mut draw = |ui: &mut Ui, index, node: &super::NodeSession| {
        let selected = app.selected == Some(index);
        let phase = node.phase();
        let (state, hue) = match phase {
            Phase::Stopped => ("Stopped", theme.quiet),
            Phase::Starting => ("Starting", theme.amber),
            Phase::Running => ("Running", theme.green),
            Phase::Stopping => ("Stopping", theme.amber),
        };
        ui.push_id(index, |ui| {
            let snapshot = &node.snapshot;
            let connection = snapshot.connection.as_deref();
            let listener = connection.map_or(node.config.bind, |c| c.listener);
            let advertised = connection
                .map(|c| c.peer.endpoint)
                .or(node.config.advertise);
            let folder = &node.config.directory;
            let name = folder
                .file_name()
                .map_or_else(|| folder.to_string_lossy(), |name| name.to_string_lossy());
            let width = ui.available_width();
            let height = 100. + if advertised.is_some() { 22. } else { 0. };
            let bounds = egui::Rect::from_min_size(ui.next_widget_position(), vec2(width, height));
            // Register the card before its lifecycle button so the button takes precedence.
            let hit = ui.interact(
                bounds,
                ui.scope_id().with("node-card"),
                egui::Sense::click(),
            );
            hit.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name)
            });
            let fill = if selected {
                theme.selected
            } else if hit.hovered() {
                theme.hover_fill(theme.paper)
            } else {
                theme.paper
            };
            if hit.clicked() && !selected {
                select = Some(index);
            }
            style::panel(ui, theme, fill, 8, |ui| {
                ui.spacing_mut().item_spacing = vec2(6., 3.);
                ui.spacing_mut().interact_size.y = 15.;
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 215.).max(60.);
                    ui.allocate_ui_with_layout(
                        vec2(name_width, 32.),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(name_width);
                            ui.add(
                                egui::Label::new(style::heading(name.into_owned(), 15., theme.ink))
                                    .truncate(),
                            )
                            .on_hover_text(folder.to_string_lossy());
                        },
                    );
                    style::signal(ui, theme, state, hue, 12.);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let enabled = app.wallet_edit.is_none()
                            && !app.close_when_stopped
                            && phase != Phase::Stopping;
                        let (slot, button) = ui.allocate_exact_size(
                            vec2(28., 32.),
                            if enabled {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        let label = format!("Remove node {}", folder.display());
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label)
                        });
                        let color = if enabled && (button.hovered() || button.has_focus()) {
                            theme.red
                        } else {
                            theme.quiet
                        };
                        style::icon(ui.painter(), slot.center(), 16., Icon::Trash, color);
                        if button.on_hover_text(label).clicked() {
                            remove = Some(index);
                        }
                        if selected && phase != Phase::Stopped {
                            ui.label(style::heading("Selected", 12., theme.teal));
                        } else if ui
                            .add_enabled_ui(phase != Phase::Stopping, |ui| {
                                style::action(
                                    ui,
                                    theme,
                                    if phase == Phase::Stopped {
                                        "Restart…"
                                    } else {
                                        "Stop"
                                    },
                                    None,
                                    false,
                                    vec2(78., 32.),
                                )
                            })
                            .inner
                            .clicked()
                        {
                            if phase == Phase::Stopped {
                                restart = Some(index);
                            } else {
                                node.stop();
                            }
                        }
                    });
                });
                ui.horizontal(|ui| {
                    let storage = if node.config.prune.is_some() {
                        "Pruned"
                    } else {
                        "Archive"
                    };
                    let network = network_name(node.config.network);
                    ui.label(
                        RichText::new(format!("{network} · {storage}"))
                            .size(12.)
                            .color(theme.quiet),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if connection.is_some() {
                            "Listen"
                        } else {
                            "Bind"
                        };
                        let address = format!("{label}  {listener}");
                        ui.add(
                            egui::Label::new(RichText::new(&address).size(12.).color(theme.quiet))
                                .truncate(),
                        )
                        .on_hover_text(address);
                    });
                });
                if let Some(address) = advertised {
                    copied |= ui.horizontal(|ui| card_endpoint(ui, theme, address)).inner;
                }
                ui.separator();
                if phase == Phase::Stopped {
                    ui.label(
                        RichText::new("Start this node to see its height, peers and traffic.")
                            .size(12.)
                            .color(theme.quiet),
                    );
                } else {
                    card_metrics(ui, theme, snapshot);
                }
            });
            if hit.has_focus() {
                ui.painter().rect_stroke(
                    bounds,
                    style::CARD_RADIUS,
                    egui::Stroke::new(2., theme.teal),
                    egui::StrokeKind::Inside,
                );
            }
        });
    };
    if ui.available_width() >= 800. {
        for (row, nodes) in app.nodes.0.chunks(2).enumerate() {
            ui.columns(2, |columns| {
                for (column, (offset, node)) in columns.iter_mut().zip(nodes.iter().enumerate()) {
                    draw(column, row * 2 + offset, node);
                }
            });
        }
    } else {
        for (index, node) in app.nodes.0.iter().enumerate() {
            draw(ui, index, node);
        }
    }

    if copied {
        record_copy(app, ui);
    }
    if let Some(index) = remove {
        app.removal = Some(Removal::Confirm(index));
    } else if let Some(index) = select {
        app.select(index);
    }
    if let Some(index) = restart {
        app.select(index);
        app.prepare_restart(index);
    }
}

fn setup(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    let enabled = !app.close_when_stopped;
    ui.add_enabled_ui(enabled, |ui| {
        style::split(
            ui,
            app,
            784.,
            0.5,
            |app, ui| profile_card(app, ui, theme),
            |app, ui| listener_card(app, ui, theme),
        );
        let running = app
            .selected_node()
            .filter(|node| node.phase() == Phase::Running)
            .map(|node| {
                RichText::new(format!(
                    "{} continues running",
                    node.config
                        .directory
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ))
                .color(theme.quiet)
                .size(12.)
            });
        let wide = ui.available_width() >= 600.;
        style::control_row(ui, |ui| {
            if ui
                .add_enabled_ui(matches!(app.folder_status, Some(Ok(_))), |ui| {
                    style::action(
                        ui,
                        theme,
                        "Start node",
                        Some(Icon::Folder),
                        true,
                        vec2(0., 37.),
                    )
                })
                .inner
                .clicked()
            {
                app.error = app
                    .start()
                    .err()
                    .map_or_else(String::new, |error| error.to_string());
                ui.ctx().request_repaint();
            }
            if wide && let Some(message) = &running {
                ui.add(egui::Label::new(message.clone()).truncate());
            }
        });
        if !wide && let Some(message) = running {
            ui.label(message);
        }
    });
}

fn profile_card(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    style::card(ui, theme, 12, |ui| {
        ui.label(style::heading("Profile and storage", 16., theme.ink));
        style::control_row(ui, |ui| {
            ui.label("Network");
            operator_shell::network(ui, &mut app.network);
            ui.label("Storage");
            egui::ComboBox::from_id_salt("storage-mode")
                .selected_text(if app.prune { "Pruned" } else { "Archive" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.prune, false, "Archive");
                    ui.selectable_value(&mut app.prune, true, "Pruned");
                });
        });
        if app.prune {
            operator_shell::field(ui, "Retained block limit (MiB)", &mut app.prune_mib, "2048");
            ui.label(
                RichText::new("Indexes use additional disk space.")
                    .size(12.)
                    .color(theme.quiet),
            );
        }
        let label = ui.label("Profile folder");
        if app.restart_target.is_none() {
            ui.label(
                RichText::new(
                    "Use an empty folder for a new node or select an existing node folder.",
                )
                .size(12.)
                .color(theme.quiet),
            );
        }
        if app.restart_target.is_some() {
            ui.add(egui::Label::new(&app.directory).truncate())
                .on_hover_text(&app.directory);
        } else {
            let mut changed = false;
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 98.).max(48.);
                changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut app.directory)
                            .hint_text("Choose a new or existing folder")
                            .desired_width(width),
                    )
                    .labelled_by(label.id)
                    .changed();
                if style::action(ui, theme, "Browse", None, false, vec2(88., 34.)).clicked()
                    && let Some(directory) = rfd::FileDialog::new().pick_folder()
                {
                    app.directory = directory.to_string_lossy().into_owned();
                    changed = true;
                }
            });
            if changed {
                app.check_folder();
            }
        }
        let (summary, color) = match &app.folder_status {
            None => ("Choose a node folder.", theme.quiet),
            Some(Ok(true)) => ("New node · Creates a new chain and identity.", theme.teal),
            Some(Ok(false)) => (
                "Existing node · Uses the saved chain and identity.",
                theme.green,
            ),
            Some(Err(error)) => (error.as_str(), theme.red),
        };
        ui.label(RichText::new(summary).size(13.).color(color));
        let label = ui.label("Node identity password");
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 99.).max(48.);
            let password = ui
                .add(
                    egui::TextEdit::singleline(&mut *app.password)
                        .password(!app.reveal_password)
                        .hint_text("At least 12 bytes")
                        .desired_width(width),
                )
                .labelled_by(label.id);
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), password.id) {
                state.clear_undoer();
                state.store(ui.ctx(), password.id);
            }
            let (text, icon) = if app.reveal_password {
                ("Hide", Icon::EyeOff)
            } else {
                ("Show", Icon::Eye)
            };
            if style::action(ui, theme, text, Some(icon), false, vec2(82., 34.))
                .on_hover_text(format!("{text} node identity password"))
                .clicked()
            {
                app.reveal_password = !app.reveal_password;
            }
        });
        ui.label(
            RichText::new("Existing profiles keep their storage mode.")
                .color(theme.quiet)
                .size(12.),
        );
    });
}

fn listener_card(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    style::card(ui, theme, 12, |ui| {
        ui.label(style::heading("Listener and discovery", 16., theme.ink));
        style::split(
            ui,
            app,
            390.,
            0.5,
            |app, ui| operator_shell::field(ui, "Listen address", &mut app.bind, "127.0.0.1:0"),
            |app, ui| {
                operator_shell::field(
                    ui,
                    "Advertised address",
                    &mut app.advertise,
                    "Automatic when blank",
                )
            },
        );
        let label = ui.label("Bootstrap nodes");
        ui.add(
            egui::TextEdit::multiline(&mut app.bootstrap)
                .hint_text("One IP address and port per line")
                .desired_width(f32::INFINITY)
                .desired_rows(3),
        )
        .labelled_by(label.id);
        style::control_row(ui, |ui| {
            ui.label(RichText::new("Public services").color(theme.quiet));
            for (label, value, width) in [
                ("Peers", &mut app.open_peers, 72.),
                ("Wallet sync", &mut app.services.wallet_sync, 109.),
                ("Mining", &mut app.services.mining, 81.),
            ] {
                ui.allocate_ui_with_layout(
                    vec2(width, 34.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        style::toggle(ui, theme, value, label);
                    },
                );
            }
        });
    });
}

fn inline_setup(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    style::control_row(ui, |ui| {
        ui.label(style::heading(
            if app.restart_target.is_some() {
                "Restart selected node"
            } else {
                "Add node"
            },
            19.,
            theme.ink,
        ));
        if app.selected_node().is_some()
            && style::action(ui, theme, "Cancel setup", None, false, vec2(0., 32.)).clicked()
        {
            app.close_setup();
        }
    });
    if app.setup_open || app.selected_node().is_none() {
        setup(app, ui, theme);
    }
}

fn network(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    if app.setup_open || app.selected_node().is_none() {
        inline_setup(app, ui, theme);
        return;
    }
    style::control_row(ui, |ui| {
        let mut index = app.selected.unwrap_or_default();
        let previous = index;
        egui::ComboBox::from_id_salt("network-node")
            .width(ui.available_width().min(275.))
            .truncate()
            .selected_text(
                app.selected_node()
                    .map(|node| {
                        node.config
                            .directory
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .unwrap_or_default(),
            )
            .show_ui(ui, |ui| {
                for (i, node) in app.nodes.0.iter().enumerate() {
                    let path = &node.config.directory;
                    ui.selectable_value(
                        &mut index,
                        i,
                        format!(
                            "{} · {}",
                            network_name(node.config.network),
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                    )
                    .on_hover_text(path.display().to_string());
                }
            });
        if index != previous {
            app.select(index);
        }
        if style::action(
            ui,
            theme,
            "Add node",
            Some(Icon::Plus),
            false,
            vec2(0., 32.),
        )
        .clicked()
        {
            app.add_node();
        }
        if app.wallet_edit.is_none()
            && !app.close_when_stopped
            && app.phase() != Phase::Stopping
            && style::action(
                ui,
                theme,
                "Remove node",
                Some(Icon::Trash),
                false,
                vec2(0., 32.),
            )
            .clicked()
            && let Some(index) = app.selected
        {
            app.removal = Some(Removal::Confirm(index));
        }
        if let Some(connection) = app
            .selected_node()
            .and_then(|node| node.snapshot.connection.as_deref())
            && style::action(ui, theme, "Show QR", Some(Icon::Scan), true, vec2(0., 32.)).clicked()
        {
            match super::qr::encode(&connection.peer.endpoint.to_string()) {
                Ok(code) => {
                    app.connection_qr = Some(ui.ctx().load_texture(
                        "node-connection-code",
                        code,
                        egui::TextureOptions::NEAREST,
                    ))
                }
                Err(_) => app.error = "Could not generate the connection QR.".into(),
            }
        }
        if app.phase() == Phase::Stopped
            && style::action(
                ui,
                theme,
                "Start node",
                Some(Icon::Folder),
                true,
                vec2(0., 32.),
            )
            .clicked()
            && let Some(index) = app.selected
        {
            app.prepare_restart(index);
        }
    });
    if app.setup_open {
        inline_setup(app, ui, theme);
        return;
    }
    let snapshot = app
        .selected_node()
        .map_or_else(Arc::default, |node| Arc::clone(&node.snapshot));
    let phase = app.phase();
    let (network, public_peers, services) = app
        .selected_node()
        .map_or((app.network, app.open_peers, app.services), |node| {
            (node.config.network, node.config.open_peers, node.services)
        });
    style::split(
        ui,
        app,
        740.,
        0.57,
        |app, ui| {
            style::card(ui, theme, 12, |ui| {
                ui.label(style::heading("Connection details", 16., theme.ink));
                ui.separator();
                if let Some(connection) = &snapshot.connection {
                    let local = connection.peer.endpoint.ip().is_loopback();
                    for (label, value) in [
                        ("Listening on", connection.listener.to_string()),
                        (
                            if local {
                                "Local endpoint"
                            } else {
                                "Advertised endpoint"
                            },
                            connection.peer.endpoint.to_string(),
                        ),
                        ("Identity fingerprint", hex::encode(connection.peer.id)),
                    ] {
                        if style::identity(ui, theme, label, &value) {
                            record_copy(app, ui);
                        }
                    }
                    let hint = if local {
                        "This endpoint is reachable only from this computer."
                    } else if services.wallet_sync {
                        "Share the advertised endpoint or QR to connect a wallet."
                    } else {
                        "Private wallet connections require authorization."
                    };
                    ui.label(RichText::new(hint).size(12.).color(theme.quiet));
                } else {
                    ui.label(
                        RichText::new(if phase == Phase::Starting {
                            "Connection details appear after the listener starts."
                        } else {
                            "Start the node to see its endpoint."
                        })
                        .color(theme.quiet),
                    );
                }
            });
        },
        |_, ui| {
            style::card(ui, theme, 12, |ui| {
                ui.label(style::heading("Service permissions", 16., theme.ink));
                ui.separator();
                for (name, enabled) in [
                    ("Authenticated public peers", public_peers),
                    ("Public wallet sync", services.wallet_sync),
                    ("Public mining", services.mining),
                ] {
                    let label = match (phase, enabled) {
                        (Phase::Running, true) => "On",
                        (Phase::Running, false) => "Off",
                        (_, true) => "Enabled in setup",
                        (_, false) => "Disabled in setup",
                    };
                    style::reading(ui, theme, name, label);
                }
                if let Some(connection) = &snapshot.connection {
                    style::reading(
                        ui,
                        theme,
                        "Bootstrap nodes",
                        &format!("{} configured", connection.bootstrap_count),
                    );
                }
            });
        },
    );
    if !services.wallet_sync {
        wallet_permissions(app, ui, theme);
    } else if let Some(node) = app.selected_node()
        && !node.config.wallet_ids.is_empty()
    {
        egui::CollapsingHeader::new(format!(
            "Private wallet access ({})",
            node.config.wallet_ids.len()
        ))
        .id_salt(&node.config.directory)
        .show(ui, |ui| wallet_permissions(app, ui, theme));
    }
    if phase == Phase::Running {
        style::card(ui, theme, 12, |ui| {
            ui.label(style::heading("Session traffic", 16., theme.ink))
                .on_hover_text("Encrypted TCP bytes for this session");
            ui.separator();
            let status = snapshot.status.as_deref();
            style::split(
                ui,
                app,
                750.,
                0.52,
                |_, ui| {
                    operator_shell::readings(ui, theme, snapshot.traffic.aggregate);
                },
                |_, ui| {
                    style::reading(ui, theme, "Outbound check", &peer_check(status));
                    let peers = status.map_or_else(
                        || "—".to_owned(),
                        |s| format!("{} peers · {} sessions", s.peer_count, s.peer_sessions),
                    );
                    style::reading(
                        ui,
                        theme,
                        if snapshot.status_stale(std::time::Instant::now()) {
                            "Last known"
                        } else {
                            "Peer connections"
                        },
                        &peers,
                    );
                },
            );
            if let Some(issue) = status.and_then(|s| s.peer_issue.as_deref()) {
                ui.label(RichText::new(issue).color(theme.amber));
            }
            if !snapshot.traffic.endpoints.is_empty() {
                egui::CollapsingHeader::new("Endpoint details")
                    .id_salt(app.selected)
                    .show(ui, |ui| {
                        for (endpoint, reading) in &snapshot.traffic.endpoints {
                            egui::CollapsingHeader::new(endpoint.to_string()).show(ui, |ui| {
                                operator_shell::readings(ui, theme, *reading);
                            });
                        }
                    });
            }
        });
    }
    if let Some(qr) = &app.connection_qr {
        let dialog = style::dialog(ui.ctx(), theme, "node-connection-code-dialog", 340., |ui| {
            ui.label(style::heading("Wallet connection details", 20., theme.ink));
            ui.label(RichText::new(network_name(network)).color(theme.quiet));
            super::qr::show(ui, qr);
            style::action(ui, theme, "Close", None, false, vec2(88., 34.)).clicked()
        });
        if dialog.inner || dialog.should_close() {
            app.connection_qr = None;
        }
    }
}

fn settings(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    app.settings.show(
        ui,
        theme,
        "Node",
        "Cairn stops all running nodes and waits for their databases to close.",
    );
}

fn wallet_permissions(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    let Some(node) = app.selected_node() else {
        return;
    };
    let ids = node.config.wallet_ids.clone();
    let private = !node.services.wallet_sync;
    let profile = format!(
        "{} · {}",
        network_name(node.config.network),
        node.config.directory.display()
    );
    let enabled = matches!(node.phase(), Phase::Running | Phase::Stopped)
        && app.catalog.is_some()
        && app.wallet_edit.is_none()
        && !app.close_when_stopped;
    style::card(ui, theme, 16, |ui| {
        if private {
            icon_label(
                ui,
                theme,
                Icon::Wallet,
                &format!("Authorized wallets ({})", ids.len()),
            );
        }
        ui.add(egui::Label::new(RichText::new(&profile).color(theme.quiet)).truncate())
            .on_hover_text(&profile);
        ui.label("In Wallet, choose Network → Connect by address → Authorized node. Copy the wallet connection identity here.");
        ui.label(RichText::new("This list controls private wallet connections. Public wallet sync has its own setting.").color(theme.quiet));
        ui.add_enabled_ui(enabled, |ui| {
            field_label(ui, theme, "Wallet connection identity");
            ui.add(
                egui::TextEdit::singleline(&mut app.wallet_input)
                    .hint_text("128 hexadecimal characters")
                    .desired_width(f32::INFINITY)
                    .char_limit(512),
            );
            if style::action(
                ui,
                theme,
                "Authorize wallet",
                Some(Icon::LockOpen),
                true,
                vec2(0., 34.),
            )
            .clicked()
                && let Err(error) = app.change_wallet_access(None)
            {
                app.error = error.to_string();
            }
            for id in &ids {
                ui.push_id(id, |ui| {
                    if style::copy_value(
                        ui,
                        theme,
                        &hex::encode(id),
                        "Copy wallet connection identity",
                    ) {
                        record_copy(app, ui);
                    }
                    if style::action(ui, theme, "Revoke", Some(Icon::Lock), false, vec2(0., 32.))
                        .clicked()
                    {
                        app.revoke = Some(*id);
                    }
                });
            }
        });
        if app.wallet_edit.is_some() {
            ui.label("Saving wallet permissions…");
        }
    });
    if let Some(id) = app.revoke {
        let dialog = style::dialog(ui.ctx(), theme, "node-wallet-revoke", 420., |ui| {
            ui.label(style::heading("Revoke wallet access?", 20., theme.ink));
            ui.label(&profile);
            ui.label(RichText::new(hex::encode(id)).monospace());
            ui.label("This disconnects this identity’s private sessions and prevents it from reconnecting. Public wallet sync is unaffected.");
            style::control_row(ui, |ui| {
                if style::action(ui, theme, "Cancel", None, false, vec2(0., 34.)).clicked() {
                    app.revoke = None;
                }
                style::action(
                    ui,
                    theme,
                    "Revoke access",
                    Some(Icon::Lock),
                    true,
                    vec2(0., 34.),
                )
                .clicked()
            })
            .inner
        });
        if dialog.inner {
            app.revoke = None;
            if let Err(error) = app.change_wallet_access(Some(id)) {
                app.error = error.to_string();
            }
        } else if dialog.should_close() {
            app.revoke = None;
        }
    }
}

fn network_name(network: Network) -> &'static str {
    match network {
        Network::Mainnet => "Mainnet",
        Network::Testnet => "Testnet",
        Network::Regtest => "Regtest",
    }
}

fn field_label(ui: &mut Ui, theme: Theme, text: &str) {
    ui.label(RichText::new(text).color(theme.quiet));
}

fn icon_label(ui: &mut Ui, theme: Theme, icon: Icon, text: &str) {
    ui.horizontal(|ui| {
        let (slot, _) = ui.allocate_exact_size(vec2(20., 20.), egui::Sense::hover());
        style::icon(ui.painter(), slot.center(), 18., icon, theme.teal);
        ui.add(egui::Label::new(style::heading(text, 16., theme.ink)).wrap());
    });
}

fn row(ui: &mut Ui, theme: Theme, label: &str, value: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 19.;
        ui.horizontal_wrapped(|ui| {
            field_label(ui, theme, label);
            ui.label(style::heading(value, 14., theme.ink));
        });
    });
}

fn record_copy(app: &mut NodeApp, ui: &Ui) {
    app.notice
        .set("Copied", Theme::new(ui.visuals().dark_mode).green);
}

fn elapsed(value: Duration) -> String {
    let seconds = value.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn bytes(value: u64) -> String {
    if value >= 1_073_741_824 {
        format!("{:.1} GiB", value as f64 / 1_073_741_824.)
    } else if value >= 1_048_576 {
        format!("{:.1} MiB", value as f64 / 1_048_576.)
    } else if value >= 1024 {
        format!("{:.1} KiB", value as f64 / 1024.)
    } else {
        format!("{value} B")
    }
}
