use std::time::Duration;

use cairn::{Network, crypto, node::Peer, pow, service_discovery::MAX_CONNECTIONS};
use cairn_wallet_desktop::style::{self, Icon, Theme};
use eframe::egui::{self, RichText, Ui, vec2};

use super::{ActivityKind, ChainCheck, MinerApp, Screen, Snapshot, Stage};

const NAVIGATION: [(Screen, &str, Icon); 5] = [
    (Screen::Overview, "Overview", Icon::Dashboard),
    (Screen::Mining, "Mining", Icon::Cpu),
    (Screen::Connections, "Connections", Icon::Network),
    (Screen::Activity, "Activity", Icon::Activity),
    (Screen::Settings, "Settings", Icon::Settings),
];
const REWARD_INPUT: &str = "miner-reward-address";

pub(super) fn show(app: &mut MinerApp, ui: &mut Ui) {
    let snapshot = app.snapshot();
    let theme = Theme::new(ui.visuals().dark_mode);
    theme.apply(ui);
    let frame = egui::Frame::new().fill(theme.canvas).inner_margin(16.0);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(1120.0));
        header(app, ui, theme, &snapshot);
        ui.add_space(2.0);
        navigation(app, ui, theme);
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .id_salt(app.screen)
            .show(ui, |ui| {
                match app.screen {
                    Screen::Overview => overview(app, ui, theme, &snapshot),
                    Screen::Mining => mining(app, ui, theme, &snapshot),
                    Screen::Connections => connections(app, ui, theme, &snapshot),
                    Screen::Activity => activity(ui, theme, &snapshot, &mut app.expanded_block),
                    Screen::Settings => settings(app, ui, theme),
                }
                ui.add_space(8.0);
            });
    });
    if snapshot.checkpoint_warning != app.last_warning {
        app.last_warning = snapshot.checkpoint_warning;
        if let Some(warning) = app.last_warning {
            app.notice.set(warning, theme.amber);
        }
    }
    if let Some(network) = app.node_saved_on.take() {
        app.notice.set(
            format!("Node saved for {}", network_name(network)),
            theme.green,
        );
    }
    if !app.error.is_empty() {
        app.notice.set(std::mem::take(&mut app.error), theme.red);
    }
    app.notice.show(ui.ctx(), theme);
}

fn header(app: &mut MinerApp, ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    let (label, hue) = match (app.job.as_ref(), snapshot.displayed_stage()) {
        (None, Stage::Hashing) => ("Mining", theme.green),
        (None, _) => ("Stopped", theme.quiet),
        (Some(job), _) if job.stop.load(std::sync::atomic::Ordering::Relaxed) => {
            ("Stopping", theme.amber)
        }
        (Some(_), Stage::Hashing) => ("Mining", theme.green),
        (Some(_), Stage::Waiting) => ("Waiting for a node", theme.amber),
        _ => ("Checking chain", theme.amber),
    };
    let compact = ui.available_width() < 475. && app.job.is_some();
    ui.horizontal(|ui| {
        ui.heading(style::heading("CAIRN Miner", 24., theme.ink));
        if !compact {
            ui.label(RichText::new(network_name(app.network)).color(theme.quiet));
            style::signal(ui, theme, label, hue, 13.);
        }
        if let Some(job) = &app.job {
            let stopping = job.stop.load(std::sync::atomic::Ordering::Relaxed);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!stopping, |ui| {
                    if style::action(ui, theme, "Stop mining", None, false, vec2(99., 34.))
                        .clicked()
                    {
                        job.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            });
        }
    });
    if compact {
        ui.horizontal(|ui| {
            ui.label(RichText::new(network_name(app.network)).color(theme.quiet));
            style::signal(ui, theme, label, hue, 13.);
        });
    }
    if snapshot.displayed_stage() == Stage::Checking && app.job.is_some() {
        let detail = match snapshot.check {
            Some(ChainCheck::Headers {
                verified,
                reported,
                node,
                nodes,
            }) => {
                let target =
                    reported.map_or(String::new(), |height| format!(" · Node height {height}"));
                format!("Verified height {verified}{target} · Node {node}/{nodes}")
            }
            Some(ChainCheck::Template { verified }) => {
                format!("Verified height {verified} · Requesting work")
            }
            None => "Connecting to mining nodes".into(),
        };
        ui.add(egui::Label::new(RichText::new(detail).color(theme.quiet)).wrap());
    }
}

fn navigation(app: &mut MinerApp, ui: &mut Ui, theme: Theme) {
    style::control_row(ui, |ui| {
        let compact = ui.available_width() < 620.;
        let narrow = ui.available_width() < 452.;
        for (screen, label, glyph) in NAVIGATION {
            let label = if narrow && screen == Screen::Connections {
                "Nodes"
            } else {
                label
            };
            if style::action(
                ui,
                theme,
                label,
                (!compact).then_some(glyph),
                screen == app.screen,
                vec2(0., 33.),
            )
            .clicked()
            {
                app.screen = screen;
                app.error.clear();
            }
        }
    });
}

