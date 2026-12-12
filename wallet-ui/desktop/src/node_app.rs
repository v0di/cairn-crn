#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cairn::{
    Network, RunResult,
    node::{BlockInspection, BlockQuery, LocalStatus, Peer, PublicServices},
    operator::{Launch, RunningNode},
    traffic::{Report as TrafficReport, Sampler},
};
use cairn_wallet_desktop::{bootstrap, operator_shell, style};
use eframe::egui::{self, Ui};
use zeroize::Zeroizing;

#[cfg(any(test, feature = "visual-fixtures"))]
#[path = "node_fixture.rs"]
mod fixture;
mod qr;
#[path = "node_operator_view.rs"]
mod view;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
enum Screen {
    #[default]
    Overview,
    Setup,
    Network,
    Blockchain,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Stopped,
    Starting,
    Running,
    Stopping,
}

struct NodeApp {
    screen: Screen,
    appearance: egui::ThemePreference,
    network: Network,
    directory: String,
    bind: String,
    advertise: String,
    bootstrap: String,
    known_bootstrap: Vec<Peer>,
    password: Zeroizing<String>,
    reveal_password: bool,
    services: PublicServices,
    open_peers: bool,
    nodes: Sessions,
    selected: Option<usize>,
    close_when_stopped: bool,
    copied: Option<Instant>,
    connection_qr: Option<egui::TextureHandle>,
    inspection: Inspection,
    error: String,
}

impl Default for NodeApp {
    fn default() -> Self {
        Self {
            screen: Screen::Overview,
            appearance: egui::ThemePreference::System,
            network: Network::Regtest,
            directory: String::new(),
            bind: "127.0.0.1:0".into(),
            advertise: String::new(),
            bootstrap: String::new(),
            known_bootstrap: Vec::new(),
            password: Zeroizing::new(String::new()),
            reveal_password: false,
            services: PublicServices::default(),
            open_peers: false,
            nodes: Sessions::default(),
            selected: None,
            close_when_stopped: false,
            copied: None,
            connection_qr: None,
            inspection: Inspection::default(),
            error: String::new(),
        }
    }
}

struct Connection {
    listener: SocketAddr,
    peer: Peer,
    started: Instant,
    bootstrap_count: usize,
}

#[derive(Default)]
struct Snapshot {
    connection: Option<Arc<Connection>>,
    status: Option<LocalStatus>,
    bytes: Option<u64>,
    traffic: TrafficReport,
}

#[derive(Default)]
struct Sessions(Vec<NodeSession>);

impl Drop for Sessions {
    fn drop(&mut self) {
        for node in &self.0 {
            node.stop();
        }
    }
}

struct NodeSession {
    config: Launch,
    services: PublicServices,
    job: Option<Job>,
    snapshot: Arc<Snapshot>,
    error: Option<String>,
}

impl NodeSession {
    fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    fn phase(&self) -> Phase {
        match &self.job {
            Some(job) if job.stop.load(Ordering::Relaxed) => Phase::Stopping,
            _ if self.snapshot.connection.is_some() => Phase::Running,
            Some(_) => Phase::Starting,
            None => Phase::Stopped,
        }
    }

    fn poll(&mut self) -> bool {
        let Some(job) = &mut self.job else {
            return false;
        };
        if job.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(thread) = job.thread.take() {
                self.error = thread
                    .join()
                    .unwrap_or_else(|_| Err("Node worker stopped unexpectedly.".into()))
                    .err();
            }
            self.job = None;
            self.snapshot = Arc::default();
            return true;
        }
        if let Ok(view) = job.view.try_lock() {
            self.snapshot = Arc::clone(&view);
        }
        false
    }
}

