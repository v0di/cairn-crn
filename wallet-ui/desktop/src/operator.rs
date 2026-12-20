use super::*;
use cairn::{Network, RunResult, operator as engine};
use cairn_wallet_desktop::bootstrap::{self, Record};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct NodeOptions {
    network: String,
    directory: PathBuf,
    name: String,
    bind: String,
    port: String,
    peers: String,
    #[serde(default)]
    peer_bindings: Option<(String, Vec<Record>)>,
    advertise: String,
    wallet_ids: String,
    open_peers: bool,
    existing: bool,
    advanced: bool,
    #[serde(skip)]
    password: Zeroizing<String>,
}

pub(super) struct Launch {
    pub config: engine::Launch,
    pub name: String,
    pub existing: bool,
    pub password: Zeroizing<Vec<u8>>,
}

impl NodeOptions {
    pub(super) fn new(root: &std::path::Path, network: &str) -> Self {
        let network = Network::named(network).unwrap_or(Network::Testnet);
        Self {
            network: network.name().into(),
            directory: root.join("nodes").join(network.name()),
            name: format!("{} local node", network_name(network.name())),
            bind: "127.0.0.1".into(),
            port: network.port().to_string(),
            peers: String::new(),
            peer_bindings: None,
            advertise: String::new(),
            wallet_ids: String::new(),
            open_peers: true,
            existing: false,
            advanced: false,
            password: Zeroizing::default(),
        }
    }

    pub(super) fn saved(profile: crate::local_profiles::LocalProfile) -> RunResult<Self> {
        let peers = profile.bootstrap_peers()?;
        let bindings = peers.iter().copied().map(Record::from).collect();
        Ok(Self {
            peer_bindings: Some((profile.network.clone(), bindings)),
            network: profile.network,
            directory: profile.directory,
            name: profile.name,
            bind: profile.bind.ip().to_string(),
            port: profile.bind.port().to_string(),
            peers: peers
                .iter()
                .map(|peer| peer.endpoint.to_string())
                .collect::<Vec<_>>()
                .join(" "),
            advertise: profile
                .advertise
                .map(|address| address.to_string())
                .unwrap_or_default(),
            wallet_ids: profile.wallet_ids.join(" "),
            open_peers: profile.open_peers,
            existing: true,
            advanced: false,
            password: Zeroizing::default(),
        })
    }

    fn launch(&mut self) -> RunResult<Launch> {
        let password = Zeroizing::new(self.password.as_bytes().to_vec());
        self.password.zeroize();
        let network = Network::named(&self.network)?;
        let saved = match &self.peer_bindings {
            Some((scope, entries)) if scope == network.name() => entries
                .iter()
                .map(|entry| entry.peer(network))
                .collect::<RunResult<Vec<_>>>()?,
            _ => Vec::new(),
        };
        let config = engine::Launch {
            network,
            directory: self.directory.clone(),
            bind: std::net::SocketAddr::new(self.bind.trim().parse()?, self.port.trim().parse()?),
            advertise: if self.advertise.trim().is_empty() {
                None
            } else {
                Some(self.advertise.trim().parse()?)
            },
            bootstrap: self
                .peers
                .split_whitespace()
                .map(|address| bootstrap::candidate(network, address, &saved))
                .collect::<Result<_, _>>()?,
            wallet_ids: self
                .wallet_ids
                .split_whitespace()
                .map(|id| {
                    let mut bytes = [0; 64];
                    hex::decode_to_slice(id, &mut bytes)?;
                    Ok::<_, hex::FromHexError>(bytes)
                })
                .collect::<Result<_, _>>()?,
            open_peers: self.open_peers,
            prune: None,
        };
        Ok(Launch {
            config,
            name: self.name.trim().into(),
            existing: self.existing,
            password,
        })
    }
}

struct MiningRun {
    id: String,
    stopping: bool,
    seconds: u64,
    attempts: u64,
    accepted: u64,
}

#[cfg_attr(not(feature = "visual-fixtures"), derive(Default))]
pub(super) struct MiningForm {
    #[cfg(feature = "visual-fixtures")]
    address: String,
    #[cfg(feature = "visual-fixtures")]
    workers: u32,
    #[cfg(feature = "visual-fixtures")]
    memory_mib: u32,
    candidate: Option<MiningRun>,
}