fn overview(app: &mut MinerApp, ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    let active = app.job.is_some() || snapshot.stage == Stage::Hashing;
    style::panel(ui, theme, theme.balance_fill, 13, |ui| {
        let wide = ui.available_width() >= 680.;
        let rate = |ui: &mut Ui| {
            ui.label(style::heading(
                if active {
                    "Live hash rate"
                } else {
                    "Last hash rate"
                },
                13.,
                theme.quiet,
            ));
            ui.label(style::figure(
                format_rate(snapshot.samples.back().copied()),
                27.,
                theme.ink,
            ));
            ui.label(
                RichText::new(format!("Average {}", format_rate(snapshot.average())))
                    .color(theme.quiet),
            );
            ui.label(format!("{} CPU workers", app.workers));
        };
        let chart = |ui: &mut Ui| {
            hash_chart(ui, theme, snapshot);
            if !snapshot.samples.is_empty() {
                style::reading(
                    ui,
                    theme,
                    "Hash rate by batch",
                    &format!("{} batches", snapshot.samples.len()),
                );
            }
        };
        let counters = |ui: &mut Ui| {
            let height = snapshot
                .verified_height()
                .map_or_else(|| "—".into(), |h| h.to_string());
            style::metrics(
                ui,
                theme,
                &[
                    ("Session time", elapsed(snapshot.elapsed)),
                    ("Hashes", snapshot.hashes.to_string()),
                    ("Blocks accepted", snapshot.accepted.to_string()),
                    ("Verified height", height),
                ],
                ui.available_width() / 2.,
            );
        };
        // Keep the rate cell stable as the digits change. Give the chart the flexible space.
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            let width = ui.available_width();
            let gap = ui.spacing().item_spacing.x;
            let rate_width = if wide { 166. } else { (width * 0.43).min(166.) };
            ui.allocate_ui_with_layout(vec2(rate_width, 0.), layout, rate);
            if wide {
                let counter_width = (width * 0.32).clamp(245., 320.);
                let chart_width = ui.available_width() - counter_width - gap;
                ui.allocate_ui_with_layout(vec2(chart_width, 0.), layout, chart);
            }
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.), layout, counters);
        });
        if !wide {
            chart(ui);
        }
        if !active {
            start_or_configure(app, ui, theme);
        }
        if let Some(reason) = snapshot.stop_reason {
            style::signal(ui, theme, reason, theme.amber, 13.);
        } else if !snapshot.note.is_empty() && active {
            ui.label(RichText::new(&snapshot.note).color(theme.amber));
        }
    });
    style::split(
        ui,
        app,
        720.,
        0.5,
        |app, ui| {
            style::card(ui, theme, 12, |ui| {
                let candidate = snapshot.template.as_ref();
                let live = snapshot.displayed_stage() == Stage::Hashing;
                ui.horizontal(|ui| {
                    icon_label(
                        ui,
                        theme,
                        Icon::Reward,
                        if live || candidate.is_none() {
                            "Block candidate"
                        } else {
                            "Last candidate"
                        },
                    );
                    if let Some(template) = candidate {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(style::heading(
                                format!("Height {}", template.header.height),
                                13.,
                                theme.ink,
                            ));
                        });
                    }
                });
                ui.separator();
                if let Some(template) = candidate {
                    style::reading(ui, theme, "Provider", &template.source.endpoint.to_string());
                    style::reading(
                        ui,
                        theme,
                        "Template request",
                        &format!(
                            "{:.0} ms · {} nodes",
                            template.request_time.as_secs_f64() * 1000.,
                            snapshot.peers
                        ),
                    );
                    style::reading(
                        ui,
                        theme,
                        "Payments",
                        &template.offered_transactions.to_string(),
                    );
                    style::reading(
                        ui,
                        theme,
                        "Subsidy and fees",
                        &format!(
                            "{} + {} CRN",
                            cairn_wallet_desktop::format_amount(Some(
                                &template.subsidy.to_string()
                            )),
                            cairn_wallet_desktop::format_amount(Some(
                                &template.offered_fees.to_string()
                            ))
                        ),
                    );
                } else {
                    ui.label(
                        RichText::new(if active {
                            "Checking the chain for a mining template."
                        } else {
                            "Start mining to see the next block and its fees."
                        })
                        .color(theme.quiet),
                    );
                    if !app.reward.is_empty() {
                        style::reading(ui, theme, "Reward address", &app.reward);
                    }
                }
            });
        },
        |app, ui| {
            style::card(ui, theme, 12, |ui| {
                ui.horizontal(|ui| {
                    ui.label(style::heading("Recent accepted blocks", 15., theme.ink));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if style::action(ui, theme, "View activity", None, false, vec2(0., 32.))
                            .clicked()
                        {
                            app.screen = Screen::Activity;
                        }
                    });
                });
                ui.separator();
                let recent = recent_blocks(snapshot);
                if let Some((height, at)) = recent.latest {
                    style::reading(
                        ui,
                        theme,
                        "Latest block",
                        &format!("{height} · {}", timestamp(at)),
                    );
                    style::reading(
                        ui,
                        theme,
                        "Blocks in recent history",
                        &recent.blocks.to_string(),
                    );
                    style::reading(ui, theme, "Payments included", &recent.payments.to_string());
                    style::reading(ui, theme, "Fees collected", &crn(recent.fees));
                } else {
                    ui.label(RichText::new("No accepted blocks yet").color(theme.quiet));
                }
            });
        },
    );
    let sample = if active {
        snapshot.hardware
    } else {
        Default::default()
    };
    let missing = || "—".to_owned();
    style::card(ui, theme, 10, |ui| {
        if !active {
            ui.label(
                RichText::new("Live hardware readings appear while mining.").color(theme.quiet),
            );
            return;
        }
        let mut readings = Vec::new();
        if let Some(cpu) = sample.cpu_percent {
            readings.push(format!("CPU {cpu:.1}%"));
        }
        if let Some(clock) = sample.clock_mhz {
            readings.push(format!("{clock} MHz"));
        }
        if let Some(temp) = sample.temperature {
            readings.push(format!("{temp:.1} °C"));
        }
        if let Some(memory) = sample.resident {
            readings.push(format!("Memory {:.1} MiB", memory as f64 / 1048576.));
        }
        if let Some(ac) = sample.ac {
            readings.push(if ac {
                "Plugged in".into()
            } else {
                "Battery".into()
            });
        }
        if let Some(level) = sample.battery {
            readings.push(format!("{level}% charge"));
        }
        if readings.is_empty() {
            ui.label(RichText::new("Hardware readings unavailable").color(theme.quiet));
            return;
        }
        let label = format!("Miner resources · {}", readings.join(" · "));
        egui::CollapsingHeader::new(label)
            .id_salt("miner-resources")
            .show(ui, |ui| {
                let stats = egui::Grid::new("resources")
                    .num_columns(2)
                    .spacing(vec2(14., 4.));
                stats.show(ui, |ui| {
                    for (title, value) in [
                        (
                            "Process CPU",
                            sample
                                .cpu_percent
                                .map_or_else(missing, |v| format!("{v:.1}%")),
                        ),
                        (
                            "Resident memory",
                            sample.resident.map_or_else(missing, |v| {
                                format!("{:.1} MiB", v as f64 / 1048576.)
                            }),
                        ),
                        (
                            "CPU clock",
                            sample
                                .clock_mhz
                                .map_or_else(missing, |v| format!("{v} MHz")),
                        ),
                        (
                            "CPU temperature",
                            sample
                                .temperature
                                .map_or_else(missing, |v| format!("{v:.1} °C")),
                        ),
                        (
                            "Power",
                            sample.ac.map_or_else(missing, |ac| {
                                let source = if ac { "Plugged in" } else { "Battery" };
                                sample
                                    .battery
                                    .map_or_else(|| source.into(), |p| format!("{source} · {p}%"))
                            }),
                        ),
                        ("Workers", format!("{} / {}", app.workers, app.cpu_capacity)),
                    ] {
                        ui.label(RichText::new(title).color(theme.quiet));
                        ui.label(style::heading(value, 14., theme.ink));
                        ui.end_row();
                    }
                });
                ui.label(
                    RichText::new("—  Reading unavailable")
                        .size(12.)
                        .color(theme.quiet),
                );
            });
    });
}

