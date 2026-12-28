#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cairn::{
    Digest, Network, RunResult, address_connection, crypto,
    miner::{self, Event},
    miner_profiles::{self, Profiles},
    node::{Client, Peer},
    pow,
    service_discovery::{DEFAULT_DISCOVERY, MAX_CONNECTIONS},
    traffic::{Sampler, Traffic},
    transport::Service,
};
use cairn_wallet_desktop::{operator_shell, style};
use eframe::egui::{self, Ui};

#[cfg(feature = "visual-fixtures")]
#[path = "miner_fixture.rs"]
mod fixture;
#[path = "miner_view.rs"]
mod view;

const MAX_RATES: usize = 72;
const MAX_ACTIVITY: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Screen {
    #[default]
    Overview,
    Mining,
    Connections,
    Activity,
    Settings,
}

struct MinerApp {
    state_root: Option<PathBuf>,
    screen: Screen,
    network: Network,
    endpoints: Vec<Peer>,
    node_input: String,
    node_connect: Option<Receiver<Result<EndpointReview, String>>>,
    node_trust: Option<(Peer, Option<Digest>)>,
    node_saved_on: Option<Network>,
    reward: String,
    cpu_capacity: u16,
    workers: u16,
    memory_mib: u32,
    discover: bool,
    appearance: egui::ThemePreference,
    tests: Vec<NodeTest>,
    notice: style::Notice,
    last_warning: Option<&'static str>,
    job: Option<Job>,
    last_session: Snapshot,
    close_when_stopped: bool,
    error: String,
}

