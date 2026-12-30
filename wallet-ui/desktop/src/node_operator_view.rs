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

use super::{Inspection, NodeApp, Phase, Screen, Snapshot};

const DESTINATIONS: [(Screen, &str, Icon); 4] = [
    (Screen::Overview, "Overview", Icon::Dashboard),
    (Screen::Network, "Network", Icon::Network),
    (Screen::Blockchain, "Blockchain", Icon::Activity),
    (Screen::Settings, "Settings", Icon::Settings),
];

pub(super) fn show(app: &mut NodeApp, ui: &mut Ui) {
    let theme = Theme::new(ui.visuals().dark_mode);
    theme.apply(ui);
    let frame = egui::Frame::new().fill(theme.canvas).inner_margin(22.);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(1120.));
        header(app, ui, theme);
        ui.add_space(5.);
        style::control_row(ui, |ui| {
            for (screen, label, icon) in DESTINATIONS {
                if style::action(
                    ui,
                    theme,
                    label,
                    Some(icon),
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
        ui.add_space(8.);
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
    if let Some(message) = app.wallet_notice.take() {
        app.notice.set(message, theme.green);
    }
    if !app.error.is_empty() {
        app.notice.set(std::mem::take(&mut app.error), theme.red);
    }
    app.notice.show(ui.ctx(), theme);
}

fn header(app: &NodeApp, ui: &mut Ui, theme: Theme) {
    let phase = app.phase();
    let (label, hue) = match phase {
        Phase::Stopped => ("Stopped", theme.quiet),
        Phase::Starting => ("Starting", theme.amber),
        Phase::Running => ("Running", theme.green),
        Phase::Stopping => ("Stopping", theme.amber),
    };
    let narrow = ui.available_width() < 680.;
    let status = |ui: &mut Ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(node) = app.selected_node() {
                let folder = &node.config.directory;
                let name = folder
                    .file_name()
                    .map_or_else(|| folder.to_string_lossy(), |name| name.to_string_lossy());
                ui.add(
                    egui::Label::new(style::heading(name.into_owned(), 15., theme.ink)).truncate(),
                )
                .on_hover_text(folder.to_string_lossy());
                ui.label(RichText::new(network_name(node.config.network)).color(theme.quiet));
                style::signal(ui, theme, label, hue, 13.);
            } else {
                ui.label(RichText::new("No node selected").color(theme.quiet));
            }
        });
    };
    ui.horizontal_wrapped(|ui| {
        ui.heading(style::heading("CAIRN Node", 28., theme.ink));
        if phase != Phase::Stopped {
            ui.add_enabled_ui(phase != Phase::Stopping, |ui| {
                if style::action(ui, theme, "Stop node", None, false, vec2(96., 34.)).clicked() {
                    app.stop();
                }
            });
        }
        if !narrow {
            status(ui);
        }
    });
    if narrow {
        status(ui);
    }
}