struct Job {
    stop: Arc<AtomicBool>,
    view: Arc<Mutex<Arc<Snapshot>>>,
    inspect: SyncSender<InspectionRequest>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

type InspectionResult = Result<BlockInspection, String>;

struct InspectionRequest {
    query: BlockQuery,
    result: SyncSender<InspectionResult>,
}

#[derive(Default)]
struct Inspection {
    input: String,
    waiting: Option<Receiver<InspectionResult>>,
    result: Option<InspectionResult>,
    page: usize,
}

impl Inspection {
    fn query(input: &str) -> Result<BlockQuery, &'static str> {
        let input = input.trim();
        if input.len() == 128 {
            let mut id = [0; 64];
            hex::decode_to_slice(input, &mut id).map_err(|_| "Enter a hexadecimal block ID.")?;
            return Ok(BlockQuery::Id(id));
        }
        if input.is_empty() || !input.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("Enter a block height or a complete 128-character block ID.");
        }
        input
            .parse::<u32>()
            .map(BlockQuery::Height)
            .map_err(|_| "Block height is out of range.")
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl NodeApp {
    fn launch_config(&self) -> RunResult<Launch> {
        if self.directory.trim().is_empty() {
            return Err("Choose a node profile folder.".into());
        }
        if self.password.len() < 12 {
            return Err("Enter the node identity password (at least 12 bytes).".into());
        }
        if self.bootstrap.len() > 8192 {
            return Err("Bootstrap addresses must fit within 8 KiB.".into());
        }
        let bootstrap = self
            .bootstrap
            .split_whitespace()
            .map(|input| {
                bootstrap::candidate(self.network, input, &self.known_bootstrap).map_err(|error| {
                    if error.to_string() == "connection-identity-network" {
                        "A bootstrap node belongs to a different network.".into()
                    } else {
                        error
                    }
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if bootstrap.len() > 16 {
            return Err("Add up to 16 bootstrap nodes.".into());
        }
        Ok(Launch {
            network: self.network,
            directory: PathBuf::from(&self.directory),
            bind: self
                .bind
                .trim()
                .parse()
                .map_err(|_| "Enter a valid listen IP address and port.")?,
            advertise: if self.advertise.trim().is_empty() {
                None
            } else {
                Some(
                    self.advertise
                        .trim()
                        .parse()
                        .map_err(|_| "Enter a valid advertised IP address and port.")?,
                )
            },
            bootstrap,
            wallet_ids: Default::default(),
            open_peers: self.open_peers,
        })
    }

    fn start(&mut self, create: bool) -> RunResult<()> {
        if self.close_when_stopped {
            return Err("Wait for the application to finish shutting down.".into());
        }
        let mut config = self.launch_config()?;
        let absolute = std::path::absolute(&config.directory)?;
        let canonical = absolute.canonicalize();
        config.directory = canonical.unwrap_or(absolute);
        let existing = self.nodes.0.iter().position(|node| {
            node.config.directory == config.directory
                || node
                    .config
                    .directory
                    .canonicalize()
                    .is_ok_and(|path| path == config.directory)
        });
        if existing.is_some_and(|index| self.nodes.0[index].job.is_some()) {
            return Err("This profile already has a node session.".into());
        }
        let worker_config = config.clone();
        let bootstrap_count = config.bootstrap.len();
        let password = std::mem::take(&mut self.password);
        self.reveal_password = false;
        let services = self.services;
        let stop = Arc::new(AtomicBool::new(false));
        let view = Arc::new(Mutex::new(Arc::default()));
        let signal = Arc::clone(&stop);
        let state = Arc::clone(&view);
        let (inspect, inspect_requests) = mpsc::sync_channel::<InspectionRequest>(1);
        let thread = thread::Builder::new()
            .name("cairn-node-desktop".into())
            .spawn(move || {
                let run = || -> RunResult<()> {
                    let mut node = RunningNode::start_with_services(
                        worker_config,
                        password.as_bytes(),
                        create,
                        services,
                    )?;
                    drop(password);
                    let archive = node.directory().join("chain.redb");
                    let connection = Arc::new(Connection {
                        listener: node.listen(),
                        peer: node.advertised_peer(),
                        started: Instant::now(),
                        bootstrap_count,
                    });
                    let mut traffic = Sampler::default();
                    while !signal.load(Ordering::Relaxed) && node.running() {
                        let snapshot = Arc::new(Snapshot {
                            connection: Some(Arc::clone(&connection)),
                            status: node.local_status().ok(),
                            bytes: std::fs::metadata(&archive).ok().map(|info| info.len()),
                            traffic: traffic.sample(node.traffic()).clone(),
                        });
                        if let Ok(mut view) = state.lock() {
                            *view = snapshot;
                        }
                        for _ in 0..5 {
                            if signal.load(Ordering::Relaxed) {
                                break;
                            }
                            if let Ok(request) =
                                inspect_requests.recv_timeout(Duration::from_millis(100))
                            {
                                let result = node
                                    .inspect_block(request.query)
                                    .map_err(|error| error.to_string());
                                let _ = request.result.send(result);
                            }
                        }
                    }
                    node.stop()
                };
                run().map_err(|error| error.to_string())
            })?;
        let session = NodeSession {
            config,
            services,
            job: Some(Job {
                stop,
                view,
                inspect,
                thread: Some(thread),
            }),
            snapshot: Arc::default(),
            error: None,
        };
        let index = if let Some(index) = existing {
            self.nodes.0[index] = session;
            index
        } else {
            self.nodes.0.push(session);
            self.nodes.0.len() - 1
        };
        self.select(index);
        self.screen = Screen::Overview;
        Ok(())
    }

    fn selected_node(&self) -> Option<&NodeSession> {
        self.selected.and_then(|index| self.nodes.0.get(index))
    }

    fn select(&mut self, index: usize) {
        self.inspection = Inspection::default();
        self.selected = Some(index);
        self.copied = None;
        self.connection_qr = None;
    }

    fn inspect(&mut self, query: BlockQuery) {
        let (result, waiting) = mpsc::sync_channel(1);
        let request = InspectionRequest { query, result };
        let submitted = self
            .selected_node()
            .filter(|node| node.phase() == Phase::Running)
            .and_then(|node| node.job.as_ref())
            .is_some_and(|job| job.inspect.try_send(request).is_ok());
        self.inspection.page = 0;
        self.inspection.waiting = submitted.then_some(waiting);
        self.inspection.result =
            (!submitted).then(|| Err("The selected node cannot inspect blocks right now.".into()));
    }

    fn prepare_restart(&mut self, index: usize) {
        let node = &self.nodes.0[index];
        self.network = node.config.network;
        self.directory = node.config.directory.to_string_lossy().into_owned();
        self.bind = node.config.bind.to_string();
        self.advertise = node
            .config
            .advertise
            .map_or_else(String::new, |endpoint| endpoint.to_string());
        self.bootstrap = node
            .config
            .bootstrap
            .iter()
            .map(|peer| peer.endpoint.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        self.known_bootstrap.clone_from(&node.config.bootstrap);
        self.open_peers = node.config.open_peers;
        self.services = node.services;
        self.password = Zeroizing::default();
        self.reveal_password = false;
        self.error.clear();
        self.screen = Screen::Setup;
    }

    fn stop(&self) {
        if let Some(node) = self.selected_node() {
            node.stop();
        }
    }

    fn phase(&self) -> Phase {
        self.selected_node()
            .map_or(Phase::Stopped, NodeSession::phase)
    }

    fn collect_worker(&mut self, ctx: &egui::Context) {
        if self.nodes.0.iter().any(|node| node.job.is_some())
            && ctx.input(|input| input.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_when_stopped = true;
            for node in &self.nodes.0 {
                node.stop();
            }
        }
        for (index, node) in self.nodes.0.iter_mut().enumerate() {
            if node.poll() && self.selected == Some(index) {
                self.copied = None;
                self.connection_qr = None;
                self.inspection = Inspection::default();
            }
        }
        if let Some(waiting) = &self.inspection.waiting {
            let result = match waiting.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => {
                    Some(Err("The node stopped before completing the lookup.".into()))
                }
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.inspection.result = Some(result);
                self.inspection.waiting = None;
            }
        }
        if self.nodes.0.iter().any(|node| node.job.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if self.close_when_stopped {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for NodeApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.collect_worker(ui.ctx());
        view::show(self, ui);
    }
}

fn options() -> eframe::NativeOptions {
    let mut options = operator_shell::options();
    options.viewport = options
        .viewport
        .with_inner_size([980.0, 690.0])
        .with_min_inner_size([450.0, 510.0]);
    options
}

fn main() -> eframe::Result<()> {
    #[cfg(feature = "visual-fixtures")]
    if let Some(result) = fixture::run() {
        return result;
    }
    eframe::run_native(
        "CAIRN Node",
        options(),
        Box::new(|cc| {
            style::fonts(&cc.egui_ctx);
            Ok(Box::new(NodeApp::default()))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_lookup_accepts_canonical_input_and_rejects_overflow() {
        assert!(matches!(
            Inspection::query(" 4294967295 "),
            Ok(BlockQuery::Height(u32::MAX))
        ));
        assert!(
            matches!(Inspection::query(&"1f".repeat(64)), Ok(BlockQuery::Id(id)) if id == [31; 64])
        );
        for invalid in [
            "4294967296",
            "-1",
            "+1",
            "1e3",
            "",
            "00:01",
            &"Z".repeat(128),
        ] {
            assert!(Inspection::query(invalid).is_err());
        }
    }

    #[test]
    fn two_profiles_run_and_stop_independently() -> RunResult<()> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("cairn-node-ui-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let result = (|| -> RunResult<()> {
            let mut app = NodeApp::default();
            for (name, network) in [("first", Network::Regtest), ("second", Network::Testnet)] {
                app.directory = dir
                    .join(name)
                    .into_os_string()
                    .into_string()
                    .map_err(|_| "test directory must be Unicode")?;
                app.network = network;
                app.password = Zeroizing::new("isolated test password".into());
                app.start(true)?;
            }
            app.password = Zeroizing::new("isolated test password".into());
            assert!(app.start(true).is_err());
            let poll_until = |app: &mut NodeApp, ready: fn(&[NodeSession]) -> bool| {
                let until = Instant::now() + Duration::from_secs(90);
                loop {
                    for node in &mut app.nodes.0 {
                        node.poll();
                        assert!(node.error.is_none(), "{:?}", node.error);
                    }
                    if ready(&app.nodes.0) {
                        break;
                    }
                    assert!(Instant::now() < until, "node lifecycle timed out");
                    thread::sleep(Duration::from_millis(25));
                }
            };
            poll_until(&mut app, |nodes| {
                nodes.iter().all(|node| node.phase() == Phase::Running)
            });
            let first = app.nodes.0[0]
                .snapshot
                .connection
                .as_ref()
                .unwrap()
                .listener;
            let second = app.nodes.0[1]
                .snapshot
                .connection
                .as_ref()
                .unwrap()
                .listener;
            assert_ne!(first, second);
            app.nodes.0[0].stop();
            poll_until(&mut app, |nodes| nodes[0].phase() == Phase::Stopped);
            assert_eq!(app.nodes.0[1].phase(), Phase::Running);
            app.nodes.0[1].stop();
            poll_until(&mut app, |nodes| nodes[1].phase() == Phase::Stopped);
            Ok(())
        })();
        std::fs::remove_dir_all(dir)?;
        result
    }

    #[test]
    fn setup_defaults_to_a_loopback_listener_with_public_roles_off() {
        let app = NodeApp {
            directory: "regtest".into(),
            password: Zeroizing::new("disposable-password".into()),
            ..Default::default()
        };
        let config = app.launch_config().unwrap();
        assert!(config.bind.ip().is_loopback());
        assert_eq!(config.network, Network::Regtest);
        assert!(!config.open_peers);
        assert!(!app.services.wallet_sync);
        assert!(!app.services.mining);
    }

    #[test]
    fn setup_rejects_cross_network_bootstrap_and_malformed_addresses() {
        let mut app = NodeApp {
            directory: "regtest".into(),
            password: Zeroizing::new("disposable-password".into()),
            bootstrap: cairn::node::invitation(Peer {
                network: Network::Testnet,
                endpoint: "[::1]:49371".parse().unwrap(),
                id: [1; 64],
            }),
            ..Default::default()
        };
        assert!(
            app.launch_config()
                .err()
                .unwrap()
                .to_string()
                .contains("different network")
        );
        app.bootstrap.clear();
        app.bind = "::".into();
        assert!(
            app.launch_config()
                .err()
                .unwrap()
                .to_string()
                .contains("listen IP")
        );
    }

    #[test]
    fn every_destination_fits_window_gutters_in_both_themes() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        for appearance in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            ctx.set_theme(appearance);
            for screen in [
                Screen::Overview,
                Screen::Setup,
                Screen::Network,
                Screen::Blockchain,
                Screen::Settings,
            ] {
                for width in [450., 980.] {
                    let mut app = fixture::example(screen, appearance);
                    let output = cairn_wallet_desktop::headless_frame(
                        &ctx,
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 690.),
                            )),
                            ..Default::default()
                        },
                        |ui| view::show(&mut app, ui),
                    );
                    let mut cards = 0;
                    for shape in output.shapes {
                        if let egui::Shape::Text(text) = &shape.shape
                            && text.galley.job.text == "Running"
                        {
                            assert_eq!(
                                text.galley.rows.len(),
                                1,
                                "running status must fit at {width}"
                            );
                        }
                        if let egui::Shape::Rect(card) = shape.shape
                            && card.corner_radius == egui::CornerRadius::same(style::CARD_RADIUS)
                        {
                            cards += 1;
                            assert!(
                                card.rect.left() >= 21. && card.rect.right() <= width - 21.,
                                "{screen:?}: {:?} overflows the {width} point window",
                                card.rect,
                            );
                        }
                    }
                    assert!(cards >= 2, "{screen:?} did not paint its cards");
                }
            }
        }
    }
}