impl Default for MinerApp {
    fn default() -> Self {
        Self {
            state_root: None,
            screen: Screen::Overview,
            network: Network::Regtest,
            endpoints: Vec::new(),
            node_input: String::new(),
            node_connect: None,
            node_trust: None,
            node_saved_on: None,
            reward: String::new(),
            cpu_capacity: thread::available_parallelism()
                .map_or(1, usize::from)
                .min(64) as u16,
            workers: 1,
            memory_mib: pow::MEMORY_KIB / 1024,
            discover: DEFAULT_DISCOVERY,
            appearance: egui::ThemePreference::System,
            tests: Vec::new(),
            notice: style::Notice::default(),
            last_warning: None,
            job: None,
            last_session: Snapshot::default(),
            close_when_stopped: false,
            error: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Checking,
    Hashing,
    Waiting,
}

#[derive(Clone)]
enum ActivityKind {
    Accepted { height: u32, id: Digest },
    Paused(String),
}

#[derive(Clone)]
struct Activity {
    at: u64,
    kind: ActivityKind,
}

#[derive(Clone, Default)]
struct Snapshot {
    stage: Stage,
    checking_since: Option<Duration>,
    check: Option<ChainCheck>,
    accepted: u64,
    hashes: u64,
    hashing_time: Duration,
    samples: VecDeque<f64>,
    height: Option<u32>,
    peers: usize,
    template: Option<Arc<miner::TemplateDetails>>,
    workers: Arc<Vec<pow::WorkerBatch>>,
    submission: Option<(Digest, u64, bool)>,
    elapsed: Duration,
    note: String,
    checkpoint_warning: Option<&'static str>,
    activity: VecDeque<Activity>,
}

#[derive(Clone, Copy)]
enum ChainCheck {
    Headers {
        verified: u32,
        reported: Option<u32>,
        node: usize,
        nodes: usize,
    },
    Template {
        verified: u32,
    },
}

impl Snapshot {
    fn record(&mut self, event: Event, elapsed: Duration) {
        self.elapsed = elapsed;
        match event {
            Event::Connecting => {
                self.checking_since = Some(elapsed);
                self.check = None;
                if self.stage == Stage::Idle {
                    self.stage = Stage::Checking;
                }
            }
            Event::Checking {
                verified_height,
                reported_height,
                node,
                nodes,
            } => {
                self.check = Some(ChainCheck::Headers {
                    verified: verified_height,
                    reported: reported_height,
                    node,
                    nodes,
                });
                if self.stage != Stage::Hashing {
                    self.stage = Stage::Checking;
                }
            }
            Event::RequestingTemplate { verified_height } => {
                self.check = Some(ChainCheck::Template {
                    verified: verified_height,
                });
                if self.stage != Stage::Hashing {
                    self.stage = Stage::Checking;
                }
            }
            Event::CheckpointWarning(message) => self.checkpoint_warning = Some(message),
            Event::CheckpointRecovered => self.checkpoint_warning = None,
            Event::Template(details) => self.template = Some(Arc::from(details)),
            Event::Hashing { height, peers } => {
                self.stage = Stage::Hashing;
                self.checking_since = None;
                self.check = None;
                self.height = Some(height);
                self.peers = peers;
                self.note.clear();
            }
            Event::Batch { attempts, elapsed } => {
                self.hashes = self.hashes.saturating_add(attempts);
                self.hashing_time += elapsed;
                let rate = attempts as f64 / elapsed.as_secs_f64().max(f64::EPSILON);
                if self.samples.len() == MAX_RATES {
                    self.samples.pop_front();
                }
                self.samples.push_back(rate);
            }
            Event::Workers(workers) => self.workers = Arc::new(workers),
            Event::Submitting { id, nonce } => self.submission = Some((id, nonce, false)),
            Event::Accepted { height, id } => {
                if let Some((submitted, _, accepted)) = &mut self.submission
                    && *submitted == id
                {
                    *accepted = true;
                }
                self.accepted = self.accepted.saturating_add(1);
                self.push_activity(ActivityKind::Accepted { height, id });
            }
            Event::Waiting(error) => {
                self.stage = Stage::Waiting;
                self.checking_since = None;
                self.check = None;
                self.peers = 0;
                if !matches!(
                    self.activity.front().map(|item| &item.kind),
                    Some(ActivityKind::Paused(last)) if last == &error
                ) {
                    self.push_activity(ActivityKind::Paused(error.clone()));
                }
                self.note = error;
            }
        }
    }

    fn displayed_stage(&self) -> Stage {
        if self.stage == Stage::Hashing
            && self
                .checking_since
                .is_some_and(|since| self.elapsed.saturating_sub(since) >= Duration::from_secs(1))
        {
            Stage::Checking
        } else {
            self.stage
        }
    }

    fn push_activity(&mut self, kind: ActivityKind) {
        if self.activity.len() == MAX_ACTIVITY {
            self.activity.pop_back();
        }
        self.activity.push_front(Activity {
            at: cairn::now(),
            kind,
        });
    }

    fn average(&self) -> Option<f64> {
        (!self.hashing_time.is_zero()).then(|| self.hashes as f64 / self.hashing_time.as_secs_f64())
    }
}

struct NodeTest {
    peer: Peer,
    result: Receiver<String>,
}

enum EndpointReview {
    Connected(Peer),
    Confirm {
        peer: Peer,
        previous: Option<Digest>,
    },
}

struct Job {
    stop: Arc<AtomicBool>,
    snapshot: Arc<Mutex<Snapshot>>,
    started: Instant,
    thread: JoinHandle<Result<(), String>>,
    traffic: Traffic,
    rates: Sampler,
}

impl MinerApp {
    fn open(state_root: RunResult<PathBuf>) -> Self {
        let mut app = Self::default();
        match state_root {
            Ok(root) => {
                match Profiles::new(&root).settings() {
                    Ok((network, endpoints, discover)) => {
                        app.network = network;
                        app.endpoints = endpoints;
                        app.discover = discover;
                    }
                    Err(_) => app.error = "Could not read saved mining connections.".into(),
                }
                app.state_root = Some(root);
            }
            Err(_) => app.error = "Mining settings storage is unavailable.".into(),
        }
        app
    }

    fn select_network(&mut self, network: Network) -> RunResult<()> {
        if let Some(root) = &self.state_root {
            self.endpoints = Profiles::new(root).select_network(network)?;
        }
        self.network = network;
        self.last_session = Snapshot::default();
        self.node_input.clear();
        self.node_trust = None;
        self.node_connect = None;
        self.node_saved_on = None;
        Ok(())
    }

    fn remove_node(&mut self, peer: Peer) -> RunResult<()> {
        if let Some(root) = &self.state_root {
            self.endpoints = Profiles::new(root).remove(peer)?;
        } else {
            self.endpoints.retain(|item| *item != peer);
        }
        Ok(())
    }

    fn add_node(&mut self, peer: Peer) -> RunResult<()> {
        if let Some(root) = &self.state_root {
            self.endpoints = Profiles::new(root).add(peer)?;
        } else {
            miner_profiles::validate_add(&self.endpoints, peer)?;
            self.endpoints.push(peer);
        }
        self.node_input.clear();
        self.node_saved_on = (peer.network != self.network).then_some(peer.network);
        Ok(())
    }

    fn set_discovery(&mut self, enabled: bool) -> RunResult<()> {
        if let Some(root) = &self.state_root {
            Profiles::new(root).set_discovery(enabled)?;
        }
        self.discover = enabled;
        Ok(())
    }

    fn connect_node(&mut self, ctx: &egui::Context, confirm: bool) -> RunResult<()> {
        if self.node_connect.is_some() || self.job.is_some() {
            return Ok(());
        }
        let requested =
            address_connection::target(self.network, &self.node_input).or_else(|error| {
                if self.discover
                    && self.network == Network::Regtest
                    && !self.node_input.starts_with("cairn:")
                {
                    address_connection::target(Network::Testnet, &self.node_input)
                } else {
                    Err(error)
                }
            })?;
        let detect_network = self.discover;
        if self
            .endpoints
            .iter()
            .any(|p| p.network == requested.network && p.endpoint == requested.endpoint)
        {
            return Err("Remove the existing entry before adding this address again.".into());
        }
        let reviewed = self.node_trust.take();
        self.node_saved_on = None;
        let (send, receive) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("cairn-miner-connect".into())
            .spawn(move || {
                let connect = || -> RunResult<EndpointReview> {
                    let book = address_connection::user_book()?;
                    if confirm {
                        let (peer, previous) = reviewed
                            .filter(|(peer, _)| peer.endpoint == requested.endpoint)
                            .ok_or("node-trust-review-expired")?;
                        Client::connect_public(peer, Service::Mining)?.status()?;
                        book.remember(peer, previous)?;
                        return Ok(EndpointReview::Connected(peer));
                    }
                    let previous = book.pin(requested.network, requested.endpoint)?;
                    match book
                        .resolve_public(requested, Service::Mining, false)
                        .and_then(|peer| {
                            Client::connect_public(peer, Service::Mining)?.status()?;
                            Ok(peer)
                        }) {
                        Ok(peer) => Ok(EndpointReview::Connected(peer)),
                        Err(error)
                            if matches!(
                                error.to_string().as_str(),
                                "connection-first-use-confirmation-required"
                                    | "connection-server-pin"
                            ) || (detect_network
                                && error.to_string() == "connection-network") =>
                        {
                            let peer = if detect_network && requested.id == [0; 64] {
                                miner::probe_endpoint(requested.network, requested.endpoint)?
                            } else {
                                Client::probe_public(
                                    requested.network,
                                    requested.endpoint,
                                    Service::Mining,
                                )?
                            };
                            let previous = if peer.network == requested.network {
                                previous
                            } else {
                                book.pin(peer.network, peer.endpoint)?
                            };
                            Ok(EndpointReview::Confirm { peer, previous })
                        }
                        Err(error) => Err(error),
                    }
                };
                let _ = send.send(connect().map_err(|error| error.to_string()));
                ctx.request_repaint();
            })?;
        self.node_connect = Some(receive);
        Ok(())
    }

    fn test_node(&mut self, peer: Peer, ctx: &egui::Context) -> RunResult<()> {
        if self.tests.iter().any(|test| test.peer == peer) || self.tests.len() >= MAX_CONNECTIONS {
            return Ok(());
        }
        let (result, receive) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("cairn-mining-connection-test".into())
            .spawn(move || {
                let status = Client::connect_public(peer, Service::Mining)
                    .and_then(|mut client| client.status());
                let message = match status {
                    Ok(status) => format!("Mining service reachable · height {}", status.height),
                    Err(error) => format!("Connection test failed · {error}"),
                };
                let _ = result.send(message);
                ctx.request_repaint();
            })?;
        self.tests.push(NodeTest {
            peer,
            result: receive,
        });
        Ok(())
    }

    fn start(&mut self) -> RunResult<()> {
        let network = self.network;
        let reward = crypto::decode_address(network, self.reward.trim())
            .map_err(|_| "Enter a valid CAIRN reward address for the selected network.")?;
        let endpoints: Vec<_> = self
            .endpoints
            .iter()
            .copied()
            .filter(|peer| peer.network == network)
            .collect();
        if endpoints.is_empty() {
            return Err("Add a mining node on the selected network.".into());
        }
        let workers = self.workers;
        let memory_kib = self.memory_mib * 1024;
        if workers == 0
            || workers > self.cpu_capacity
            || u32::from(workers) * pow::MEMORY_KIB > memory_kib
        {
            return Err("Increase the memory limit or use fewer CPU workers.".into());
        }
        let discover = self.discover;
        let traffic = Traffic::default();
        let meter = traffic.clone();
        let mut rates = Sampler::default();
        rates.sample(&traffic);
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let snapshot = Arc::new(Mutex::new(Snapshot {
            stage: Stage::Checking,
            ..Snapshot::default()
        }));
        let signal = Arc::clone(&stop);
        let worker_state = Arc::clone(&snapshot);
        let root = self.state_root.clone();
        let thread = thread::Builder::new()
            .name("cairn-miner-desktop".into())
            .spawn(move || {
                let config = miner::Config {
                    network,
                    endpoints: &endpoints,
                    discover,
                    reward,
                    workers,
                    memory_kib,
                };
                let report = |event| {
                    if let Ok(mut state) = worker_state.lock() {
                        state.record(event, started.elapsed());
                    } else {
                        signal.store(true, Ordering::Relaxed);
                    }
                    !signal.load(Ordering::Relaxed)
                };
                match root {
                    Some(root) => miner::mine_cached(config, &signal, report, &root, Some(&meter)),
                    None => miner::mine_metered(config, &signal, report, &meter),
                }
                .map_err(|error| error.to_string())
            })?;
        self.last_session = Snapshot::default();
        self.job = Some(Job {
            stop,
            snapshot,
            started,
            thread,
            traffic,
            rates,
        });
        self.screen = Screen::Overview;
        Ok(())
    }

    fn update_jobs(&mut self, ctx: &egui::Context) {
        if let Some(receiver) = &self.node_connect {
            match receiver.try_recv() {
                Ok(result) => {
                    self.node_connect = None;
                    self.error = match result {
                        Ok(EndpointReview::Connected(peer)) => self
                            .add_node(peer)
                            .err()
                            .map_or_else(String::new, |error| error.to_string()),
                        Ok(EndpointReview::Confirm { peer, previous }) => {
                            self.node_trust = Some((peer, previous));
                            String::new()
                        }
                        Err(error) => error,
                    };
                }
                Err(TryRecvError::Disconnected) => {
                    self.node_connect = None;
                    self.error = "Node connection worker stopped.".into();
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        self.tests.retain(|test| match test.result.try_recv() {
            Ok(message) => {
                if self.endpoints.contains(&test.peer) {
                    let theme = style::Theme::new(ctx.theme() == egui::Theme::Dark);
                    let color = if message.starts_with("Mining service reachable") {
                        theme.green
                    } else {
                        theme.red
                    };
                    self.notice
                        .set(format!("{} · {message}", test.peer.endpoint), color);
                }
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
        if ctx.input(|input| input.viewport().close_requested())
            && let Some(job) = &self.job
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_when_stopped = true;
            job.stop.store(true, Ordering::Relaxed);
        }
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.thread.is_finished())
            && let Some(job) = self.job.take()
        {
            self.error = job
                .thread
                .join()
                .unwrap_or_else(|_| Err("Mining worker stopped unexpectedly.".into()))
                .err()
                .unwrap_or_default();
            if let Ok(mut final_snapshot) = job.snapshot.lock() {
                final_snapshot.stage = Stage::Idle;
                final_snapshot.elapsed = job.started.elapsed();
                final_snapshot.peers = 0;
                self.last_session = std::mem::take(&mut *final_snapshot);
            }
            if self.close_when_stopped {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn snapshot(&mut self) -> Snapshot {
        if let Some(job) = &self.job {
            if let Ok(value) = job.snapshot.try_lock() {
                self.last_session.clone_from(&value);
            }
            self.last_session.elapsed = job.started.elapsed();
        }
        self.last_session.clone()
    }
}

impl eframe::App for MinerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.update_jobs(&ctx);
        if self.job.is_some() || self.node_connect.is_some() || !self.tests.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        view::show(self, ui);
    }
}

impl Drop for MinerApp {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.stop.store(true, Ordering::Relaxed);
            let _ = job.thread.join();
        }
    }
}

fn main() -> eframe::Result<()> {
    #[cfg(feature = "visual-fixtures")]
    if let Some(result) = fixture::run() {
        return result;
    }
    let mut options = operator_shell::options(include_bytes!("../assets/cairn-miner.png"));
    options.viewport = options
        .viewport
        .with_inner_size([980.0, 690.0])
        .with_min_inner_size([450.0, 510.0]);
    eframe::run_native(
        "CAIRN Miner",
        options,
        Box::new(|cc| {
            style::fonts(&cc.egui_ctx);
            Ok(Box::new(MinerApp::open(miner::user_state_root())))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_miner_restores_the_network_and_saved_nodes_without_dialing() -> RunResult<()> {
        let directory = std::env::temp_dir().join(format!(
            "cairn-miner-desktop-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let checked = (|| -> RunResult<()> {
            let peer = Peer {
                network: Network::Testnet,
                endpoint: "127.0.0.1:59701".parse()?,
                id: [7; 64],
            };
            let mut app = MinerApp::open(Ok(directory.clone()));
            app.select_network(peer.network)?;
            app.add_node(peer)?;
            drop(app);
            let mut reopened = MinerApp::open(Ok(directory.clone()));
            assert_eq!(reopened.network, peer.network);
            assert_eq!(reopened.endpoints, [peer]);
            assert!(reopened.job.is_none() && reopened.node_connect.is_none());
            reopened.remove_node(peer)?;
            drop(reopened);
            assert!(MinerApp::open(Ok(directory.clone())).endpoints.is_empty());
            Ok(())
        })();
        std::fs::remove_dir_all(directory)?;
        checked
    }

    #[test]
    fn telemetry_uses_observed_hashes_and_bounds_memory() {
        let mut model = Snapshot::default();
        for _ in 0..100 {
            model.record(
                Event::Batch {
                    attempts: 20,
                    elapsed: Duration::from_secs(2),
                },
                Duration::ZERO,
            );
        }
        assert_eq!(model.samples.len(), MAX_RATES);
        assert_eq!(model.average(), Some(10.0));
        assert_eq!(model.hashes, 2000);
        for height in 1..200 {
            model.record(
                Event::Accepted {
                    height,
                    id: [1; 64],
                },
                Duration::ZERO,
            );
        }
        assert_eq!(model.accepted, 199);
        assert_eq!(model.activity.len(), MAX_ACTIVITY);
    }

    #[test]
    fn configured_nodes_are_network_scoped_and_deduplicated() {
        let mut app = MinerApp::default();
        let node = Peer {
            network: Network::Regtest,
            endpoint: "127.0.0.1:49371".parse().unwrap(),
            id: [1; 64],
        };
        app.node_input = cairn::node::invitation(node);
        app.add_node(node).unwrap();
        app.node_input = cairn::node::invitation(node);
        assert!(app.add_node(node).is_err());
        app.network = Network::Testnet;
        app.node_input = cairn::node::invitation(node);
        assert!(app.add_node(node).is_err());
        assert_eq!(app.endpoints, [node]);
    }

    #[test]
    fn checked_height_and_template_progress_are_kept_until_hashing_starts() {
        let mut snapshot = Snapshot::default();
        snapshot.record(Event::Connecting, Duration::ZERO);
        snapshot.record(
            Event::Checking {
                verified_height: 16,
                reported_height: Some(72),
                node: 1,
                nodes: 2,
            },
            Duration::from_secs(1),
        );
        assert!(matches!(snapshot.displayed_stage(), Stage::Checking));
        assert!(matches!(
            snapshot.check,
            Some(ChainCheck::Headers {
                verified: 16,
                reported: Some(72),
                node: 1,
                nodes: 2,
            })
        ));
        snapshot.record(
            Event::RequestingTemplate {
                verified_height: 72,
            },
            Duration::from_secs(2),
        );
        assert!(matches!(
            snapshot.check,
            Some(ChainCheck::Template { verified: 72 })
        ));
        snapshot.record(
            Event::Hashing {
                height: 73,
                peers: 2,
            },
            Duration::from_secs(3),
        );
        assert!(matches!(snapshot.displayed_stage(), Stage::Hashing));
        assert!(snapshot.check.is_none());
    }

    #[test]
    fn repeated_rounds_keep_measured_workers_hash_rate_and_submission_visible() {
        let mut snapshot = Snapshot::default();
        snapshot.record(
            Event::Hashing {
                height: 3,
                peers: 2,
            },
            Duration::ZERO,
        );
        snapshot.record(
            Event::Batch {
                attempts: 2,
                elapsed: Duration::from_millis(31),
            },
            Duration::ZERO,
        );
        snapshot.record(
            Event::Workers(vec![pow::WorkerBatch {
                first: 9,
                last: 9,
                stride: 1,
                attempts: 1,
                elapsed: Duration::from_millis(31),
            }]),
            Duration::ZERO,
        );
        snapshot.record(
            Event::Submitting {
                id: [2; 64],
                nonce: 9,
            },
            Duration::ZERO,
        );
        snapshot.record(
            Event::Accepted {
                id: [1; 64],
                height: 2,
            },
            Duration::ZERO,
        );
        assert_eq!(snapshot.submission, Some(([2; 64], 9, false)));
        snapshot.record(
            Event::Accepted {
                id: [2; 64],
                height: 3,
            },
            Duration::ZERO,
        );
        snapshot.record(Event::Connecting, Duration::ZERO);
        assert_eq!(snapshot.displayed_stage(), Stage::Hashing);
        assert_eq!(snapshot.height, Some(3));
        assert_eq!(snapshot.peers, 2);
        assert_eq!(snapshot.workers[0].attempts, 1);
        assert_eq!(snapshot.samples.len(), 1);
        assert_eq!(snapshot.submission, Some(([2; 64], 9, true)));
        snapshot.elapsed = Duration::from_secs(1);
        assert_eq!(snapshot.displayed_stage(), Stage::Checking);
        snapshot.record(
            Event::Waiting("test provider unavailable".into()),
            Duration::from_secs(2),
        );
        snapshot.record(Event::Connecting, Duration::from_secs(3));
        assert_eq!(snapshot.displayed_stage(), Stage::Waiting);
        assert_eq!(snapshot.note, "test provider unavailable");
        assert_eq!(snapshot.workers[0].attempts, 1);
        snapshot.record(
            Event::Hashing {
                height: 4,
                peers: 1,
            },
            Duration::from_secs(4),
        );
        assert_eq!(snapshot.displayed_stage(), Stage::Hashing);
        assert_eq!(snapshot.height, Some(4));
        assert!(snapshot.note.is_empty());
    }

    #[test]
    fn all_destinations_render_at_narrow_and_wide_sizes() {
        let ctx = egui::Context::default();
        style::fonts(&ctx);
        let mut app = MinerApp::default();
        let node = Peer {
            network: Network::Regtest,
            endpoint: "[::1]:49371".parse().unwrap(),
            id: [0xab; 64],
        };
        app.endpoints.push(node);
        app.last_session.record(
            Event::Batch {
                attempts: 10,
                elapsed: Duration::from_secs(1),
            },
            Duration::from_secs(2),
        );
        app.last_session.record(
            Event::Accepted {
                height: 40,
                id: [0x13; 64],
            },
            Duration::from_secs(3),
        );
        for dark in [false, true] {
            ctx.set_theme(if dark {
                egui::ThemePreference::Dark
            } else {
                egui::ThemePreference::Light
            });
            for width in [450., 980.] {
                for screen in [
                    Screen::Overview,
                    Screen::Mining,
                    Screen::Connections,
                    Screen::Activity,
                    Screen::Settings,
                ] {
                    app.screen = screen;
                    let output = cairn_wallet_desktop::headless_frame(
                        &ctx,
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 650.),
                            )),
                            ..Default::default()
                        },
                        |ui| view::show(&mut app, ui),
                    );
                    assert!(!output.shapes.is_empty(), "{screen:?} at width {width}");
                    let radius = egui::CornerRadius::same(style::CARD_RADIUS);
                    for shape in &output.shapes {
                        if let egui::Shape::Rect(card) = &shape.shape
                            && card.corner_radius == radius
                        {
                            assert!(
                                card.rect.left() >= 21. && card.rect.right() <= width - 21.,
                                "{screen:?} card {:?} overflows width {width}",
                                card.rect
                            );
                        }
                    }
                }
            }
        }
    }
}