#[cfg(feature = "visual-fixtures")]
fn mining_threads() -> u32 {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(64) as u32
}

#[cfg(feature = "visual-fixtures")]
impl Default for MiningForm {
    fn default() -> Self {
        Self {
            address: String::new(),
            workers: 1,
            memory_mib: 64,
            candidate: None,
        }
    }
}

impl Wallet {
    pub(super) fn cancel_mining(&mut self) {
        let Some(run) = &self.mining_form.candidate else {
            return;
        };
        if run.stopping {
            return;
        }
        let id = run.id.clone();
        if self.service.as_ref().is_some_and(|service| {
            service.post("stop-mining", self.generation, Command::StopMining(id))
        }) {
            if let Some(run) = &mut self.mining_form.candidate {
                run.stopping = true;
            }
        } else {
            self.fail("mining-stop-queue");
        }
    }

    pub(super) fn reset_operator(&mut self) {
        #[cfg(feature = "visual-fixtures")]
        self.mining_form.address.zeroize();
        self.node_options = None;
        self.operator_dialog = None;
    }

    pub(super) fn mining_did_not_start(&mut self) {
        self.mining_form.candidate = None;
    }

    pub(super) fn mining_stopped(&mut self) {
        if let Some(run) = self.mining_form.candidate.take() {
            self.notice(
                format!("Mining stopped · {} blocks accepted", run.accepted),
                false,
            );
        }
    }

    pub(super) fn apply_mining_status(&mut self, rows: &Value) {
        let Some(run) = &mut self.mining_form.candidate else {
            return;
        };
        if self.busy == Some("start-mining") {
            return;
        }
        let Some(samples) = rows.as_array() else {
            return;
        };
        let status = samples.iter().find(|row| row["id"] == run.id);
        if let Some(row) = status {
            run.seconds = row["seconds"].as_u64().unwrap_or_default();
            run.attempts = row["attempts"].as_u64().unwrap_or_default();
            run.accepted = row["accepted"].as_u64().unwrap_or_default();
        }
        if !status.is_some_and(|row| row["running"] == true) {
            self.mining_form.candidate = None;
        }
    }

    #[cfg(feature = "visual-fixtures")]
    pub(super) fn mining_page(&mut self, ui: &mut Ui, t: Theme) {
        let available = self.active_node().is_some_and(|row| row["local"] == true)
            && self.node["state"] == "connected";
        style::split(
            ui,
            self,
            760.,
            0.63,
            |this, ui| this.mining_controls(ui, t, available),
            |this, ui| this.mining_status(ui, t, available),
        );
    }

