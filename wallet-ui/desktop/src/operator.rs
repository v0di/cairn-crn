use super::*;
use cairn_rust::{RunResult, consensus::Network, rpc::Endpoint};
use std::{
    io::{BufRead, BufReader, Read},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket},
    path::Path,
    process::{Command as Process, Stdio},
    sync::{Arc, mpsc},
    thread,
};

pub struct NodeOptions {
    name: String,
    directory: PathBuf,
    bind: String,
    port: String,
    rpc_port: String,
    peers: String,
    allow_local: bool,
    connect_only: bool,
    prune: String,
    disk: String,
    phone: bool,
    phone_bind: String,
    phone_advertise: String,
    advanced: bool,
}

pub struct Launch {
    pub name: String,
    pub directory: PathBuf,
    network: String,
    args: Vec<String>,
    auto_phone: Option<String>,
}

impl NodeOptions {
    pub fn new(root: &Path, network: &str) -> Self {
        let port = Network::named(network).expect("supported network").port();
        Self {
            name: "Local node".into(),
            directory: root.join(network).join("node-v2"),
            bind: "127.0.0.1".into(),
            port: port.to_string(),
            rpc_port: "0".into(),
            peers: String::new(),
            allow_local: network == "regtest",
            connect_only: false,
            prune: String::new(),
            disk: String::new(),
            phone: true,
            phone_bind: String::new(),
            phone_advertise: String::new(),
            advanced: false,
        }
    }

    fn launch(&self, network: &str) -> Launch {
        let mut args = vec![
            "--bind".into(),
            self.bind.trim().into(),
            "--port".into(),
            self.port.trim().into(),
            "--rpc-port".into(),
            self.rpc_port.trim().into(),
        ];
        for peer in self.peers.split_whitespace() {
            args.extend(["--peer".into(), peer.into()]);
        }
        for (flag, value) in [
            ("--prune-keep", &self.prune),
            ("--max-disk-mib", &self.disk),
        ] {
            if !value.trim().is_empty() {
                args.extend([flag.into(), value.trim().into()]);
            }
        }
        for (flag, enabled) in [
            ("--allow-local", self.allow_local),
            ("--connect-only", self.connect_only),
        ] {
            if enabled {
                args.push(flag.into());
            }
        }
        let auto_phone = if self.phone && self.phone_bind.trim().is_empty() {
            Some(self.phone_advertise.trim().to_owned())
        } else {
            None
        };
        if self.phone && auto_phone.is_none() {
            let address = self.phone_bind.trim().to_owned();
            let advertised = if self.phone_advertise.trim().is_empty() {
                address.as_str()
            } else {
                self.phone_advertise.trim()
            };
            args.extend([
                "--wallet-bind".into(),
                address.clone(),
                "--wallet-advertise".into(),
                advertised.into(),
            ]);
        }
        Launch {
            name: self.name.trim().into(),
            directory: self.directory.clone(),
            network: network.into(),
            args,
            auto_phone,
        }
    }
}

fn lan_ip() -> Ipv4Addr {
    // This asks the OS which local interface it would use without sending a datagram.
    (|| {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        match socket.local_addr().ok()?.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some(ip),
            _ => None,
        }
    })()
    .unwrap_or(Ipv4Addr::LOCALHOST)
}

impl Launch {
    pub fn run(&self) -> RunResult<()> {
        let cli = std::env::current_exe()?.with_file_name(if cfg!(windows) {
            "cairn-rust.exe"
        } else {
            "cairn-rust"
        });
        self.run_with(&cli)
    }

