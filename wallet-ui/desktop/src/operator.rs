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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeOptions {
    network: String,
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
    phone_bind: String,
    phone_advertise: String,
    advanced: bool,
    #[serde(default)]
    pub last_ports: Option<LaunchPorts>,
    #[serde(skip)]
    existing: bool,
}

pub struct Launch {
    pub name: String,
    pub directory: PathBuf,
    pub network: String,
    args: Vec<String>,
    auto_phone: Option<String>,
    settings: NodeOptions,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchPorts {
    peer: u16,
    phone: u16,
}

impl NodeOptions {
    pub fn new(root: &Path, network: &str) -> Self {
        Self {
            network: network.into(),
            name: "Local node".into(),
            directory: root
                .join(
                    Network::named(network)
                        .expect("supported network")
                        .storage_name(),
                )
                .join("node-v2"),
            bind: "127.0.0.1".into(),
            port: "0".into(),
            rpc_port: "0".into(),
            peers: String::new(),
            allow_local: network == "regtest",
            connect_only: false,
            prune: String::new(),
            disk: String::new(),
            phone_bind: String::new(),
            phone_advertise: String::new(),
            advanced: false,
            last_ports: None,
            existing: false,
        }
    }

    const SETTINGS: &str = "cairn-desktop-node-v1.json";

    pub fn saved(name: &str, directory: PathBuf, network: &str) -> RunResult<Self> {
        let file = directory.join(Self::SETTINGS);
        let mut options = if file.try_exists()? {
            let data = cairn_rust::rpc::bounded(&file, 64 * 1024)?;
            let stored: Self = serde_json::from_slice(&data)?;
            if stored.network != network {
                return Err("node-network".into());
            }
            stored
        } else {
            Self::new(&directory, network)
        };
        options.name = name.into();
        options.directory = directory;
        options.existing = true;
        Ok(options)
    }

    pub fn for_restart(mut self) -> Self {
        self.existing = true;
        self
    }

