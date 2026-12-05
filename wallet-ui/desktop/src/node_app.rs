#![forbid(unsafe_code)]
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use cairn::{
    Network, RunResult,
    node::{LocalStatus, PublicServices, parse_invitation},
    operator::{Launch, RunningNode},
};
use eframe::egui::{self, Ui};
use zeroize::Zeroizing;

mod operator_shell;

struct NodeApp {
    network: Network,
    directory: String,
    bind: String,
    advertise: String,
    bootstrap: String,
    password: Zeroizing<String>,
    services: PublicServices,
    open_peers: bool,
    job: Option<Job>,
    error: String,
}

impl Default for NodeApp {
    fn default() -> Self {
        Self {
            network: Network::Regtest,
            directory: String::new(),
            bind: "127.0.0.1:0".into(),
            advertise: String::new(),
            bootstrap: String::new(),
            password: Zeroizing::new(String::new()),
            services: PublicServices::default(),
            open_peers: false,
            job: None,
            error: String::new(),
        }
    }
}

#[derive(Default)]
struct View {
    status: Option<LocalStatus>,
    listener: String,
    details: String,
    bytes: Option<u64>,
}

struct Job {
    stop: Arc<AtomicBool>,
    view: Arc<Mutex<View>>,
    thread: JoinHandle<Result<(), String>>,
}

impl NodeApp {
    fn start(&mut self, create: bool) -> RunResult<()> {
        if self.directory.is_empty() || self.password.len() < 12 || self.bootstrap.len() > 8192 {
            return Err("Choose a profile directory and enter the node identity password (12 bytes or more).".into());
        }
        let bootstrap = self
            .bootstrap
            .split_whitespace()
            .map(parse_invitation)
            .collect::<RunResult<Vec<_>>>()?;
        let config = Launch {
            network: self.network,
            directory: PathBuf::from(&self.directory),
            bind: self.bind.trim().parse()?,
            advertise: if self.advertise.trim().is_empty() {
                None
            } else {
                Some(self.advertise.trim().parse()?)
            },
            bootstrap,
            wallet_ids: Default::default(),
            open_peers: self.open_peers,
        };
        let password = std::mem::take(&mut self.password);
        let services = self.services;
        let stop = Arc::new(AtomicBool::new(false));
        let view = Arc::new(Mutex::new(View::default()));
        let signal = Arc::clone(&stop);
        let state = Arc::clone(&view);
        let thread = thread::Builder::new()
            .name("cairn-node-desktop".into())
            .spawn(move || {
                let run = || -> RunResult<()> {
                    let mut node = RunningNode::start_with_services(
                        config,
                        password.as_bytes(),
                        create,
                        services,
                    )?;
                    drop(password);
                    let file = node.directory().join("chain.redb");
                    let listener = node.listen().to_string();
                    let details = node.invitation();
                    while !signal.load(Ordering::Relaxed) && node.running() {
                        let status = node.local_status().ok();
                        let bytes = std::fs::metadata(&file).ok().map(|info| info.len());
                        if let Ok(mut view) = state.lock() {
                            if let Some(status) = status {
                                view.status = Some(status);
                            }
                            view.listener.clone_from(&listener);
                            view.details.clone_from(&details);
                            view.bytes = bytes;
                        }
                        for _ in 0..5 {
                            if signal.load(Ordering::Relaxed) {
                                break;
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                    node.stop()
                };
                run().map_err(|error| error.to_string())
            })?;
        self.job = Some(Job { stop, view, thread });
        Ok(())
    }

    fn form(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Network");
            operator_shell::network(ui, &mut self.network);
            if ui.button("Choose profile directory").clicked()
                && let Some(directory) = rfd::FileDialog::new().pick_folder()
            {
                self.directory = directory.to_string_lossy().into_owned();
            }
        });
        operator_shell::field(
            ui,
            "Profile directory",
            &mut self.directory,
            "Choose an empty or existing directory",
        );
        operator_shell::field(ui, "Listen address", &mut self.bind, "127.0.0.1:0");
        operator_shell::field(ui, "Advertised address", &mut self.advertise, "Optional");
        ui.label("Bootstrap nodes");
        ui.add(
            egui::TextEdit::multiline(&mut self.bootstrap)
                .hint_text("Public connection details, one per line")
                .desired_rows(3),
        );
        ui.label("Node identity password");
        ui.add(
            egui::TextEdit::singleline(&mut *self.password)
                .password(true)
                .desired_width(f32::INFINITY),
        );
        ui.collapsing("Services", |ui| {
            ui.checkbox(&mut self.open_peers, "Accept authenticated public peers");
            ui.checkbox(
                &mut self.services.wallet_sync,
                "Serve public wallet synchronization",
            );
            ui.checkbox(&mut self.services.mining, "Serve public mining");
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (title, create) in [
                ("Start existing node", false),
                ("Create or start node", true),
            ] {
                if ui.button(title).clicked() {
                    self.error = self
                        .start(create)
                        .err()
                        .map_or_else(String::new, |error| error.to_string());
                }
            }
        });
    }
}

impl eframe::App for NodeApp {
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
                .unwrap_or_else(|_| Err("Node worker stopped unexpectedly.".into()))
                .err()
                .unwrap_or_default();
        }
        let status = match &self.job {
            Some(job) if job.stop.load(Ordering::Relaxed) => "Shutting down",
            Some(_) => "Local node session",
            None => "Node stopped",
        };
        operator_shell::heading(ui, "CAIRN Node", status);
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(job) = &self.job {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
                if let Ok(view) = job.view.try_lock() {
                    if let Some(status) = &view.status {
                        ui.heading(format!("Block height {}", status.status.height));
                        ui.label(format!(
                            "{} peer sessions · {} pending transactions",
                            status.peer_sessions, status.pending
                        ));
                        ui.label(format!("Chain work {}", status.chain_work));
                        ui.label(format!("Listening on {}", view.listener));
                        if let Some(bytes) = view.bytes {
                            ui.label(format!("Archive {} bytes", bytes));
                        }
                        if ui.button("Copy public connection details").clicked() {
                            ui.ctx().copy_text(view.details.clone());
                        }
                    } else {
                        ui.spinner();
                        ui.label("Opening the profile");
                    }
                }
                if ui
                    .add_enabled(
                        !job.stop.load(Ordering::Relaxed),
                        egui::Button::new("Stop node"),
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

impl Drop for NodeApp {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.stop.store(true, Ordering::Relaxed);
            let _ = job.thread.join();
        }
    }
}

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "CAIRN Node",
        operator_shell::options(),
        Box::new(|_| Ok(Box::new(NodeApp::default()))),
    )
}