    fn run_with(&self, cli: &Path) -> RunResult<()> {
        if self.name.is_empty()
            || self.name.chars().count() > 48
            || self.name.chars().any(char::is_control)
            || !self.directory.is_absolute()
        {
            return Err("node-launch-profile".into());
        }
        if !cli.is_file() {
            return Err("node-launch-binary".into());
        }
        let net = Network::named(&self.network)?;
        if let Ok(endpoint) = Endpoint::for_profile(&self.directory, net)
            && endpoint.call("status", json!({})).is_ok()
        {
            return Err("node-already-running".into());
        }
        let mut process = Process::new(cli);
        process
            .args(["node", "start", "--network", &self.network, "--dir"])
            .arg(&self.directory)
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(configured) = &self.auto_phone {
            let ip = lan_ip();
            let preferred = SocketAddrV4::new(ip, 39491);
            let bind = if TcpListener::bind(preferred).is_ok() {
                preferred
            } else {
                SocketAddrV4::new(ip, 0)
            }
            .to_string();
            let address = if configured.is_empty() {
                &bind
            } else {
                configured
            };
            process.args(["--wallet-bind", &bind, "--wallet-advertise", address]);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            process.creation_flags(0x08000000);
        }
        let mut child = process.spawn().map_err(|_| "node-launch-spawn")?;
        let stdout = child.stdout.take().expect("piped child stdout");
        let (ready, start) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut stdout = BufReader::new(stdout);
            let mut first = String::new();
            if (&mut stdout).take(2048).read_line(&mut first).is_ok() {
                let _ = ready.send(serde_json::from_str::<Value>(&first).ok());
            }
            let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        });
        let answer = start.recv_timeout(Duration::from_secs(20));
        let ready = matches!(&answer, Ok(Some(message)) if message["ready"] == true && message["network"] == self.network);
        if !ready {
            if child.try_wait()?.is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
            return Err(if matches!(answer, Err(mpsc::RecvTimeoutError::Timeout)) {
                "node-launch-timeout"
            } else {
                "node-launch-settings"
            }
            .into());
        }
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

pub(super) struct MiningRun {
    pub job: Arc<mining::Job>,
    pub finished: mpsc::Receiver<Result<(), String>>,
    pub count: u32,
}

#[derive(Default)]
pub(super) struct MiningForm {
    address: String,
    count: String,
    engine: mining::Engine,
    candidate: Option<MiningRun>,
}

impl Wallet {
    pub(super) fn reset_operator(&mut self) {
        self.mining_form.address.zeroize();
        self.node_options = None;
        self.operator_dialog = None;
    }

    pub(super) fn mining_did_not_start(&mut self) {
        self.mining_form.candidate = None;
    }