    fn launch(&self) -> Launch {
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
        let auto_phone = if self.phone_bind.trim().is_empty() {
            Some(self.phone_advertise.trim().to_owned())
        } else {
            None
        };
        if auto_phone.is_none() {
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
            network: self.network.clone(),
            args,
            auto_phone,
            settings: self.clone(),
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
    pub fn run(&self) -> RunResult<LaunchPorts> {
        #[cfg(test)]
        if let Some(cli) = std::env::var_os("CAIRN_TEST_BIN") {
            return self.run_with(Path::new(&cli));
        }
        let cli = std::env::current_exe()?.with_file_name(if cfg!(windows) {
            "cairn-rust.exe"
        } else {
            "cairn-rust"
        });
        self.run_with(&cli)
    }

    fn run_with(&self, cli: &Path) -> RunResult<LaunchPorts> {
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
        if !self.settings.existing
            && self.directory.try_exists()?
            && std::fs::read_dir(&self.directory)?.next().is_some()
        {
            return Err("node-folder-not-empty".into());
        }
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
        let ports = answer
            .as_ref()
            .ok()
            .and_then(|message| message.as_ref())
            .filter(|message| message["ready"] == true && message["network"] == self.network)
            .and_then(|message| {
                Some(LaunchPorts {
                    peer: message["port"].as_u64()?.try_into().ok()?,
                    phone: message["walletPort"].as_u64()?.try_into().ok()?,
                })
            })
            .filter(|ports| ports.peer != 0 && ports.phone != 0);
        let Some(ports) = ports else {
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
        };
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(ports)
    }

    pub fn save_settings(&self, ports: LaunchPorts) -> RunResult<()> {
        let mut settings = self.settings.clone();
        settings.last_ports = Some(ports);
        cairn_rust::store::replace_private(
            &self.directory.join(NodeOptions::SETTINGS),
            &serde_json::to_vec(&settings)?,
        )
    }
}

pub(super) struct MiningRun {
    pub job: Arc<mining::Job>,
    pub finished: mpsc::Receiver<Result<(), String>>,
    worker: Option<thread::JoinHandle<()>>,
    started: Instant,
    engine: mining::Engine,
}

impl Drop for MiningRun {
    fn drop(&mut self) {
        self.job.stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Default)]
pub(super) struct MiningForm {
    address: String,
    settings: mining::Settings,
    adapters: Option<Vec<mining::Adapter>>,
    discovery: Option<mpsc::Receiver<Result<Vec<mining::Adapter>, String>>>,
    candidate: Option<MiningRun>,
}

impl Wallet {
    pub(super) fn cancel_mining(&self) {
        if let Some(run) = &self.mining_form.candidate {
            run.job.stop();
        }
    }

    pub(super) fn reset_operator(&mut self) {
        self.mining_form.address.zeroize();
        self.node_options = None;
        self.operator_dialog = None;
    }

    pub(super) fn mining_did_not_start(&mut self) {
        self.mining_form.candidate = None;
    }

    pub(super) fn poll_mining(&mut self) {
        if let Some(incoming) = &self.mining_form.discovery {
            match incoming.try_recv() {
                Ok(Ok(adapters)) => {
                    self.mining_form.adapters = Some(adapters);
                    self.mining_form.discovery = None;
                }
                Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.mining_form.adapters = Some(Vec::new());
                    self.mining_form.discovery = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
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
            Err(error) if error == "mining-stopped" => self.notice(
                format!("Mining stopped · {completed} blocks accepted"),
                false,
            ),
            Err(error) => self.notice(format!("Mining stopped · {}", public_error(&error)), true),
        }
    }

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

    fn mining_controls(&mut self, ui: &mut Ui, t: Theme, available: bool) {
        let running = self.mining_form.candidate.is_some();
        card(ui, t, 14, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            ui.horizontal(|ui| {
                ui.label(heading("Mining settings", 18., t.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(run) = &self.mining_form.candidate {
                        let stopping = run.job.stopping();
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
                            run.job.stop();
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
                style::control_row(ui, |ui| {
                    for (engine, glyph) in [
                        (mining::Engine::Cpu, Icon::Cpu),
                        (mining::Engine::Gpu, Icon::Gpu),
                    ] {
                        if action(
                            ui,
                            t,
                            engine.label(),
                            Some(glyph),
                            self.mining_form.settings.engine == engine,
                            vec2(83., 32.),
                        )
                        .clicked()
                        {
                            self.mining_form.settings.engine = engine;
                            if engine == mining::Engine::Gpu
                                && self.mining_form.adapters.is_none()
                                && self.mining_form.discovery.is_none()
                            {
                                let (out, incoming) = mpsc::sync_channel(1);
                                self.mining_form.discovery = Some(incoming);
                                thread::spawn(move || {
                                    let _ = out.send(
                                        mining::gpu_adapters().map_err(|error| error.to_string()),
                                    );
                                });
                            }
                        }
                    }
                });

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
            let stats = run.job.attempts();
            let rate = stats as f64 / run.started.elapsed().as_secs_f64().max(0.2);
            card(ui, t, 14, |ui| {
                ui.label(heading("Current session", 18., t.ink));
                self.data_row(ui, t, "Average hash rate", &format!("{rate:.0} H/s"), true);
                self.data_row(
                    ui,
                    t,
                    "Blocks accepted",
                    &run.job.completed().to_string(),
                    true,
                );
                self.data_row(ui, t, "Hashes", &stats.to_string(), true);
                self.data_row(
                    ui,
                    t,
                    "Templates checked",
                    &run.job.templates().to_string(),
                    true,
                );
                self.data_row(
                    ui,
                    t,
                    "Unselected solutions",
                    &run.job.stale().to_string(),
                    true,
                );
                self.data_row(
                    ui,
                    t,
                    "Session time",
                    &format!("{} s", run.started.elapsed().as_secs()),
                    true,
                );
            });
        }
    }

    fn mining_hardware(&mut self, ui: &mut Ui, t: Theme) {
        let settings = &mut self.mining_form.settings;
        match settings.engine {
            mining::Engine::Cpu => {
                style::slider(
                    ui,
                    t,
                    "Mining threads",
                    &mut settings.threads,
                    1..=mining::cpu_threads(),
                );
            }
            mining::Engine::Gpu => match &self.mining_form.adapters {
                None => {
                    style::signal(ui, t, "Detecting compute adapters…", t.amber, 13.);
                }
                Some(adapters) if adapters.is_empty() => {
                    style::signal(ui, t, "No compatible GPU found", t.red, 13.);
                }
                Some(adapters) => {
                    let caption = settings
                        .adapter
                        .as_ref()
                        .map_or_else(|| "Automatic".to_owned(), |adapter| adapter.name.clone());
                    ui.label(heading("Compute adapter", 13., t.ink));
                    egui::ComboBox::from_id_salt("mining-adapter")
                        .width((ui.available_width() - 8.).min(290.))
                        .truncate()
                        .selected_text(caption)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(settings.adapter.is_none(), "Automatic")
                                .clicked()
                            {
                                settings.adapter = None;
                            }
                            for (index, adapter) in adapters.iter().enumerate() {
                                if ui
                                    .selectable_label(
                                        settings.adapter.as_ref() == Some(adapter),
                                        format!(
                                            "{} · {} ({})",
                                            index + 1,
                                            adapter.name,
                                            adapter.backend
                                        ),
                                    )
                                    .clicked()
                                {
                                    settings.adapter = Some(adapter.clone());
                                }
                            }
                        });
                }
            },
        }
        style::slider(
            ui,
            t,
            "Hashes per batch",
            &mut settings.batch,
            64..=mining::MAX_BATCH,
        );
        let mut pause = settings.pause.as_millis() as u32;
        if style::slider(ui, t, "Pause between batches (ms)", &mut pause, 0..=250).changed() {
            settings.pause = Duration::from_millis(u64::from(pause));
        }
        let mut age = settings.refresh.as_secs();
        if style::slider(ui, t, "Template refresh (s)", &mut age, 1..=30).changed() {
            settings.refresh = Duration::from_secs(age);
        }
    }

    pub(super) fn mining_banner(&mut self, ui: &mut Ui, t: Theme) {
        let Some(run) = &self.mining_form.candidate else {
            return;
        };
        let elapsed = run.started.elapsed();
        let seconds = elapsed.as_secs();
        let rate = run.job.attempts() as f64 / elapsed.as_secs_f64().max(0.2);
        let stopping = run.job.stopping();
        let state = if stopping {
            "Stopping miner"
        } else if run.job.waiting_for_time() {
            "Waiting for block time"
        } else if run.job.templates() == 0 {
            "Starting miner"
        } else {
            "Mining"
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(!stopping, |ui| {
                    action(ui, t, "Stop", None, false, vec2(54., 31.))
                })
                .inner
                .on_hover_text("Stop mining")
                .clicked()
            {
                run.job.stop();
            }
            style::signal(
                ui,
                t,
                state,
                if stopping || run.job.waiting_for_time() {
                    t.amber
                } else {
                    t.green
                },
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
            let details = format!(
                "{} · {rate:.0} H/s · {} accepted",
                run.engine.label(),
                run.job.completed()
            );
            let tooltip = format!(
                "{} · {} templates · {} stale solutions",
                network_name(&self.network),
                run.job.templates(),
                run.job.stale()
            );
            ui.label(RichText::new(details).color(t.quiet))
                .on_hover_text(tooltip);
        });
    }

    pub(super) fn mining_active(&self) -> bool {
        self.mining_form.candidate.is_some()
    }

    fn start_mining(&mut self) {
        let address = self.mining_form.address.trim().to_owned();
        if cairn_rust::consensus::Network::named(&self.network)
            .and_then(|net| cairn_rust::wallet::decode_address(net, &address))
            .is_err()
        {
            self.fail("mining-reward-address");
            return;
        }
        let settings = self.mining_form.settings.clone();
        let engine = settings.engine;
        let job = Arc::new(mining::Job::default());
        let worker_job = job.clone();
        let (out, finished) = mpsc::sync_channel(1);
        let (endpoint_tx, endpoint_rx) = mpsc::sync_channel::<Endpoint>(1);
        let worker = thread::Builder::new()
            .name("cairn-miner".into())
            .spawn(move || {
                while !worker_job.stopping() {
                    match endpoint_rx.recv_timeout(Duration::from_millis(40)) {
                        Ok(endpoint) => {
                            let net = endpoint.network();
                            let result = cairn_rust::wallet::decode_address(net, &address)
                                .map_err(Into::into)
                                .and_then(|_| {
                                    worker_job.run_with(&endpoint, net, &address, None, &settings)
                                })
                                .map_err(|error| {
                                    cairn_rust::wallet_client::public_error(&error.to_string())
                                        .to_owned()
                                });
                            let _ = out.send(result);
                            return;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                let _ = out.send(Ok(()));
            });
        let Ok(worker) = worker else {
            self.fail("mining-worker");
            return;
        };
        let run = MiningRun {
            job,
            worker: Some(worker),
            finished,
            started: Instant::now(),
            engine,
        };
        self.send("start-mining", Command::MiningEndpoint(endpoint_tx));
        if self.busy == Some("start-mining") {
            self.mining_form.candidate = Some(run);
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
                                if form.allow_local == old.allow_local {
                                    form.allow_local = new.allow_local;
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
                        "host:port separated by spaces",
                        &mut form.peers,
                        true,
                    );
                    style::toggle(ui, t, &mut form.allow_local, "Allow local peers");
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
                        Self::edit(
                            ui,
                            t,
                            "Wallet listener",
                            "Blank selects a local IP and prefers port 39491",
                            &mut form.phone_bind,
                            false,
                        );
                        Self::edit(
                            ui,
                            t,
                            "Advertised wallet endpoint",
                            "Blank uses the listener address",
                            &mut form.phone_advertise,
                            false,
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
                self.send("start-local-node", Command::StartNode(Box::new(job)));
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
            if dialog.network == self.network
                && self.active_node().is_some_and(|row| row["id"] == dialog.id)
                && let Some(run) = &self.mining_form.candidate
            {
                run.job.stop();
            }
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

    #[test]
    fn invalid_reward_address_never_starts_a_mining_job() {
        let ctx = egui::Context::default();
        let mut wallet = Wallet::new(&ctx, PathBuf::new());
        wallet.mining_form.address = "invalid reward address".into();
        wallet.start_mining();
        assert!(!wallet.mining_active());
        assert!(wallet.busy.is_none());
        assert_eq!(wallet.error, "mining-reward-address");
    }

    #[test]
    #[ignore = "requires the packaged CLI and isolated loopback access"]
    fn starts_multiple_nodes_without_switching_the_wallet() -> RunResult<()> {
        use cairn_rust::wallet_client::Workspace;
        let root = std::env::temp_dir().join(format!(
            "cairn-independent-{}",
            hex::encode(cairn_rust::wallet::random::<12>()?)
        ));
        let mut active = Some(Workspace::open(&root, "testnet", true)?);
        let mut profiles = Vec::new();
        let mut peer_ports = std::collections::BTreeSet::new();
        let result = (|| -> RunResult<()> {
            for (index, network) in ["regtest", "mainnet", "regtest"].into_iter().enumerate() {
                let mut config = NodeOptions::new(&root, network);
                config.name = format!("Isolated node {}", index + 1);
                config.directory = root.join(format!("node-{index}"));
                config.phone_bind = "127.0.0.1:0".into();
                let launch = config.launch();
                profiles.push((config.directory.clone(), Network::named(network)?));
                let catalog =
                    model::perform(&root, &mut active, Command::StartNode(Box::new(launch)))?;
                assert_eq!(catalog["walletSetup"]["setupRequired"], true);
                assert_eq!(catalog["walletSetup"]["network"], network);
                assert_eq!(catalog["walletSetup"]["wallets"], json!([]));
                let rows = catalog["nodes"].as_array().ok_or("catalog-missing")?;
                assert_eq!(rows.len(), index + 1);
                assert!(
                    rows.iter()
                        .all(|row| row["state"] == "running" && row["active"] == false)
                );
                assert_eq!(
                    active.as_ref().ok_or("workspace-missing")?.network().name(),
                    "testnet"
                );
                let row = rows
                    .iter()
                    .find(|row| row["name"] == config.name)
                    .ok_or("node-missing")?;
                let detail = model::perform(
                    &root,
                    &mut active,
                    Command::InspectNode(str_field(row, "id").into(), network.into()),
                )?;
                assert_eq!(detail["network"], network);
                assert_eq!(detail["chain"]["height"], 0);
                let peer_port = detail["lastPorts"]["peer"]
                    .as_u64()
                    .ok_or("peer-port-missing")?;
                assert!(peer_ports.insert(peer_port));
                let invitation = model::perform(
                    &root,
                    &mut active,
                    Command::PhoneInfo(str_field(row, "id").into(), network.into()),
                )?;
                let net = Network::named(network)?;
                let expected = detail["lastPorts"]["phone"]
                    .as_u64()
                    .ok_or("wallet-port-missing")?;
                assert_eq!(invitation["address"], format!("127.0.0.1:{expected}"));
                let client = cairn_rust::phone::PhoneClient::connect(
                    str_field(&invitation, "address"),
                    str_field(&invitation, "fingerprint"),
                    net,
                )?;
                assert_eq!(client.call("status", json!({}))?["network"], network);
                assert_eq!(
                    active.as_ref().ok_or("workspace-missing")?.network().name(),
                    "testnet"
                );
            }
            assert!(
                model::perform(
                    &root,
                    &mut active,
                    Command::UseNode("missing".into(), "mainnet".into())
                )
                .is_err()
            );
            let workspace = active.as_ref().ok_or("workspace-missing")?;
            assert_eq!(workspace.network().name(), "testnet");
            let catalog = workspace.node_catalog();
            for network in ["mainnet", "regtest"] {
                let row = catalog["nodes"]
                    .as_array()
                    .ok_or("catalog-missing")?
                    .iter()
                    .find(|row| row["network"] == network)
                    .ok_or("node-missing")?;
                let id = str_field(row, "id");
                let previous = active.as_ref().ok_or("workspace-missing")?.network().id;
                let prompt = model::perform(
                    &root,
                    &mut active,
                    Command::UseNode(id.into(), network.into()),
                )?;
                assert_eq!(prompt["setupRequired"], true);
                assert_eq!(
                    active.as_ref().ok_or("workspace-missing")?.network().id,
                    previous
                );
                let view = model::perform(
                    &root,
                    &mut active,
                    Command::SwitchNetwork(
                        network.into(),
                        Some(id.into()),
                        Some(Box::new(Command::Call(
                            json!({"op":"create-wallet","name":"Disposable node wallet"}),
                            zeroize::Zeroizing::new(b"Disposable operator test password".to_vec()),
                        ))),
                    ),
                )?;
                assert_eq!(view["network"], network);
                assert_eq!(view["hasWallet"], true);
                let nodes = view["savedCatalog"]["nodes"]
                    .as_array()
                    .ok_or("catalog-missing")?;
                assert!(nodes.iter().all(|node| node["state"] == "running"));
                assert_eq!(
                    nodes.iter().filter(|node| node["active"] == true).count(),
                    1
                );
                assert!(nodes.iter().any(|node| node["network"] == network
                    && node["id"] == id
                    && node["active"] == true));
                let label = format!("Renamed {network}");
                let renamed = model::perform(
                    &root,
                    &mut active,
                    Command::RenameNode(id.into(), network.into(), label.clone()),
                )?;
                assert_eq!(renamed["name"], label);
                let catalog = renamed["savedCatalog"]["nodes"]
                    .as_array()
                    .ok_or("catalog-missing")?;
                assert!(catalog.iter().all(|node| node["state"] == "running"));
                assert!(catalog.iter().any(|node| node["network"] == network
                    && node["id"] == id
                    && node["name"] == label
                    && node["active"] == true));
            }
            Ok(())
        })();
        let shutdowns = profiles
            .iter()
            .map(|(path, net)| cairn_rust::rpc::stop_profile(path, *net))
            .collect::<Vec<_>>();
        result?;
        for stopped in shutdowns {
            drop(stopped?);
        }
        Ok(())
    }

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
        let launch = config.launch();
        let ports = launch.run_with(Path::new(&cli))?;
        let endpoint = Endpoint::for_profile(&launch.directory, net)?;
        let mut expected_height = 2;
        let result = (|| -> RunResult<()> {
            launch.save_settings(ports)?;
            let saved = NodeOptions::saved(&launch.name, launch.directory.clone(), "regtest")?;
            assert!(saved.existing);
            assert_eq!(saved.port, "0");
            assert!(saved.launch().args.iter().any(|arg| arg == "--wallet-bind"));
            let info = endpoint.call("phone-info", json!({}))?;
            let phone = cairn_rust::phone::PhoneClient::connect(
                str_field(&info, "address"),
                str_field(&info, "fingerprint"),
                net,
            )?;
            assert_eq!(phone.call("status", json!({}))?["height"], 0);
            let address = cairn_rust::wallet::address(net, [42; 32])?;
            let job = mining::Job::default();
            job.run(&endpoint, net, &address, 2, mining::Engine::Cpu)?;
            assert_eq!(job.completed(), 2);
            assert!(job.attempts() >= 2);
            assert_eq!(phone.call("status", json!({}))?["height"], 2);
            let continuous = Arc::new(mining::Job::default());
            let read_until = Instant::now() + Duration::from_secs(20);
            thread::scope(|scope| -> RunResult<()> {
                let mine = scope.spawn(|| {
                    continuous.run_with(
                        &endpoint,
                        net,
                        &address,
                        None,
                        &mining::Settings {
                            threads: mining::cpu_threads().min(2),
                            batch: 256,
                            pause: Duration::from_millis(4),
                            ..mining::Settings::default()
                        },
                    )
                });
                let observers: Vec<_> = (0..4)
                    .map(|_| {
                        scope.spawn(|| {
                            let mut work = 0;
                            while continuous.completed() < 3 && Instant::now() < read_until {
                                let next = continuous.attempts();
                                assert!(next >= work);
                                work = next;
                                thread::sleep(Duration::from_millis(1));
                            }
                            let completed = continuous.completed();
                            continuous.stop();
                            completed
                        })
                    })
                    .collect();
                let observed = observers
                    .into_iter()
                    .all(|reader| reader.join().unwrap() >= 3);
                mine.join().unwrap()?;
                assert!(
                    observed,
                    "continuous session should exceed the prior bounded run"
                );
                assert_eq!(
                    endpoint.call("status", json!({}))?["height"],
                    2 + continuous.completed()
                );
                Ok(())
            })?;
            expected_height += continuous.completed();
            let mut workspace = cairn_rust::wallet_client::Workspace::open(&root, "regtest", true)?;
            let view = workspace.attach_local("Regtest lifecycle", &launch.directory)?;
            let id = view["nodes"][0]["id"].as_str().ok_or("node-selection")?;
            assert_eq!(workspace.saved_local_states()[id], "running");
            workspace.stop_local_node(id)?;
            assert_eq!(workspace.saved_local_states()[id], "stopped");
            saved.launch().run_with(Path::new(&cli))?;
            assert_eq!(workspace.saved_local_states()[id], "running");
            let result = workspace.execute(json!({"op":"remove-node","id":id}), &[])?;
            assert_eq!(result["nodes"], json!([]));
            Ok(())
        })();
        let shutdown = cairn_rust::rpc::stop_profile(&launch.directory, net);
        result?;
        drop(shutdown?);
        let store = cairn_rust::store::Store::open(
            &launch.directory,
            net,
            None,
            cairn_rust::store::DEFAULT_DISK,
        )?;
        assert_eq!(store.status()?["height"], expected_height);
        Ok(())
    }
}