fn start_or_configure(app: &mut MinerApp, ui: &mut Ui, theme: Theme) {
    let next = if crypto::decode_address(app.network, app.reward.trim()).is_err() {
        Some((Screen::Mining, "Set reward address", Icon::Wallet))
    } else if !app.endpoints.iter().any(|peer| peer.network == app.network) {
        Some((Screen::Connections, "Add a mining node", Icon::Network))
    } else {
        None
    };
    if let Some((screen, label, icon)) = next {
        if style::action(ui, theme, label, Some(icon), true, vec2(0., 37.)).clicked() {
            if screen == Screen::Mining {
                ui.memory_mut(|memory| memory.request_focus(egui::Id::unique(REWARD_INPUT)));
            }
            app.screen = screen;
            app.error.clear();
        }
    } else if style::action(
        ui,
        theme,
        "Start mining",
        Some(Icon::Cpu),
        true,
        vec2(0., 37.),
    )
    .clicked()
    {
        app.error = app
            .start()
            .err()
            .map_or_else(String::new, |error| error.to_string());
        ui.ctx().request_repaint();
    }
}

fn hash_chart(ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    if snapshot.samples.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new("Hash rate appears when the miner completes a batch.").color(theme.quiet),
        );
        return;
    }
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width().max(80.), 82.),
        egui::Sense::hover(),
    );
    let graph = rect.shrink2(vec2(2., 8.));
    let painter = ui.painter_at(rect);
    for level in [0.0, 0.5, 1.0] {
        let y = egui::lerp(graph.y_range(), level);
        painter.hline(graph.x_range(), y, egui::Stroke::new(1., theme.line));
    }
    let ceiling = snapshot.samples.iter().copied().fold(1., f64::max) as f32;
    let samples = snapshot.samples.len().saturating_sub(1).max(1) as f32;
    let points: Vec<_> = snapshot
        .samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            egui::pos2(
                egui::lerp(graph.x_range(), index as f32 / samples),
                graph.bottom() - graph.height() * (*sample as f32 / ceiling),
            )
        })
        .collect();
    if let Some(last) = points.last() {
        painter.circle_filled(*last, 3.5, theme.teal);
    }
    if points.len() > 1 {
        painter.add(egui::Shape::line(points, egui::Stroke::new(2., theme.teal)));
    }
}