fn blockchain(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    let height = app
        .selected_node()
        .and_then(|node| node.snapshot.status.as_ref())
        .map(|status| status.status.height);
    let can_submit = app.phase() == Phase::Running && app.inspection.waiting.is_none();
    style::card(ui, theme, 16, |ui| {
        ui.label(style::heading("Block lookup", 19., theme.ink));
        if app.phase() != Phase::Running {
            ui.label("Select a running local node to inspect its chain.");
        }
        let label = ui.label("Height or block ID");
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut app.inspection.input)
                    .char_limit(128)
                    .desired_width(f32::INFINITY)
                    .hint_text("Enter a height or 128-character block ID"),
            )
            .labelled_by(label.id);
        ui.horizontal_wrapped(|ui| {
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let lookup = ui
                .add_enabled_ui(can_submit, |ui| {
                    style::action(ui, theme, "Inspect block", None, true, vec2(0., 34.))
                })
                .inner
                .clicked();
            if can_submit && (enter || lookup) {
                match Inspection::query(&app.inspection.input) {
                    Ok(query) => app.inspect(query),
                    Err(error) => app.inspection.result = Some(Err(error.into())),
                }
            }
            if let Some(height) = height
                && ui
                    .add_enabled_ui(can_submit, |ui| {
                        style::action(ui, theme, "Latest block", None, false, vec2(0., 34.))
                    })
                    .inner
                    .clicked()
            {
                app.inspection.input = height.to_string();
                app.inspect(BlockQuery::Height(height));
            }
        });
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
    style::card(ui, theme, 16, |ui| {
        ui.label(style::heading(
            format!("Block {}", header.height),
            19.,
            theme.ink,
        ));
        let (label, color) = if inspection.active {
            ("Active when inspected", theme.green)
        } else {
            ("Outside the active chain when inspected", theme.amber)
        };
        style::signal(ui, theme, label, color, 13.);
        row(
            ui,
            theme,
            "Tip height at lookup",
            &inspection.tip_height.to_string(),
        );
        row(
            ui,
            theme,
            "Block timestamp (UTC Unix seconds)",
            &header.time.to_string(),
        );
        row(ui, theme, "Nonce", &header.nonce.to_string());
        row(
            ui,
            theme,
            "Encoded size",
            &format!("{} bytes", inspection.encoded_bytes),
        );
        if let Ok(work) = cairn::pow::work(&header.target) {
            row(ui, theme, "Block work", &work.to_string());
        }
        for (label, id) in [
            ("Block ID", &inspection.id),
            ("Parent ID", &header.parent),
            ("Witness root", &header.witness_root),
            ("Target", &header.target),
        ] {
            identifier(ui, theme, label, &hex::encode(id));
        }
        if let Some(next) = inspection.next {
            identifier(ui, theme, "Next active block", &hex::encode(next));
        }
    });
    const PAGE_SIZE: usize = 16;
    let transactions = block.transactions();
    style::card(ui, theme, 16, |ui| {
        ui.label(style::heading(
            format!("Transactions ({})", transactions.len()),
            17.,
            theme.ink,
        ));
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
                "{} · {kind} · {} outputs",
                index + 1,
                body.outputs.len()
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
    if !app.setup_open {
        node_cards(app, ui, theme);
    }
    if app.setup_open {
        inline_setup(app, ui, theme);
        return;
    }
    let Some((index, node)) = app.selected.zip(app.selected_node()) else {
        return;
    };
    let directory = node.config.directory.to_string_lossy().into_owned();
    let prune = node.config.prune;
    let snapshot = Arc::clone(&node.snapshot);
    let phase = node.phase();
    let status = snapshot.status.as_deref();
    ui.add_space(8.);
    style::card(ui, theme, 12, |ui| {
        style::control_row(ui, |ui| {
            ui.label(style::heading("Selected node details", 17., theme.ink));
            if style::action(
                ui,
                theme,
                "Wallet access",
                Some(Icon::Wallet),
                false,
                vec2(0., 32.),
            )
            .clicked()
            {
                app.screen = Screen::Network;
            }
            if phase == Phase::Stopped {
                if style::action(
                    ui,
                    theme,
                    "Set up restart",
                    Some(Icon::Folder),
                    false,
                    vec2(0., 32.),
                )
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
        });
        row(
            ui,
            theme,
            "Uptime",
            &snapshot
                .connection
                .as_ref()
                .map_or_else(|| "—".into(), |value| elapsed(value.started.elapsed())),
        );
        row(
            ui,
            theme,
            "Chain database",
            &snapshot.bytes.map_or_else(|| "—".into(), bytes),
        );
        row(
            ui,
            theme,
            "Storage mode",
            if prune.is_some() { "Pruned" } else { "Archive" },
        );
        if let Some(storage) = status.and_then(|status| status.pruned_storage) {
            row(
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
            row(
                ui,
                theme,
                "Retained block limit",
                &format!("{} MiB", limit.mib()),
            );
        }
        if phase != Phase::Stopped {
            row(
                ui,
                theme,
                "Cumulative work",
                status.map_or("—", |status| &status.chain_work),
            );
            row(
                ui,
                theme,
                "Next block work",
                status.map_or("—", |status| &status.next_block_work),
            );
            field_label(ui, theme, "Tip block ID");
            if let Some(status) = status {
                if style::copy_value(
                    ui,
                    theme,
                    &hex::encode(status.status.tip),
                    "Copy tip block ID",
                ) {
                    record_copy(app, ui);
                }
            } else {
                ui.label("—");
            }
        }
        field_label(ui, theme, "Profile folder");
        ui.add(egui::Label::new(RichText::new(&directory).color(theme.ink)).truncate())
            .on_hover_text(&directory);
    });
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
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Label::new(RichText::new(counts).size(12.).color(theme.ink)).extend())
            .on_hover_text("Validated block height, peer sessions, and pending transactions");
        ui.horizontal(|ui| {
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
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.;
                    let (slot, _) = ui.allocate_exact_size(vec2(13., 13.), egui::Sense::hover());
                    style::icon(ui.painter(), slot.center(), 12., glyph, theme.teal);
                    let response =
                        ui.add(egui::Label::new(style::figure(value, 12., theme.ink)).extend());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Label, true, &description)
                    });
                })
                .response
                .on_hover_text(description);
            }
        });
    });
}