    #[cfg(feature = "visual-fixtures")]
    fn mining_controls(&mut self, ui: &mut Ui, t: Theme, available: bool) {
        let running = self.mining_form.candidate.is_some();
        card(ui, t, 14, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            ui.horizontal(|ui| {
                ui.label(heading("Mining settings", 18., t.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(run) = &self.mining_form.candidate {
                        let stopping = run.stopping;
                        if ui
                            .add_enabled_ui(!stopping, |ui| {
                                action(
                                    ui,
                                    t,
                                    if stopping {
                                        "Stopping…"
                                    } else {
                                        "Stop mining"
                                    },
                                    None,
                                    true,
                                    vec2(112., 34.),
                                )
                            })
                            .inner
                            .clicked()
                        {
                            self.cancel_mining();
                        }
                    } else if ui
                        .add_enabled_ui(available && self.busy.is_none(), |ui| {
                            action(
                                ui,
                                t,
                                "Start mining",
                                Some(Icon::Cpu),
                                true,
                                vec2(126., 34.),
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.start_mining();
                    }
                });
            });

            ui.add_enabled_ui(!running, |ui| {
                let label = ui
                    .horizontal(|ui| {
                        let label = ui.label(heading("Reward address", 13., t.ink));
                        let address = str_field(&self.profile, "address");
                        if !self.locked() && !address.is_empty() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if action(
                                    ui,
                                    t,
                                    "Use wallet address",
                                    Some(Icon::Wallet),
                                    false,
                                    vec2(0., 32.),
                                )
                                .clicked()
                                {
                                    self.mining_form.address = address.into();
                                    if self.error == "mining-reward-address" {
                                        self.error.clear();
                                    }
                                }
                            });
                        }
                        label
                    })
                    .inner;
                if ui
                    .add_sized(
                        vec2(ui.available_width(), 34.),
                        egui::TextEdit::singleline(&mut self.mining_form.address)
                            .hint_text("Enter a CRN address on this network"),
                    )
                    .labelled_by(label.id)
                    .changed()
                    && self.error == "mining-reward-address"
                {
                    self.error.clear();
                }
                if self.error == "mining-reward-address" {
                    style::signal(ui, t, public_error(&self.error), t.red, 13.);
                }
                self.mining_hardware(ui, t);
            });
        });
    }

    #[cfg(feature = "visual-fixtures")]
    fn mining_status(&mut self, ui: &mut Ui, t: Theme, available: bool) {
        card(ui, t, 14, |ui| {
            ui.label(heading("Node and chain", 18., t.ink));
            let node = self
                .active_node()
                .map(|row| str_field(row, "name"))
                .unwrap_or("No node selected");
            let height = self.node["chain"]["height"]
                .as_u64()
                .map(|height| height.to_string());
            self.data_row(ui, t, "Network", network_name(&self.network), false);
            self.data_row(ui, t, "Local node", node, false);
            self.data_row(
                ui,
                t,
                "Chain height",
                height.as_deref().unwrap_or("—"),
                true,
            );
            self.data_row(
                ui,
                t,
                "Next block work",
                self.node["chain"]["nextBlockWork"].as_str().unwrap_or("—"),
                true,
            );
            style::signal(
                ui,
                t,
                if self.mining_active() {
                    "Mining session active"
                } else if available {
                    "Ready"
                } else {
                    "Local node unavailable"
                },
                if available { t.green } else { t.amber },
                13.,
            );
            if !available
                && action(
                    ui,
                    t,
                    "Open Network",
                    Some(Icon::Network),
                    false,
                    vec2(132., 34.),
                )
                .clicked()
            {
                self.nav_to(Page::Network);
            }
        });
        if let Some(run) = &self.mining_form.candidate {
            let stats = run.attempts;
            let rate = stats as f64 / (run.seconds as f64).max(0.2);
            card(ui, t, 14, |ui| {
                ui.label(heading("Current session", 18., t.ink));
                self.data_row(ui, t, "Average hash rate", &format!("{rate:.0} H/s"), true);
                self.data_row(ui, t, "Blocks accepted", &run.accepted.to_string(), true);
                self.data_row(ui, t, "Hashes", &stats.to_string(), true);
                self.data_row(ui, t, "Session time", &format!("{} s", run.seconds), true);
            });
        }
    }

    #[cfg(feature = "visual-fixtures")]
    fn mining_hardware(&mut self, ui: &mut Ui, t: Theme) {
        style::slider(
            ui,
            t,
            "Mining threads",
            &mut self.mining_form.workers,
            1..=mining_threads(),
        );
        let per_worker = cairn::pow::MEMORY_KIB.div_ceil(1024);
        let required = self.mining_form.workers * per_worker;
        self.mining_form.memory_mib = self.mining_form.memory_mib.max(required);
        style::slider(
            ui,
            t,
            "Memory limit (MiB)",
            &mut self.mining_form.memory_mib,
            required..=mining_threads() * per_worker + 64,
        );
    }

    pub(super) fn mining_banner(&mut self, ui: &mut Ui, t: Theme) {
        let Some(run) = &self.mining_form.candidate else {
            return;
        };
        let (seconds, stopping) = (run.seconds, run.stopping);
        let rate = run.attempts as f64 / (seconds as f64).max(0.2);
        let accepted = run.accepted;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(!stopping, |ui| {
                    action(ui, t, "Stop", None, false, vec2(54., 31.))
                })
                .inner
                .on_hover_text("Stop mining")
                .clicked()
            {
                self.cancel_mining();
            }
            style::signal(
                ui,
                t,
                if stopping { "Stopping miner" } else { "Mining" },
                if stopping { t.amber } else { t.green },
                13.,
            );
            ui.label(
                RichText::new(format!(
                    "Session {:02}:{:02}:{:02}",
                    seconds / 3600,
                    seconds / 60 % 60,
                    seconds % 60
                ))
                .color(t.quiet),
            );
            ui.label(
                RichText::new(format!("CPU · {rate:.0} H/s · {accepted} accepted")).color(t.quiet),
            );
        });
    }

    pub(super) fn mining_active(&self) -> bool {
        self.mining_form.candidate.is_some()
    }

    #[cfg(feature = "visual-fixtures")]
    fn start_mining(&mut self) {
        let address = self.mining_form.address.trim().to_owned();
        if Network::named(&self.network)
            .ok()
            .is_none_or(|network| cairn::crypto::decode_address(network, &address).is_err())
        {
            self.fail("mining-reward-address");
            return;
        }
        let Some(id) = self
            .active_node()
            .filter(|row| row["local"] == true)
            .and_then(|row| row["id"].as_str())
            .map(str::to_owned)
        else {
            self.fail("node-stopped");
            return;
        };
        self.send(
            "start-mining",
            Command::StartMining(
                id.clone(),
                address,
                self.mining_form.workers as u16,
                self.mining_form.memory_mib,
            ),
        );
        if self.busy == Some("start-mining") {
            self.mining_form.candidate = Some(MiningRun {
                id,
                stopping: false,
                seconds: 0,
                attempts: 0,
                accepted: 0,
            });
        }
    }

    pub(super) fn operator_windows(&mut self, ctx: &egui::Context, t: Theme) {
        if let Some(form) = self.node_options.as_mut() {
            let starting = self.busy == Some("start-local-node");
            let mut launch = None;
            let window = style::dialog(ctx, t, "launch-local-node", 490., |ui| {
                ui.label(heading(
                    if form.existing {
                        "Start saved node"
                    } else {
                        "Create a node"
                    },
                    21.,
                    t.ink,
                ));
                ui.add_enabled_ui(!starting, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for network in ["mainnet", "testnet", "regtest"] {
                            if action(
                                ui,
                                t,
                                network_name(network),
                                None,
                                form.network == network,
                                vec2(86., 36.),
                            )
                            .clicked()
                                && !form.existing
                                && form.network != network
                            {
                                let old = NodeOptions::new(&self.root, &form.network);
                                let new = NodeOptions::new(&self.root, network);
                                if form.directory == old.directory {
                                    form.directory = new.directory;
                                }
                                if form.port == old.port {
                                    form.port = new.port;
                                }

                                form.network = network.into();
                            }
                        }
                    });
                    Self::edit(ui, t, "Node name", "Local node", &mut form.name, false);
                    ui.label(
                        RichText::new(form.directory.to_string_lossy())
                            .color(t.quiet)
                            .small(),
                    );
                    if !form.existing
                        && action(
                            ui,
                            t,
                            "Choose data folder",
                            Some(Icon::Folder),
                            false,
                            vec2(150., 36.),
                        )
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        form.directory = path;
                    }
                    ui.label(
                        RichText::new(
                            "Wallet connection details are available after the node starts.",
                        )
                        .color(t.quiet),
                    );
                    Self::edit(
                        ui,
                        t,
                        "Bootstrap peers",
                        "IP:port addresses separated by spaces",
                        &mut form.peers,
                        true,
                    );
                    ui.label("Node identity password");
                    let password = ui.add(
                        egui::TextEdit::singleline(&mut *form.password)
                            .password(true)
                            .char_limit(1024)
                            .desired_width(ui.available_width()),
                    );
                    clear_password_undo(ui, password.id);
                    if action(
                        ui,
                        t,
                        if form.advanced {
                            "Hide advanced settings"
                        } else {
                            "Advanced settings"
                        },
                        None,
                        false,
                        vec2(157., 37.),
                    )
                    .clicked()
                    {
                        form.advanced = !form.advanced;
                    }
                    if form.advanced {
                        style::toggle(
                            ui,
                            t,
                            &mut form.open_peers,
                            "Allow authenticated public peers",
                        );
                        Self::edit(ui, t, "Listen IP", "127.0.0.1", &mut form.bind, false);
                        Self::edit(
                            ui,
                            t,
                            "Peer port",
                            "0 for an automatic port",
                            &mut form.port,
                            false,
                        );
                        Self::edit(
                            ui,
                            t,
                            "Advertised endpoint",
                            "Blank discovers an address from each connection",
                            &mut form.advertise,
                            false,
                        );
                        Self::edit(
                            ui,
                            t,
                            "Authorized wallet identities",
                            "Fingerprints separated by spaces",
                            &mut form.wallet_ids,
                            true,
                        );
                    }
                });
                if ui
                    .add_enabled_ui(!starting && self.busy.is_none(), |ui| {
                        action(
                            ui,
                            t,
                            if starting {
                                "Starting node…"
                            } else if form.existing {
                                "Start node"
                            } else {
                                "Create and start"
                            },
                            None,
                            true,
                            vec2(140., 42.),
                        )
                    })
                    .inner
                    .clicked()
                {
                    launch = Some(form.launch());
                }
                action(ui, t, "Cancel", None, false, vec2(94., 36.)).clicked()
            });
            if let Some(job) = launch {
                match job {
                    Ok(job) => self.send("start-local-node", Command::StartNode(Box::new(job))),
                    Err(_) => self.fail("node-options"),
                }
            }
            if !starting && (window.inner || window.should_close()) {
                self.node_options = None;
            }
            return;
        }
        let Some(dialog) = self.operator_dialog.clone() else {
            return;
        };
        let window = style::dialog(ctx, t, "node-action", 405., |ui| {
            ui.label(heading(
                if dialog.remove {
                    "Remove saved node?"
                } else {
                    "Stop node?"
                },
                21.,
                t.ink,
            ));
            ui.label(&dialog.name);
            if dialog.external {
                ui.label("Cairn removes the saved address and trust details from this wallet.");
            } else if dialog.remove {
                ui.label("Cairn waits for the node to shut down before removing it from the list. The chain data stays in its folder.");
            } else {
                ui.label(
                    "The node disconnects its peers and connected wallets, then closes its database.",
                );
            }
            let confirm = ui
                .add_enabled_ui(self.busy.is_none(), |ui| {
                    action(
                        ui,
                        t,
                        if dialog.external {
                            "Remove connection"
                        } else if dialog.remove {
                            "Stop and remove"
                        } else {
                            "Stop node"
                        },
                        None,
                        true,
                        vec2(148., 42.),
                    )
                })
                .inner
                .clicked();
            let cancel = action(ui, t, "Cancel", None, false, vec2(94., 36.)).clicked();
            (confirm, cancel)
        });
        if window.inner.0 {
            if dialog.remove {
                self.send(
                    "remove-node",
                    Command::RemoveNode(dialog.id, dialog.network),
                );
            } else {
                self.send(
                    "shutdown-local-node",
                    Command::StopNode(dialog.id, dialog.network),
                );
            }
            self.operator_dialog = None;
        } else if window.inner.1 || window.should_close() {
            self.operator_dialog = None;
        }
    }
}