fn mining(app: &mut MinerApp, ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    let active = app.job.is_some();
    ui.add_enabled_ui(!active, |ui| {
        style::card(ui, theme, 12, |ui| {
            let label = ui.label(style::heading("Reward address", 16., theme.ink));
            ui.add(
                egui::TextEdit::singleline(&mut app.reward)
                    .id(egui::Id::unique(REWARD_INPUT))
                    .char_limit(180)
                    .desired_width(f32::INFINITY)
                    .hint_text(format!("{} CRN address", network_name(app.network))),
            )
            .labelled_by(label.id);
        });
    });
    style::split(
        ui,
        app,
        740.,
        0.52,
        |app, ui| {
            ui.add_enabled_ui(!active, |ui| workload(app, ui, theme));
        },
        |app, ui| safeguards(app, ui, theme),
    );
    if active {
        ui.label(
            RichText::new("Stop mining to edit the payout, workload and safeguards.")
                .color(theme.quiet),
        );
    } else {
        start_or_configure(app, ui, theme);
    }
    let summary = snapshot.template.as_ref().map_or_else(
        || "Inspect work".to_owned(),
        |template| {
            format!(
                "Inspect work · Height {} · {} payments · {} worker reports",
                template.header.height,
                template.offered_transactions,
                snapshot.workers.len()
            )
        },
    );
    egui::CollapsingHeader::new(summary)
        .id_salt("work-inspection")
        .show(ui, |ui| {
            inspection(ui, theme, snapshot);
        });
}