fn card_endpoint(ui: &mut Ui, theme: Theme, label: &str, endpoint: std::net::SocketAddr) {
    let address = endpoint.to_string();
    ui.label(RichText::new(label).size(12.).color(theme.quiet));
    ui.add(egui::Label::new(RichText::new(&address).monospace().size(12.)).truncate())
        .on_hover_text(format!("{label} {address}"));
}

fn node_cards(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    style::control_row(ui, |ui| {
        ui.label(style::heading("Local nodes", 19., theme.ink));
        if style::action(ui, theme, "Add node", Some(Icon::Plus), true, vec2(0., 32.)).clicked() {
            app.add_node();
        }
    });
    if app.nodes.0.is_empty() {
        ui.label(RichText::new("Create a node or open an existing profile.").color(theme.quiet));
    }
    let mut select = None;
    let mut restart = None;
    let mut draw = |ui: &mut Ui, index, node: &super::NodeSession| {
        let selected = app.selected == Some(index);
        let fill = if selected {
            theme.selected
        } else {
            theme.paper
        };
        let phase = node.phase();
        let (state, hue) = match phase {
            Phase::Stopped => ("Stopped", theme.quiet),
            Phase::Starting => ("Starting", theme.amber),
            Phase::Running => ("Running", theme.green),
            Phase::Stopping => ("Stopping", theme.amber),
        };
        ui.push_id(index, |ui| {
            style::panel(ui, theme, fill, 8, |ui| {
                ui.spacing_mut().item_spacing = vec2(7., 4.);
                // Horizontal layouts otherwise reserve a full control-height row for text.
                ui.spacing_mut().interact_size.y = 15.;
                ui.horizontal(|ui| {
                    let folder = &node.config.directory;
                    let name = folder
                        .file_name()
                        .map_or_else(|| folder.to_string_lossy(), |name| name.to_string_lossy());
                    let action_size = vec2(84., 32.);
                    let title_width = (ui.available_width()
                        - 2. * (action_size.x + ui.spacing().item_spacing.x))
                        .max(0.);
                    ui.allocate_ui_with_layout(
                        vec2(title_width, action_size.y),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_width(title_width);
                            ui.add(
                                egui::Label::new(style::heading(name.into_owned(), 15., theme.ink))
                                    .truncate(),
                            )
                            .on_hover_text(folder.to_string_lossy());
                        },
                    );
                    if style::action(
                        ui,
                        theme,
                        if selected { "Selected" } else { "Details" },
                        None,
                        selected,
                        action_size,
                    )
                    .clicked()
                    {
                        select = Some(index);
                    }
                    let lifecycle = ui.add_enabled_ui(phase != Phase::Stopping, |ui| {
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
                            action_size,
                        )
                    });
                    if lifecycle.inner.clicked() {
                        if phase == Phase::Stopped {
                            restart = Some(index);
                        } else {
                            node.stop();
                        }
                    }
                });

                let connection = node.snapshot.connection.as_deref();
                let listener =
                    connection.map_or(node.config.bind, |connection| connection.listener);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(network_name(node.config.network))
                            .size(12.)
                            .color(theme.quiet),
                    );
                    style::signal(ui, theme, state, hue, 12.);
                    if node.snapshot.status_stale(std::time::Instant::now()) {
                        ui.label(RichText::new("Last known").size(12.).color(theme.amber));
                    }
                    card_endpoint(
                        ui,
                        theme,
                        if connection.is_some() {
                            "Listen"
                        } else {
                            "Bind"
                        },
                        listener,
                    );
                });
                let advertised = connection
                    .map(|value| value.peer.endpoint)
                    .or(node.config.advertise);
                if let Some(address) = advertised.filter(|address| *address != listener) {
                    ui.horizontal(|ui| card_endpoint(ui, theme, "Advertised", address));
                }
                card_metrics(ui, theme, &node.snapshot);
            });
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

    if let Some(index) = select {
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
            700.,
            0.51,
            |app, ui| profile_card(app, ui, theme),
            |app, ui| listener_card(app, ui, theme),
        );
        ui.add_space(8.);
        style::control_row(ui, |ui| {
            for (label, icon, create) in [
                ("Create or start node", Icon::Plus, true),
                ("Start existing node", Icon::Folder, false),
            ] {
                if app.restart_target.is_some() && create {
                    continue;
                }
                if style::action(ui, theme, label, Some(icon), create, vec2(0., 37.)).clicked() {
                    app.error = app
                        .start(create)
                        .err()
                        .map_or_else(String::new, |error| error.to_string());
                    ui.ctx().request_repaint();
                }
            }
        });
    });
}