    pub(super) fn poll_mining(&mut self) {
        let Some(run) = &self.mining_form.candidate else {
            return;
        };
        let result = match run.finished.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("mining-worker".into()),
        };
        let completed = run.job.completed();
        let stopped = run.job.stopping();
        self.mining_form.candidate = None;
        self.next_refresh = Instant::now();
        match result {
            Ok(()) if stopped => self.notice(
                format!("Mining stopped · {completed} blocks accepted"),
                false,
            ),
            Ok(()) => self.notice(
                format!("Mining finished · {completed} blocks accepted"),
                false,
            ),
            Err(error) => self.notice(format!("Mining stopped · {}", public_error(&error)), true),
        }
    }

    pub(super) fn operator_controls(&mut self, ui: &mut Ui, t: Theme, local: bool) {
        card(ui, t, 18, |ui| {
            ui.label(heading("Run a node", 19., t.ink));
            ui.horizontal_wrapped(|ui| {
                if action(
                    ui,
                    t,
                    "Launch and configure",
                    Some(Icon::Network),
                    true,
                    vec2(176., 40.),
                )
                .clicked()
                {
                    self.node_options = Some(NodeOptions::new(&self.root, &self.network));
                }
                if local
                    && self.node["state"] == "connected"
                    && action(ui, t, "Stop local node", None, false, vec2(128., 40.)).clicked()
                {
                    self.operator_dialog = Some(OperatorDialog::Stop);
                }
            });
        });
        card(ui, t, 18, |ui| {
            ui.label(heading("Mining", 19., t.ink));
            if let Some(run) = &self.mining_form.candidate {
                ui.label(format!(
                    "{} of {} blocks accepted",
                    run.job.completed(),
                    run.count
                ));
                if action(
                    ui,
                    t,
                    if run.job.stopping() {
                        "Stopping…"
                    } else {
                        "Stop mining"
                    },
                    None,
                    false,
                    vec2(115., 40.),
                )
                .clicked()
                {
                    run.job.stop();
                }
            } else if local && self.node["state"] == "connected" {
                if action(ui, t, "Configure mining", None, false, vec2(136., 40.)).clicked() {
                    self.mining_form.address.zeroize();
                    self.mining_form.count = "1".into();
                    self.operator_dialog = Some(OperatorDialog::Mine);
                }
            } else {
                ui.label(RichText::new("Connect a running local node to mine.").color(t.quiet));
            }
        });
    }

    pub(super) fn operator_windows(&mut self, ctx: &egui::Context, t: Theme) {
        if let Some(form) = self.node_options.as_mut() {
            let starting = self.busy == Some("start-local-node");
            let mut launch = None;
            let window = style::dialog(ctx, t, "launch-local-node", 490., |ui| {
                ui.label(heading(
                    format!("Launch a {} node", network_name(&self.network)),
                    21.,
                    t.ink,
                ));
                ui.add_enabled_ui(!starting, |ui| {
                    Self::edit(ui, t, "Node name", "Local node", &mut form.name, false);
                    ui.label(
                        RichText::new(form.directory.to_string_lossy())
                            .color(t.quiet)
                            .small(),
                    );
                    if action(ui, t, "Choose data folder", None, false, vec2(150., 36.)).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        form.directory = path;
                    }
                    style::toggle(ui, t, &mut form.phone, "Enable phone pairing");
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
                            "Local API port",
                            "0 for an automatic port",
                            &mut form.rpc_port,
                            false,
                        );
                        Self::edit(
                            ui,
                            t,
                            "Bootstrap peers",
                            "host:port separated by spaces",
                            &mut form.peers,
                            true,
                        );
                        style::toggle(ui, t, &mut form.allow_local, "Allow local peers");
                        style::toggle(
                            ui,
                            t,
                            &mut form.connect_only,
                            "Connect only to listed peers",
                        );
                        Self::edit(
                            ui,
                            t,
                            "Pruning retention (blocks)",
                            "Blank keeps all blocks",
                            &mut form.prune,
                            false,
                        );
                        Self::edit(
                            ui,
                            t,
                            "Disk limit (MiB)",
                            "Blank uses 8192 MiB",
                            &mut form.disk,
                            false,
                        );
                        if form.phone {
                            Self::edit(
                                ui,
                                t,
                                "Phone listener",
                                "Blank selects a local IP and prefers port 39491",
                                &mut form.phone_bind,
                                false,
                            );
                            Self::edit(
                                ui,
                                t,
                                "Phone endpoint",
                                "Blank uses the listener address",
                                &mut form.phone_advertise,
                                false,
                            );
                        }
                    }
                });
                if ui
                    .add_enabled_ui(!starting && self.busy.is_none(), |ui| {
                        action(
                            ui,
                            t,
                            if starting {
                                "Starting node…"
                            } else {
                                "Start node"
                            },
                            None,
                            true,
                            vec2(140., 42.),
                        )
                    })
                    .inner
                    .clicked()
                {
                    launch = Some(form.launch(&self.network));
                }
                action(ui, t, "Cancel", None, false, vec2(94., 36.)).clicked()
            });
            if let Some(job) = launch {
                self.send("start-local-node", Command::StartNode(Box::new(job)));
            }
            if !starting && (window.inner || window.should_close()) {
                self.node_options = None;
            }
            return;
        }
        let Some(dialog) = self.operator_dialog else {
            return;
        };
        let mut submitted = false;
        let window = style::dialog(ctx, t, "node-action", 405., |ui| {
            if dialog == OperatorDialog::Stop {
                ui.label(heading("Stop local node?", 21., t.ink));
                ui.label("This stops the selected node and disconnects its paired phones.");
            } else {
                ui.label(heading(
                    format!("Mine on {}", network_name(&self.network)),
                    21.,
                    t.ink,
                ));
                ui.horizontal(|ui| {
                    for engine in [mining::Engine::Cpu, mining::Engine::Gpu] {
                        if action(
                            ui,
                            t,
                            engine.label(),
                            None,
                            self.mining_form.engine == engine,
                            vec2(90., 36.),
                        )
                        .clicked()
                        {
                            self.mining_form.engine = engine;
                        }
                    }
                });
                Self::edit(
                    ui,
                    t,
                    "Reward address",
                    "Paste a CRN address for this network",
                    &mut self.mining_form.address,
                    true,
                );
                if !self.locked()
                    && !str_field(&self.profile, "address").is_empty()
                    && action(ui, t, "Use wallet address", None, false, vec2(134., 36.)).clicked()
                {
                    self.mining_form.address = str_field(&self.profile, "address").into();
                }
                Self::edit(
                    ui,
                    t,
                    "Blocks per job",
                    "1 to 100",
                    &mut self.mining_form.count,
                    false,
                );
            }
            submitted = ui
                .add_enabled_ui(self.busy.is_none(), |ui| {
                    action(
                        ui,
                        t,
                        if dialog == OperatorDialog::Stop {
                            "Stop node"
                        } else {
                            "Start mining"
                        },
                        None,
                        true,
                        vec2(140., 42.),
                    )
                })
                .inner
                .clicked();
            action(ui, t, "Cancel", None, false, vec2(94., 36.)).clicked()
        });
        if window.inner || window.should_close() {
            self.operator_dialog = None;
        }
        if !submitted {
            return;
        }
        if dialog == OperatorDialog::Stop {
            if let Some(run) = &self.mining_form.candidate {
                run.job.stop();
            }
            self.send("shutdown-local-node", Command::StopNode);
        } else {
            let Ok(count) = self.mining_form.count.trim().parse::<u32>() else {
                self.notice("Enter a block count between 1 and 100.".into(), true);
                return;
            };
            if !(1..=mining::MAX_BLOCKS).contains(&count) {
                self.notice("Enter a block count between 1 and 100.".into(), true);
                return;
            }
            let job = Arc::new(mining::Job::default());
            let (out, finished) = mpsc::sync_channel(1);
            self.send(
                "start-mining",
                Command::Mine(
                    job.clone(),
                    self.mining_form.address.trim().into(),
                    count,
                    self.mining_form.engine,
                    out,
                ),
            );
            self.mining_form.candidate = Some(MiningRun {
                job,
                finished,
                count,
            });
        }
        self.operator_dialog = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OperatorDialog {
    Stop,
    Mine,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the packaged CLI and isolated loopback access"]
    fn starts_configured_node_pairs_mines_and_stops() -> RunResult<()> {
        let cli = std::env::var_os("CAIRN_TEST_BIN").ok_or("CAIRN_TEST_BIN is required")?;
        let root = std::env::temp_dir().join(format!(
            "cairn-operator-{}",
            hex::encode(cairn_rust::wallet::random::<12>()?)
        ));
        let net = Network::named("regtest")?;
        let mut config = NodeOptions::new(&root, "regtest");
        config.port = "0".into();
        config.phone_bind = "127.0.0.1:0".into();
        let launch = config.launch("regtest");
        launch.run_with(Path::new(&cli))?;
        let endpoint = Endpoint::for_profile(&launch.directory, net)?;
        let result = (|| -> RunResult<()> {
            let invite = endpoint.call("phone-invite", json!({}))?;
            let code = str_field(&invite, "invitation");
            let image = qr::encode(code)?;
            assert!(image.size[0] > 24);
            let phone = cairn_rust::phone::PhoneClient::pair(code, net)?;
            assert_eq!(phone.call("status", json!({}))?["height"], 0);
            let address = cairn_rust::wallet::address(net, [42; 32])?;
            let job = mining::Job::default();
            job.run(&endpoint, net, &address, 2, mining::Engine::Cpu)?;
            assert_eq!(job.completed(), 2);
            assert_eq!(phone.call("status", json!({}))?["height"], 2);
            Ok(())
        })();
        let shutdown = endpoint.call("shutdown", json!({}));
        result?;
        shutdown?;
        Ok(())
    }
}