fn workload(app: &mut MinerApp, ui: &mut Ui, theme: Theme) {
    style::card(ui, theme, 12, |ui| {
        ui.horizontal(|ui| {
            icon_label(ui, theme, Icon::Cpu, "CPU workload");
            ui.label(
                RichText::new(format!("{} available workers", app.cpu_capacity)).color(theme.quiet),
            );
        });
        let per_worker = pow::MEMORY_KIB / 1024;
        style::control_row(ui, |ui| {
            let mut matched = false;
            for (label, workers) in [
                ("Quiet", 1),
                ("Balanced", app.cpu_capacity.div_ceil(2)),
                ("Maximum", app.cpu_capacity),
            ] {
                let memory = u32::from(workers) * per_worker;
                let selected = !matched && app.workers == workers && app.memory_mib == memory;
                matched |= selected;
                if style::action(ui, theme, label, None, selected, vec2(0., 33.)).clicked() {
                    app.workers = workers;
                    app.memory_mib = memory;
                }
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Workers");
            ui.add(egui::DragValue::new(&mut app.workers).range(1..=app.cpu_capacity))
                .labelled_by(label.id);
            let label = ui.label("Memory limit");
            ui.add(
                egui::DragValue::new(&mut app.memory_mib)
                    .range(per_worker..=4096)
                    .suffix(" MiB"),
            )
            .labelled_by(label.id);
        });
        let required = u32::from(app.workers) * per_worker;
        let summary = format!("{} × {per_worker} MiB = {required} MiB", app.workers);
        style::reading(ui, theme, "Required for proof of work", &summary);
        if required > app.memory_mib {
            style::signal(
                ui,
                theme,
                "Increase the memory limit or reduce the workers.",
                theme.amber,
                13.,
            );
        }
    });
}

fn inspection(ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    style::card(ui, theme, 16, |ui| {
        egui::CollapsingHeader::new("Latest mining candidate")
            .default_open(true)
            .show(ui, |ui| {
                let Some(template) = &snapshot.template else {
                    ui.label("A template appears after the miner verifies a node's chain tip.");
                    return;
                };
                let header = &template.header;
                row(ui, theme, "Candidate height", &header.height.to_string());
                row(ui, theme, "Provider", &template.source.endpoint.to_string());
                row(
                    ui,
                    theme,
                    "Template request",
                    &format!("{:.1} ms", template.request_time.as_secs_f64() * 1000.),
                );
                row(ui, theme, "Candidate timestamp", &timestamp(header.time));
                row(ui, theme, "Subsidy", &crn(template.subsidy));
                row(
                    ui,
                    theme,
                    "Included payments",
                    &template.offered_transactions.to_string(),
                );
                row(ui, theme, "Included fees", &crn(template.offered_fees));
                for (label, value) in [
                    ("Parent block", &header.parent),
                    ("Proof-of-work target", &header.target),
                    ("Candidate witness root", &header.witness_root),
                    ("Coinbase transaction", &template.coinbase),
                ] {
                    ui.label(RichText::new(label).color(theme.quiet));
                    ui.add(egui::Label::new(RichText::new(hex::encode(value)).monospace()).wrap());
                }
            });
    });
    style::card(ui, theme, 16, |ui| {
        egui::CollapsingHeader::new("CPU workers · latest completed batch")
            .default_open(true)
            .show(ui, |ui| {
                row(
                    ui,
                    theme,
                    "Proof of work",
                    &format!(
                        "Argon2d · {} MiB per worker · {} passes · {} lane",
                        pow::MEMORY_KIB / 1024,
                        pow::PASSES,
                        pow::LANES
                    ),
                );
                if snapshot.workers.is_empty() {
                    ui.label("Worker measurements appear after the first batch.");
                }
                for (index, worker) in snapshot.workers.iter().enumerate() {
                    let rate = (!worker.elapsed.is_zero())
                        .then(|| worker.attempts as f64 / worker.elapsed.as_secs_f64());
                    egui::CollapsingHeader::new(format!(
                        "Worker {} · {} hashes · {}",
                        index + 1,
                        worker.attempts,
                        format_rate(rate)
                    ))
                    .id_salt(index)
                    .show(ui, |ui| {
                        row(
                            ui,
                            theme,
                            "Assigned nonces",
                            &format!("{}–{}", worker.first, worker.last),
                        );
                        row(ui, theme, "Nonce stride", &worker.stride.to_string());
                        row(
                            ui,
                            theme,
                            "Worker duration",
                            &format!("{:.2} s", worker.elapsed.as_secs_f64()),
                        );
                    });
                }
            });
    });
    if let Some((id, nonce, accepted)) = snapshot.submission {
        style::card(ui, theme, 16, |ui| {
            ui.label(style::heading("Latest solution", 16., theme.ink));
            row(
                ui,
                theme,
                "Submission",
                if accepted {
                    "Accepted by a node"
                } else {
                    "Awaiting acceptance evidence"
                },
            );
            row(ui, theme, "Nonce", &nonce.to_string());
            ui.add(egui::Label::new(RichText::new(hex::encode(id)).monospace()).wrap());
        });
    }
}

fn connections(app: &mut MinerApp, ui: &mut Ui, theme: Theme, snapshot: &Snapshot) {
    let active = app.job.is_some();
    style::card(ui, theme, 12, |ui| {
        let wide = ui.available_width() >= 630.;
        style::control_row(ui, |ui| {
            ui.label(style::heading("Mining network", 15., theme.ink));
            ui.add_enabled_ui(app.job.is_none() && app.node_connect.is_none(), |ui| {
                egui::ComboBox::from_id_salt("miner-network")
                    .selected_text(network_name(app.network))
                    .show_ui(ui, |ui| {
                        for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
                            if ui
                                .selectable_label(app.network == network, network_name(network))
                                .clicked()
                                && app.network != network
                            {
                                app.error = app
                                    .select_network(network)
                                    .err()
                                    .map_or_else(String::new, |error| error.to_string());
                            }
                        }
                    });
            });
            let saved = app
                .endpoints
                .iter()
                .filter(|peer| peer.network == app.network)
                .count();
            ui.label(
                RichText::new(format!(
                    "{saved} saved {}",
                    if saved == 1 { "node" } else { "nodes" }
                ))
                .color(theme.quiet),
            );
            if wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    discovery(app, ui, theme)
                });
            }
        });
        if !wide {
            discovery(app, ui, theme);
        }
    });
    style::card(ui, theme, 12, |ui| {
        ui.add_enabled_ui(!active && app.node_connect.is_none(), |ui| {
            let label = ui.label("Node IP and port");
            let trust = app.node_trust.is_some();
            let wide = ui.available_width() >= 490. && !trust;
            let input = ui
                .horizontal(|ui| {
                    let width = ui.available_width() - if wide { 144. } else { 0. };
                    let input = ui
                        .add_sized(
                            vec2(width, 34.),
                            egui::TextEdit::singleline(&mut app.node_input)
                                .char_limit(384)
                                .hint_text("192.0.2.1:39491"),
                        )
                        .labelled_by(label.id);
                    let clicked = wide
                        && style::action(
                            ui,
                            theme,
                            "Connect",
                            Some(Icon::Plus),
                            true,
                            vec2(134., 34.),
                        )
                        .clicked();
                    (input, clicked)
                })
                .inner;
            let (input, connect) = input;
            let submitted =
                input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if input.changed() {
                app.node_trust = None;
            }
            if let Some((peer, previous)) = app.node_trust {
                ui.label(format!(
                    "{} · {}",
                    network_name(peer.network),
                    peer.endpoint
                ));
                ui.label(if previous.is_some_and(|id| id != peer.id) {
                    "The key changed. Verify the new identity with the operator before trusting it."
                } else {
                    "The node proved possession of its key. Cairn cannot verify the operator."
                });
                if peer.network != app.network {
                    ui.label("Save it for that network. The active mining network stays selected.");
                }
            }
            let label = if trust { "Trust this node" } else { "Connect" };
            if connect
                || (!wide
                    && style::action(ui, theme, label, Some(Icon::Plus), true, vec2(0., 35.))
                        .clicked())
                || (submitted && !trust)
            {
                app.error = app
                    .connect_node(&ui.ctx().clone(), trust)
                    .err()
                    .map_or_else(String::new, |error| error.to_string());
            }
        });
        if app.node_connect.is_some() {
            ui.label("Checking the mining service and node identity…");
        }
    });
    let nodes: Vec<_> = app
        .endpoints
        .iter()
        .copied()
        .filter(|node| node.network == app.network)
        .collect();
    if nodes.is_empty() {
        ui.label(RichText::new("No nodes configured for this network.").color(theme.quiet));
    }
    for peer in nodes {
        ui.push_id(peer.endpoint, |ui| {
            style::card(ui, theme, 10, |ui| node_card(app, ui, theme, active, peer));
        });
    }
    if app.discover && !app.discoveries.is_empty() {
        ui.label(style::heading("Remembered fallbacks", 15., theme.ink));
        for peer in app.discoveries.clone() {
            if app
                .endpoints
                .iter()
                .any(|p| p.network == peer.network && p.endpoint == peer.endpoint)
            {
                continue;
            }
            style::card(ui, theme, 10, |ui| {
                style::control_row(ui, |ui| {
                    ui.label(peer.endpoint.to_string());
                    if !active
                        && style::action(ui, theme, "Forget", None, false, vec2(75., 32.)).clicked()
                        && let Some(root) = &app.state_root
                    {
                        match cairn::miner_profiles::Profiles::new(root).forget_discovery(peer) {
                            Ok(()) => app.refresh_discoveries(),
                            Err(error) => app.error = error.to_string(),
                        }
                    }
                });
            });
        }
    }
    if active {
        ui.label(
            RichText::new(format!(
                "{} usable nodes in the current session",
                snapshot.peers
            ))
            .color(theme.quiet),
        );
    }
    if let Some(job) = &mut app.job {
        let traffic = job.rates.sample(&job.traffic);
        cairn_wallet_desktop::operator_shell::transfer_card(
            ui,
            theme,
            traffic,
            "Mining service traffic",
        );
    }
}