fn profile_card(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    style::card(ui, theme, 16, |ui| {
        icon_label(ui, theme, Icon::Folder, "Node profile");
        ui.horizontal(|ui| {
            ui.label("Network");
            operator_shell::network(ui, &mut app.network);
        });
        style::toggle(ui, theme, &mut app.prune, "Pruned storage");
        ui.add(
            egui::Label::new(
                RichText::new("Existing profiles keep their storage mode.").color(theme.quiet),
            )
            .wrap(),
        );
        if app.prune {
            operator_shell::field(ui, "Retained block limit (MiB)", &mut app.prune_mib, "2048");
            ui.add(egui::Label::new(RichText::new(
                "Use a new folder or an existing pruned profile. Indexes use additional disk space.",
            ).color(theme.quiet)).wrap());
        }
        if app.restart_target.is_some() {
            field_label(ui, theme, "Profile folder");
            ui.add(egui::Label::new(&app.directory).truncate())
                .on_hover_text(&app.directory);
        } else {
            operator_shell::field(
                ui,
                "Profile folder",
                &mut app.directory,
                "Choose a new or existing profile folder",
            );
        }
        if app.restart_target.is_none()
            && style::action(
                ui,
                theme,
                "Browse folders",
                Some(Icon::Folder),
                false,
                vec2(0., 33.),
            )
            .clicked()
            && let Some(directory) = rfd::FileDialog::new().pick_folder()
        {
            app.directory = directory.to_string_lossy().into_owned();
        }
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
    });
}