#[derive(Clone)]
pub(super) struct OperatorDialog {
    pub id: String,
    pub network: String,
    pub name: String,
    pub remove: bool,
    pub external: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_profiles::LocalProfile;

    #[test]
    fn new_node_allows_public_peers_and_saved_choice_is_preserved() -> RunResult<()> {
        for network in ["mainnet", "testnet", "regtest"] {
            let mut form = NodeOptions::new(std::path::Path::new("fixture"), network);
            let mut launch = form.launch()?;
            assert!(launch.config.open_peers);
            assert!(!form.advanced);

            launch.config.open_peers = false;
            let profile = LocalProfile::from_launch(&launch.config, "Private node")?;
            let mut saved = NodeOptions::saved(profile)?;
            assert!(!saved.launch()?.config.open_peers);
        }
        Ok(())
    }

    #[test]
    fn public_peer_checkbox_is_only_visible_in_advanced_settings() {
        let ctx = egui::Context::default();
        let mut app = Wallet::new(&ctx, PathBuf::new());
        let theme = Theme::new(false);
        let form = NodeOptions::new(std::path::Path::new("fixture"), "regtest");
        app.node_options = Some(form);

        let frame = |app: &mut Wallet| {
            crate::headless_frame(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1200., 900.))),
                    ..Default::default()
                },
                |ui| {
                    theme.apply(ui);
                    app.operator_windows(&ctx, theme);
                },
            )
        };
        let has_label = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label)
            })
        };
        let _ = frame(&mut app);
        let collapsed = frame(&mut app);
        assert!(has_label(&collapsed, "Create a node"));
        assert!(!has_label(&collapsed, "Allow authenticated public peers"));

        app.node_options.as_mut().unwrap().advanced = true;
        let _ = frame(&mut app);
        let expanded = frame(&mut app);
        assert!(has_label(&expanded, "Allow authenticated public peers"));
    }
}