fn discovery(app: &mut MinerApp, ui: &mut Ui, theme: Theme) {
    ui.add_enabled_ui(app.job.is_none() && app.node_connect.is_none(), |ui| {
        let mut discover = app.discover;
        style::toggle(ui, theme, &mut discover, "Discover additional signed nodes");
        if discover != app.discover
            && let Err(error) = app.set_discovery(discover)
        {
            app.error = error.to_string();
        }
    });
}

fn node_card(app: &mut MinerApp, ui: &mut Ui, theme: Theme, active: bool, peer: Peer) {
    let testing = app.tests.iter().any(|test| test.peer == peer);
    let wide = ui.available_width() >= 770.;
    let mut copied = false;
    let mut address = |ui: &mut Ui| {
        let address = peer.endpoint.to_string();
        copied = style::identity(ui, theme, "Address", &address);
    };
    let fingerprint = hex::encode(peer.id);
    let identity = |ui: &mut Ui| {
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "Identity {}…{}",
                    &fingerprint[..12],
                    &fingerprint[116..]
                ))
                .color(theme.quiet),
            )
            .truncate(),
        )
        .on_hover_text(&fingerprint);
    };
    if wide {
        ui.horizontal(|ui| {
            let width = ui.available_width() - 560.;
            ui.allocate_ui(vec2(width, 32.), |ui| {
                ui.set_min_width(width);
                address(ui);
            });
            ui.allocate_ui(vec2(280., 32.), |ui| {
                ui.set_min_width(280.);
                identity(ui);
            });
            node_actions(app, ui, theme, active, peer, testing);
        });
    } else {
        address(ui);
        identity(ui);
        node_actions(app, ui, theme, active, peer, testing);
    }
    if copied {
        app.notice.set("Address copied", theme.green);
    }
}

fn node_actions(
    app: &mut MinerApp,
    ui: &mut Ui,
    theme: Theme,
    active: bool,
    peer: Peer,
    testing: bool,
) {
    style::control_row(ui, |ui| {
        ui.add_enabled_ui(!testing && app.tests.len() < MAX_CONNECTIONS, |ui| {
            let label = if testing {
                "Testing…"
            } else {
                "Test connection"
            };
            if style::action(ui, theme, label, None, false, vec2(152., 32.)).clicked() {
                let ctx = ui.ctx().clone();
                app.error = app
                    .test_node(peer, &ctx)
                    .err()
                    .map_or_else(String::new, |error| error.to_string());
            }
        });
        ui.add_enabled_ui(!active, |ui| {
            if style::action(ui, theme, "Remove", None, false, vec2(98., 32.)).clicked() {
                app.error = app
                    .remove_node(peer)
                    .err()
                    .map_or_else(String::new, |error| error.to_string());
            }
        });
    });
}

