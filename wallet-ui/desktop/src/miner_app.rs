#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cairn::{
    Network, RunResult, crypto,
    miner::{self, Event},
    node::parse_invitation,
    pow,
    service_discovery::MAX_CONNECTIONS,
};
use eframe::egui::{self, Ui};

mod operator_shell;

struct MinerApp {
    network: Network,
    endpoints: String,
    reward: String,
    workers: u16,
    memory_mib: u32,
    discover: bool,
    job: Option<Job>,
    error: String,
}

impl Default for MinerApp {
    fn default() -> Self {
        Self {
            network: Network::Regtest,
            endpoints: String::new(),
            reward: String::new(),
            workers: 1,
            memory_mib: pow::MEMORY_KIB / 1024,
            discover: false,
            job: None,
            error: String::new(),
        }
    }
}

struct Progress {
    state: &'static str,
    accepted: u64,
    attempts: u64,
    rate: f64,
    height: Option<u32>,
    peers: usize,
    latest: Option<String>,
    note: String,
}

struct Job {
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
    started: Instant,
    thread: JoinHandle<Result<(), String>>,
}

impl MinerApp {
    fn start(&mut self) -> RunResult<()> {
        let network = self.network;
        let reward = crypto::decode_address(network, self.reward.trim())?;
        if self.endpoints.len() > 8192 {
            return Err("The connection details are too long.".into());
        }
        let endpoints = self
            .endpoints
            .split_whitespace()
            .map(parse_invitation)
            .collect::<RunResult<Vec<_>>>()?;
        if endpoints.is_empty()
            || endpoints.len() > MAX_CONNECTIONS
            || endpoints.iter().any(|peer| peer.network != network)
        {
            return Err("Enter one to four nodes on the selected network.".into());
        }
        let workers = self.workers;
        let memory_kib = self
            .memory_mib
            .checked_mul(1024)
            .ok_or("Memory budget is too large.")?;
        let discover = self.discover;
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let progress = Arc::new(Mutex::new(Progress {
            state: "Starting",
            accepted: 0,
            attempts: 0,
            rate: 0.0,
            height: None,
            peers: 0,
            latest: None,
            note: String::new(),
        }));
        let signal = Arc::clone(&stop);
        let view = Arc::clone(&progress);
        let thread = thread::Builder::new()
            .name("cairn-miner-desktop".into())
            .spawn(move || {
                miner::mine(
                    miner::Config {
                        network,
                        endpoints: &endpoints,
                        discover,
                        reward,
                        workers,
                        memory_kib,
                    },
                    &signal,
                    |event| {
                        let Ok(mut view) = view.lock() else {
                            return false;
                        };
                        match event {
                            Event::Connecting => {
                                view.state = "Checking chain and node connections";
                                view.rate = 0.0;
                            }
                            Event::Hashing { height, peers } => {
                                view.state = "Mining";
                                view.height = Some(height);
                                view.peers = peers;
                                view.note.clear();
                            }
                            Event::Batch { attempts, elapsed } => {
                                view.attempts = view.attempts.saturating_add(attempts);
                                view.rate =
                                    attempts as f64 / elapsed.as_secs_f64().max(f64::EPSILON);
                            }
                            Event::Accepted { height, id } => {
                                view.accepted = view.accepted.saturating_add(1);
                                view.latest = Some(format!("{height} · {}", hex::encode(id)));
                            }
                            Event::Waiting(error) => {
                                view.state = "Waiting to reconnect";
                                view.rate = 0.0;
                                view.note = error;
                            }
                        }
                        !signal.load(Ordering::Relaxed)
                    },
                )
                .map_err(|error| error.to_string())
            })?;
        self.job = Some(Job {
            stop,
            progress,
            started,
            thread,
        });
        Ok(())
    }

    fn form(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Network");
            operator_shell::network(ui, &mut self.network);
        });
        operator_shell::field(
            ui,
            "Reward address",
            &mut self.reward,
            "CAIRN address on this network",
        );
        ui.label("Mining nodes");
        ui.add(
            egui::TextEdit::multiline(&mut self.endpoints)
                .desired_rows(3)
                .hint_text("Public connection details, one per line"),
        );
        ui.checkbox(&mut self.discover, "Discover additional signed endpoints");
        let capacity = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(64) as u16;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{capacity} available CPU workers"));
            ui.label("Workers");
            ui.add(egui::DragValue::new(&mut self.workers).range(1..=capacity));
            ui.label("Memory limit (MiB)");
            ui.add(egui::DragValue::new(&mut self.memory_mib).range(64..=4096));
        });
        ui.label(format!(
            "Selected workers require {} MiB of proof-of-work memory.",
            u32::from(self.workers) * pow::MEMORY_KIB / 1024
        ));
        ui.label("This miner builds subsidy-only blocks.");
        if ui.button("Start mining").clicked() {
            self.error = self
                .start()
                .err()
                .map_or_else(String::new, |error| error.to_string());
        }
    }
}

impl eframe::App for MinerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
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
        }
        let status = match &self.job {
            Some(job) if job.stop.load(Ordering::Relaxed) => "Stopping",
            Some(_) => "Local CPU session",
            None => "Mining stopped",
        };
        operator_shell::heading(ui, "CAIRN Miner", status);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(job) = &self.job {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                if let Ok(progress) = job.progress.try_lock() {
                    ui.heading(progress.state);
                    ui.label(format!(
                        "{:.1} H/s · {} hashes · {} accepted blocks",
                        progress.rate, progress.attempts, progress.accepted
                    ));
                    ui.label(format!(
                        "Session {} s · {} usable nodes",
                        job.started.elapsed().as_secs(),
                        progress.peers
                    ));
                    if let Some(height) = progress.height {
                        ui.label(format!("Candidate height {height}"));
                    }
                    if let Some(block) = &progress.latest {
                        ui.label("Latest accepted block");
                        ui.monospace(block);
                    }
                    operator_shell::error(ui, &progress.note);
                }
                if ui
                    .add_enabled(
                        !job.stop.load(Ordering::Relaxed),
                        egui::Button::new("Stop mining"),
                    )
                    .clicked()
                {
                    job.stop.store(true, Ordering::Relaxed);
                }
            } else {
                self.form(ui);
            }
            operator_shell::error(ui, &self.error);
        });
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
    eframe::run_native(
        "CAIRN Miner",
        operator_shell::options(),
        Box::new(|_| Ok(Box::new(MinerApp::default()))),
    )
}