fn listener_card(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    style::card(ui, theme, 16, |ui| {
        icon_label(ui, theme, Icon::Network, "Listener and discovery");
        operator_shell::field(ui, "Listen address", &mut app.bind, "127.0.0.1:0");
        operator_shell::field(
            ui,
            "Advertised address",
            &mut app.advertise,
            "Automatic when blank",
        );
        let label = ui.label("Bootstrap node addresses");
        ui.add(
            egui::TextEdit::multiline(&mut app.bootstrap)
                .hint_text("One IP and port per line")
                .desired_width(f32::INFINITY)
                .desired_rows(3),
        )
        .labelled_by(label.id);
        icon_label(ui, theme, Icon::Lock, "Service permissions");
        style::toggle(
            ui,
            theme,
            &mut app.open_peers,
            "Accept authenticated public peers",
        );
        style::toggle(
            ui,
            theme,
            &mut app.services.wallet_sync,
            "Serve public wallet synchronization",
        );
        style::toggle(ui, theme, &mut app.services.mining, "Serve public mining");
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
        if app.phase() == Phase::Running
            && style::action(ui, theme, "Stop node", None, false, vec2(0., 32.)).clicked()
        {
            app.stop();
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
        0.62,
        |app, ui| {
            style::card(ui, theme, 16, |ui| {
                icon_label(ui, theme, Icon::Network, "Public connection details");
                if let Some(connection) = &snapshot.connection {
                    for (label, value) in [
                        ("Listening on", connection.listener.to_string()),
                        (
                            if connection.peer.endpoint.ip().is_loopback() {
                                "Local endpoint"
                            } else {
                                "Advertised endpoint"
                            },
                            connection.peer.endpoint.to_string(),
                        ),
                        ("Node identity fingerprint", hex::encode(connection.peer.id)),
                    ] {
                        field_label(ui, theme, label);
                        if style::copy_value(ui, theme, &value, &format!("Copy {label}")) {
                            record_copy(app, ui);
                        }
                    }
                    style::control_row(ui, |ui| {
                        if style::action(
                            ui,
                            theme,
                            "Copy address",
                            Some(Icon::Copy),
                            false,
                            vec2(0., 34.),
                        )
                        .clicked()
                        {
                            ui.ctx().copy_text(connection.peer.endpoint.to_string());
                            record_copy(app, ui);
                        }
                        if style::action(
                            ui,
                            theme,
                            "Show QR",
                            Some(Icon::Scan),
                            false,
                            vec2(0., 34.),
                        )
                        .clicked()
                        {
                            match super::qr::encode(&connection.peer.endpoint.to_string()) {
                                Ok(code) => {
                                    app.connection_qr = Some(ui.ctx().load_texture(
                                        "node-connection-code",
                                        code,
                                        egui::TextureOptions::NEAREST,
                                    ))
                                }
                                Err(_) => {
                                    app.error = "Could not generate the connection QR.".into()
                                }
                            }
                        }
                    });
                } else {
                    let message = if phase == Phase::Starting {
                        "Connection details appear after the listener starts."
                    } else {
                        "Start the node to see its endpoint."
                    };
                    ui.label(RichText::new(message).color(theme.quiet));
                }
            });
        },
        |_, ui| {
            style::card(ui, theme, 16, |ui| {
                icon_label(ui, theme, Icon::Lightning, "Service permissions");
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
                    row(ui, theme, name, label);
                }
                if let Some(connection) = &snapshot.connection {
                    row(
                        ui,
                        theme,
                        "Configured bootstrap nodes",
                        &connection.bootstrap_count.to_string(),
                    );
                    let status = snapshot.status.as_deref();
                    let message = status.and_then(|status| status.peer_issue.as_deref());
                    let (label, tone) = if let Some(issue) = message {
                        (issue.to_owned(), theme.amber)
                    } else if let Some(at) = status.and_then(|status| status.last_peer_check) {
                        (
                            format!(
                                "Outbound peer checked {} ago",
                                elapsed(Duration::from_secs(cairn::now().saturating_sub(at)))
                            ),
                            theme.quiet,
                        )
                    } else {
                        ("No successful outbound check yet".into(), theme.quiet)
                    };
                    ui.add(egui::Label::new(RichText::new(&label).color(tone)).truncate())
                        .on_hover_text(label);
                }
            });
        },
    );
    if !services.wallet_sync
        || app
            .selected_node()
            .is_some_and(|node| !node.config.wallet_ids.is_empty())
    {
        wallet_permissions(app, ui, theme);
    }
    if phase == Phase::Running {
        operator_shell::transfer_card(ui, theme, &snapshot.traffic, "Node network traffic");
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
    style::card(ui, theme, 16, |ui| {
        icon_label(ui, theme, Icon::Settings, "Appearance");
        style::control_row(ui, |ui| {
            for (label, preference) in [
                ("System", egui::ThemePreference::System),
                ("Light", egui::ThemePreference::Light),
                ("Dark", egui::ThemePreference::Dark),
            ] {
                if style::action(
                    ui,
                    theme,
                    label,
                    None,
                    app.appearance == preference,
                    vec2(0., 34.),
                )
                .clicked()
                {
                    app.appearance = preference;
                    ui.ctx().set_theme(preference);
                }
            }
        });
    });
    ui.add_space(8.);
    style::card(ui, theme, 16, |ui| {
        icon_label(ui, theme, Icon::Dashboard, "Cairn Node");
        row(ui, theme, "Version", env!("CARGO_PKG_VERSION"));
        row(ui, theme, "Saved profiles", &app.nodes.0.len().to_string());
        if style::action(
            ui,
            theme,
            "Manage node permissions",
            Some(Icon::Network),
            false,
            vec2(0., 34.),
        )
        .clicked()
        {
            app.screen = Screen::Network;
        }
    });
}

fn wallet_permissions(app: &mut NodeApp, ui: &mut Ui, theme: Theme) {
    let Some(node) = app.selected_node() else {
        return;
    };
    let ids = node.config.wallet_ids.clone();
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
        icon_label(
            ui,
            theme,
            Icon::Wallet,
            &format!("Authorized wallets ({})", ids.len()),
        );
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