#[derive(Default)]
struct RecentBlocks {
    latest: Option<(u32, u64)>,
    blocks: usize,
    payments: usize,
    fees: u128,
}

fn recent_blocks(snapshot: &Snapshot) -> RecentBlocks {
    let mut recent = RecentBlocks::default();
    for item in &snapshot.activity {
        if let ActivityKind::Accepted {
            height, details, ..
        } = item.kind
        {
            recent.latest.get_or_insert((height, item.at));
            recent.blocks += 1;
            recent.payments += details.transactions.saturating_sub(1);
            recent.fees += u128::from(details.fees);
        }
    }
    recent
}

#[test]
fn recent_blocks_exclude_interruptions_and_distinguish_session_totals() {
    let mut snapshot = Snapshot::default();
    snapshot.record(
        super::Event::Accepted {
            height: 20,
            id: [1; 64],
            details: cairn::miner::BlockDetails {
                transactions: 4,
                fees: 15,
                ..Default::default()
            },
        },
        Duration::ZERO,
    );
    snapshot.push_activity(ActivityKind::Paused("interrupted".into()));
    snapshot.record(
        super::Event::Accepted {
            height: 21,
            id: [2; 64],
            details: cairn::miner::BlockDetails {
                transactions: 1,
                fees: 0,
                ..Default::default()
            },
        },
        Duration::ZERO,
    );
    snapshot.accepted = 100;
    let recent = recent_blocks(&snapshot);
    assert_eq!(recent.latest.unwrap().0, 21);
    assert_eq!(recent.blocks, 2);
    assert_eq!(recent.payments, 3);
    assert_eq!(recent.fees, 15);
}

fn activity(ui: &mut Ui, theme: Theme, snapshot: &Snapshot, expanded: &mut Option<cairn::Digest>) {
    let recent = recent_blocks(snapshot);
    style::card(ui, theme, 12, |ui| {
        style::metrics(
            ui,
            theme,
            &[
                ("Accepted this session", snapshot.accepted.to_string()),
                (
                    "Latest accepted block",
                    recent
                        .latest
                        .map_or_else(|| "—".into(), |(h, _)| h.to_string()),
                ),
                ("Payments in recent blocks", recent.payments.to_string()),
                ("Fees in recent blocks", crn(recent.fees)),
            ],
            175.,
        );
    });
    if snapshot.activity.is_empty() {
        ui.label(
            RichText::new("Accepted blocks and interruptions appear here.").color(theme.quiet),
        );
        return;
    }
    if let Some(id) = expanded
        && !snapshot.activity.iter().any(
            |item| matches!(item.kind, ActivityKind::Accepted { id: block, .. } if block == *id),
        )
    {
        *expanded = None;
    }
    style::card(ui, theme, 12, |ui| {
        let wide = ui.available_width() >= 740.;
        if wide {
            activity_columns(ui, |ui, column| {
                ui.label(
                    RichText::new(
                        [
                            "Event",
                            "Time · UTC",
                            "Payments",
                            "Reward incl. fees",
                            "Details",
                        ][column],
                    )
                    .color(theme.quiet)
                    .size(12.),
                );
            });
        }
        for (index, item) in snapshot.activity.iter().enumerate() {
            if wide || index > 0 {
                ui.separator();
            }
            match &item.kind {
                ActivityKind::Accepted {
                    height,
                    id,
                    details,
                } => {
                    let open = *expanded == Some(*id);
                    let time = timestamp(item.at);
                    let payments = details.transactions.saturating_sub(1).to_string();
                    let reward = crn(details.reward);
                    let mut toggle = |ui: &mut Ui| {
                        if style::action(
                            ui,
                            theme,
                            if open { "Hide details" } else { "Details" },
                            None,
                            false,
                            vec2(106., 32.),
                        )
                        .clicked()
                        {
                            *expanded = if open { None } else { Some(*id) };
                        }
                    };
                    let label = format!("Block {height} accepted");
                    if wide {
                        activity_columns(ui, |ui, column| match column {
                            0 => {
                                style::signal(ui, theme, &label, theme.green, 14.);
                            }
                            1 => {
                                ui.label(&time);
                            }
                            2 => {
                                ui.label(&payments);
                            }
                            3 => {
                                ui.label(style::heading(&reward, 13., theme.ink));
                            }
                            _ => toggle(ui),
                        });
                    } else {
                        style::control_row(ui, |ui| {
                            style::signal(ui, theme, &label, theme.green, 14.);
                            toggle(ui);
                        });
                        ui.label(RichText::new(&time).color(theme.quiet));
                        style::reading(ui, theme, "Payments", &payments);
                        style::reading(ui, theme, "Reward incl. fees", &reward);
                    }
                    if open {
                        style::panel(ui, theme, theme.selected, 10, |ui| {
                            style::metrics(
                                ui,
                                theme,
                                &[
                                    ("Transactions", details.transactions.to_string()),
                                    ("Fees", crn(details.fees)),
                                    ("Size", format!("{} bytes", details.bytes)),
                                    ("Nonce", details.nonce.to_string()),
                                ],
                                140.,
                            );
                            style::reading(ui, theme, "Block time", &timestamp(details.timestamp));
                            style::identity(ui, theme, "Block ID", &hex::encode(id));
                        });
                    }
                }
                ActivityKind::Paused(reason) => {
                    style::signal(ui, theme, "Mining interrupted", theme.amber, 14.);
                    ui.label(reason);
                    ui.label(RichText::new(timestamp(item.at)).color(theme.quiet));
                }
            }
        }
    });
}

fn activity_columns(ui: &mut Ui, mut cell: impl FnMut(&mut Ui, usize)) {
    ui.horizontal(|ui| {
        let width = ui.available_width() - 4. * ui.spacing().item_spacing.x;
        for (index, fraction) in [0.27, 0.23, 0.11, 0.22, 0.17].into_iter().enumerate() {
            ui.allocate_ui_with_layout(
                vec2(width * fraction, 32.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(width * fraction);
                    cell(ui, index);
                },
            );
        }
    });
}

fn settings(app: &mut MinerApp, ui: &mut Ui, theme: Theme) {
    app.settings.show(
        ui,
        theme,
        "Miner",
        "Cairn stops mining and waits for the worker to finish.",
    );
}

fn safeguards(app: &mut MinerApp, ui: &mut Ui, theme: Theme) {
    style::card(ui, theme, 12, |ui| {
        icon_label(ui, theme, Icon::Lock, "Automatic stop");
        ui.label(
            RichText::new("Zero disables a limit. Save changes before starting.")
                .color(theme.quiet),
        );
        ui.add_enabled_ui(app.job.is_none(), |ui| {
            let draft = &mut app.draft_limits;
            ui.horizontal_wrapped(|ui| {
                let label = ui.label("Duration");
                ui.add(
                    egui::DragValue::new(&mut draft.minutes)
                        .range(0..=10080)
                        .suffix(" min"),
                )
                .labelled_by(label.id);
                let label = ui.label("Blocks");
                ui.add(egui::DragValue::new(&mut draft.blocks).range(0..=10000))
                    .labelled_by(label.id);
            });
            style::toggle(ui, theme, &mut draft.ac_only, "Require external power");
            if cfg!(target_os = "linux") || draft.temperature > 0 {
                ui.horizontal_wrapped(|ui| {
                    let label = ui.label("CPU temperature limit");
                    ui.add(
                        egui::DragValue::new(&mut draft.temperature)
                            .range(0..=100)
                            .suffix(" °C"),
                    )
                    .labelled_by(label.id);
                });
                ui.label(
                    "Choose 50–100 °C or zero. Mining stops if the required sensor is unavailable.",
                );
            } else {
                ui.label(
                    RichText::new("CPU temperature limits require a supported Linux CPU sensor.")
                        .color(theme.quiet),
                );
            }
            ui.label(
                RichText::new("External power mode stops mining if power status is unknown.")
                    .color(theme.quiet),
            );
            if app.draft_limits != app.limits || app.invalid_limits {
                style::control_row(ui, |ui| {
                    if style::action(ui, theme, "Save safeguards", None, true, vec2(0., 34.))
                        .clicked()
                    {
                        match app.set_limits(app.draft_limits) {
                            Ok(()) => app.notice.set("Safeguards saved", theme.green),
                            Err(error) => app.error = error.to_string(),
                        }
                    }
                    if style::action(ui, theme, "Discard changes", None, false, vec2(0., 34.))
                        .clicked()
                    {
                        app.draft_limits = app.limits;
                    }
                });
            }
        });
        if app.job.is_some() {
            ui.label("Stop mining to edit safeguards.");
        }
    });
}

fn row(ui: &mut Ui, theme: Theme, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).color(theme.quiet));
        ui.label(style::heading(value, 14., theme.ink));
    });
}

fn icon_label(ui: &mut Ui, theme: Theme, icon: Icon, label: &str) {
    ui.horizontal(|ui| {
        let (bounds, _) = ui.allocate_exact_size(vec2(20., 20.), egui::Sense::hover());
        style::icon(ui.painter(), bounds.center(), 18., icon, theme.teal);
        ui.label(style::heading(label, 15., theme.ink));
    });
}

fn crn(grains: impl ToString) -> String {
    format!(
        "{} CRN",
        cairn_wallet_desktop::format_amount(Some(&grains.to_string()))
    )
}

fn format_rate(rate: Option<f64>) -> String {
    rate.map_or_else(|| "— H/s".into(), |rate| format!("{rate:.1} H/s"))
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

fn timestamp(seconds: u64) -> String {
    time::OffsetDateTime::from_unix_timestamp(seconds as i64).map_or_else(
        |_| "Time unavailable".into(),
        |time| {
            format!(
                "{} · {:02}:{:02} UTC",
                time.date(),
                time.hour(),
                time.minute()
            )
        },
    )
}

fn network_name(network: Network) -> &'static str {
    match network {
        Network::Mainnet => "Mainnet",
        Network::Testnet => "Testnet",
        Network::Regtest => "Regtest",
    }
}
