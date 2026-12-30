use crate::local_profiles::{LocalProfile, Profiles};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use cairn::{
    Network, RunResult, now,
    operator::RunningNode,
    wallet_client::{Workspace, public_error},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
};
use zeroize::Zeroizing;

pub enum Command {
    Open(String),
    SwitchNetwork(String, Option<String>, Option<Box<Command>>),
    Call(Value, Zeroizing<Vec<u8>>),
    NodeStatus {
        catalog: bool,
    },
    WalletDirectory(String, WalletDirectoryAction),
    Restore(String, PathBuf, Zeroizing<Vec<u8>>),
    Backup(String, PathBuf, Zeroizing<Vec<u8>>),
    SaveLocalProfile(PathBuf),
    SaveNodeWallet(String, Box<Command>),
    StartNode(Box<crate::operator::Launch>),
    ConfigureNode(String, String),
    StopNode(String, String),
    RemoveNode(String, String),
    RenameNode(String, String, String),
    UseNode(String, String),
    InspectNode(String, String),
    TestNode(String, String),
    PhoneInfo(String, String),
    #[cfg(feature = "visual-fixtures")]
    StartMining(String, String, u16, u32),
    StopMining(String),
    Watch(WatchScope, Option<String>),
}

pub enum WalletDirectoryAction {
    Read,
    Set(PathBuf),
    Reset,
}

pub struct Reply {
    pub kind: &'static str,
    pub context: u64,
    pub value: Result<Value, String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct WatchScope {
    pub generation: u64,
    pub network: String,
    pub wallet: String,
    pub node: String,
    pub locked: bool,
}

pub struct Service {
    jobs: Option<SyncSender<(&'static str, u64, Command)>>,
    pub replies: Receiver<Reply>,
    pub changes: Receiver<(WatchScope, Result<Value, String>)>,
    worker: Option<JoinHandle<()>>,
}

impl Service {
    pub fn start(root: PathBuf, ui: eframe::egui::Context) -> Self {
        let (jobs, requests) = mpsc::sync_channel(3);
        let (responses, replies) = mpsc::channel();
        let (changes_out, changes) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut backend = Backend::new(root);
            while let Ok((kind, context, job)) = requests.recv() {
                if let Command::Watch(scope, known) = job {
                    let result = backend.watch(&scope, known).map_err(display_error);
                    if changes_out.send((scope, result)).is_err() {
                        break;
                    }
                } else {
                    let value = backend.perform(job).map_err(display_error);
                    if responses
                        .send(Reply {
                            kind,
                            context,
                            value,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                ui.request_repaint();
            }
        });
        Self {
            jobs: Some(jobs),
            replies,
            changes,
            worker: Some(worker),
        }
    }

    pub fn post(&self, kind: &'static str, context: u64, job: Command) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|jobs| jobs.try_send((kind, context, job)).is_ok())
    }

    pub fn watch(&self, scope: WatchScope, known: Option<String>) -> bool {
        self.post("watch", scope.generation, Command::Watch(scope, known))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn display_error(error: Box<dyn std::error::Error + Send + Sync>) -> String {
    let code = error.to_string();
    match code.as_str() {
        "node-stopped"
        | "local-node-profile"
        | "local-node-catalog"
        | "local-node-name"
        | "node-already-running"
        | "wallet-saved-node-unavailable"
        | "wallet-setup-command"
        | "node-selection"
        | "wallet-directory"
        | "node-options"
        | "mining-reward-address"
        | "mining-stopped" => code,
        _ => public_error(&code).to_owned(),
    }
}

struct Backend {
    root: PathBuf,
    workspace: Option<Workspace>,
    profiles: RunResult<Profiles>,
    nodes: BTreeMap<PathBuf, RunningNode>,
    selected: Option<String>,
}

impl Backend {
    fn new(root: PathBuf) -> Self {
        let profiles = Profiles::load(&root);
        Self {
            root,
            workspace: None,
            profiles,
            nodes: BTreeMap::new(),
            selected: None,
        }
    }

    fn core(&mut self) -> RunResult<&mut Workspace> {
        self.workspace
            .as_mut()
            .ok_or_else(|| "workspace-unavailable".into())
    }

    fn catalog(&self, profile: &Value) -> RunResult<Value> {
        let mut rows = self
            .profiles
            .as_ref()
            .map(|profiles| profiles.rows(&self.nodes, self.selected.as_deref()))
            .unwrap_or_default();
        for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
            let (current, other);
            let source = if profile["network"] == network.name() {
                current = true;
                profile
            } else {
                current = false;
                other = Workspace::open(&self.root, network.name())
                    .and_then(|mut core| core.execute(json!({"op":"workspace"}), &[]))
                    .unwrap_or(Value::Null);
                &other
            };
            for row in source["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| row["local"] == false)
            {
                let mut row = row.clone();
                row["active"] = json!(current && self.selected.is_none() && row["active"] == true);
                row["state"] = json!("external");
                row["nodeType"] = json!("wallet");
                rows.push(row);
            }
        }
        Ok(
            json!({"nodes":rows,"unavailable":if self.profiles.is_err() {vec!["Local node profiles"]}else{Vec::new()}}),
        )
    }

    fn with_catalog(&self, mut profile: Value) -> RunResult<Value> {
        let catalog = self.catalog(&profile)?;
        self.set_active(&mut profile, &catalog);
        profile["savedCatalog"] = catalog;
        Ok(profile)
    }

    fn set_active(&self, profile: &mut Value, catalog: &Value) {
        profile["nodes"] = json!(
            catalog["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| row["network"] == profile["network"])
                .collect::<Vec<_>>()
        );
    }

    fn profile(&mut self) -> RunResult<Value> {
        self.core()?.execute(json!({"op":"workspace"}), &[])
    }

    fn local(&self, id: &str, network: &str) -> RunResult<LocalProfile> {
        let saved = self
            .profiles
            .as_ref()
            .map_err(|_| "local-node-catalog")?
            .find(id)?;
        if saved.network != network {
            return Err("local-node-network".into());
        }
        Ok(saved.clone())
    }

    fn with_network<T>(
        &mut self,
        network: &str,
        run: impl FnOnce(&mut Workspace) -> RunResult<T>,
    ) -> RunResult<T> {
        if self.core()?.network().name() == network {
            run(self.core()?)
        } else {
            run(&mut Workspace::open(&self.root, network)?)
        }
    }

    fn use_node(
        &mut self,
        id: Option<String>,
        network: String,
        setup: Option<Command>,
    ) -> RunResult<Value> {
        let same_network = self.core()?.network().name() == network;
        let mut next = if same_network && setup.is_none() {
            None
        } else {
            Some(Workspace::open(&self.root, &network)?)
        };
        let candidate = next.as_mut().unwrap_or(self.core()?);
        let profile = candidate.execute(json!({"op":"workspace"}), &[])?;
        if !same_network && profile["hasWallet"] != true && setup.is_none() {
            return Ok(setup_prompt(&profile, id.as_deref()));
        }
        if let Some(setup) = setup {
            provision(candidate, setup)?;
        }
        let mut chosen = None;
        if let Some(id) = id {
            if let Some(local) = self
                .profiles
                .as_ref()
                .ok()
                .and_then(|profiles| profiles.find(&id).ok())
            {
                if local.network != network {
                    return Err("node-selection".into());
                }
                let node = self.nodes.get(&local.directory).ok_or("node-stopped")?;
                let target = next
                    .as_mut()
                    .or(self.workspace.as_mut())
                    .ok_or("workspace-unavailable")?;
                node.attach(target)?;
                chosen = Some(id);
            } else {
                let target = next
                    .as_mut()
                    .or(self.workspace.as_mut())
                    .ok_or("workspace-unavailable")?;
                target.execute(json!({"op":"use-node","id":id}), &[])?;
            }
        } else if same_network && next.is_none() {
            chosen.clone_from(&self.selected);
        }
        if let Some(next) = next {
            self.workspace = Some(next);
        }
        self.selected = chosen;
        let profile = self.profile()?;
        self.with_catalog(profile)
    }

    fn start(&mut self, launch: crate::operator::Launch) -> RunResult<Value> {
        let crate::operator::Launch {
            mut config,
            name,
            existing,
            password,
        } = launch;
        if !existing {
            fs::create_dir_all(&config.directory)?;
        }
        config.directory = config.directory.canonicalize()?;
        if self.nodes.contains_key(&config.directory) {
            return Err("node-already-running".into());
        }
        let profiles = self.profiles.as_mut().map_err(|_| "local-node-catalog")?;
        let saved = LocalProfile::from_launch(&config, &name)?;
        let network = saved.network.clone();
        let directory = saved.directory.clone();
        let running = if existing {
            RunningNode::start_existing(config, &password)?
        } else {
            RunningNode::start(config, &password)?
        };
        profiles.save(&self.root, saved)?;
        self.nodes.insert(directory, running);
        self.after_save(&network)
    }

    fn after_save(&mut self, network: &str) -> RunResult<Value> {
        let target =
            self.with_network(network, |core| core.execute(json!({"op":"workspace"}), &[]))?;
        let current = self.profile()?;
        let mut catalog = self.catalog(&current)?;
        if target["hasWallet"] != true {
            catalog["walletSetup"] = setup_prompt(&target, None);
        }
        Ok(catalog)
    }

    fn stop(&mut self, local: &LocalProfile) -> RunResult<()> {
        if self.selected.as_deref() == Some(&local.id()) {
            self.core()?.detach_local();
            self.selected = None;
        }
        if let Some(mut node) = self.nodes.remove(&local.directory) {
            node.stop()?;
        }
        Ok(())
    }

    fn detail(&mut self, id: &str, network: &str) -> RunResult<Value> {
        let current = self.profile()?;
        let catalog = self.catalog(&current)?;
        catalog["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["id"] == id && row["network"] == network)
            .cloned()
            .ok_or_else(|| "node-selection".into())
    }

    fn watch(&mut self, scope: &WatchScope, known: Option<String>) -> RunResult<Value> {
        let local = self.selected.as_deref();
        if local.is_some_and(|id| id != scope.node)
            || self.core()?.network().name() != scope.network
        {
            return Err("wallet-context-changed".into());
        }
        let expected_node = self.selected.is_none().then_some(scope.node.as_str());
        let mut result = self.core()?.execute(
            json!({
                "op":"refresh","wallet":true,"known":known,"follow":true,"lockedScan":scope.locked,
                "expectedWallet":(!scope.wallet.is_empty()).then_some(&scope.wallet),
                "expectedNode":expected_node,
            }),
            &[],
        )?;
        self.enrich_status(&mut result["node"]);
        Ok(result)
    }

    fn enrich_status(&self, status: &mut Value) {
        if let Some(id) = &self.selected {
            status["nodeType"] = json!("local");
            if status["state"] == "connected"
                && let Some(node) = self.nodes.get(Path::new(id))
                && let Some(chain) = crate::local_profiles::chain(node)
                && chain["tip"] == status["chain"]["tip"]
            {
                status["chain"] = chain;
            }
        }
        status["mining"] = json!(self.nodes.iter().filter_map(|(path, node)|
            node.mining_status().map(|value| json!({"id":path,"running":value.running,
                "seconds":value.elapsed.as_secs(),"attempts":value.attempts,"accepted":value.accepted}))
        ).collect::<Vec<_>>());
    }

    fn perform(&mut self, job: Command) -> RunResult<Value> {
        match job {
            Command::Open(network) => {
                self.workspace = Some(Workspace::open(&self.root, &network)?);
                self.selected = None;
                let profile = self.profile()?;
                self.with_catalog(profile)
            }
            Command::SwitchNetwork(network, id, setup) => {
                self.use_node(id, network, setup.map(|job| *job))
            }
            Command::UseNode(id, network) => self.use_node(Some(id), network, None),
            Command::NodeStatus { catalog } => {
                let mut status = self.core()?.execute(json!({"op":"node-status"}), &[])?;
                self.enrich_status(&mut status);
                if catalog {
                    let profile = self.profile()?;
                    status["savedCatalog"] = self.catalog(&profile)?;
                }
                Ok(status)
            }
            Command::Call(request, secret) => {
                let op = str_field(&request, "op").to_owned();
                let mut response = self.core()?.execute(request, &secret)?;
                match op.as_str() {
                    "connect-node" | "replace-node-trust" => {
                        self.selected = None;
                        self.with_catalog(response)
                    }
                    "reconnect" => {
                        self.enrich_status(&mut response);
                        Ok(response)
                    }
                    "connection-identity"
                    | "lock"
                    | "unlock"
                    | "select-wallet"
                    | "create-wallet"
                    | "remove-wallet"
                    | "rename-wallet" => self.with_catalog(response),
                    _ => Ok(response),
                }
            }
            Command::SaveLocalProfile(directory) => {
                let directory = directory.canonicalize()?;
                let profiles = self.profiles.as_mut().map_err(|_| "local-node-catalog")?;
                let network = if let Some(saved) = profiles.find_directory(&directory) {
                    saved.network.clone()
                } else {
                    let saved = LocalProfile::existing(directory)?;
                    let network = saved.network.clone();
                    profiles.save(&self.root, saved)?;
                    network
                };
                self.after_save(&network)
            }
            Command::SaveNodeWallet(network, setup) => {
                let current = self.core()?.network().name() == network;
                let profile = self.with_network(&network, |core| provision(core, *setup))?;
                if current {
                    Ok(json!({"currentProfile":self.with_catalog(profile)?}))
                } else {
                    Ok(json!({"network":network}))
                }
            }
            Command::StartNode(launch) => self.start(*launch),
            Command::ConfigureNode(id, network) => {
                let saved = self.local(&id, &network)?;
                Ok(serde_json::to_value(crate::operator::NodeOptions::saved(
                    saved,
                )?)?)
            }
            Command::StopNode(id, network) => {
                self.stop(&self.local(&id, &network)?)?;
                let profile = self.profile()?;
                self.with_catalog(profile)
            }
            Command::RemoveNode(id, network) => {
                if let Ok(local) = self.local(&id, &network) {
                    self.stop(&local)?;
                    self.profiles
                        .as_mut()
                        .map_err(|_| "local-node-catalog")?
                        .remove(&self.root, &id)?;
                } else {
                    self.with_network(&network, |core| {
                        core.execute(json!({"op":"remove-node","id":id}), &[])
                    })?;
                }
                let profile = self.profile()?;
                self.with_catalog(profile)
            }
            Command::RenameNode(id, network, name) => {
                if self.local(&id, &network).is_ok() {
                    self.profiles
                        .as_mut()
                        .map_err(|_| "local-node-catalog")?
                        .rename(&self.root, &id, &name)?;
                } else {
                    self.with_network(&network, |core| {
                        core.execute(json!({"op":"rename-node","id":id,"name":name}), &[])
                    })?;
                }
                let profile = self.profile()?;
                Ok(
                    json!({"id":id,"network":network,"name":name,"savedCatalog":self.catalog(&profile)?}),
                )
            }
            Command::InspectNode(id, network) => self.detail(&id, &network),
            Command::TestNode(id, network) => {
                if let Ok(local) = self.local(&id, &network) {
                    let node = self.nodes.get(&local.directory).ok_or("node-stopped")?;
                    node.local_status()?;
                    return self.detail(&id, &network);
                }
                let mut status = self.with_network(&network, |core| {
                    core.execute(json!({"op":"test-node","id":id}), &[])
                })?;
                status["id"] = json!(id);
                status["network"] = json!(network);
                Ok(status)
            }
            Command::PhoneInfo(id, network) => {
                let local = self.local(&id, &network)?;
                let running = self
                    .nodes
                    .get(&local.directory)
                    .filter(|node| node.running())
                    .ok_or("node-stopped")?;
                let code = running.invitation();
                let peer = cairn::node::parse_invitation(&code)?;
                Ok(
                    json!({"address":peer.endpoint.to_string(),"fingerprint":hex::encode(peer.id),"code":code}),
                )
            }
            #[cfg(feature = "visual-fixtures")]
            Command::StartMining(id, address, workers, memory) => {
                if self.selected.as_deref() != Some(&id) {
                    return Err("node-selection".into());
                }
                let owner = cairn::crypto::decode_address(self.core()?.network(), &address)
                    .map_err(|_| "mining-reward-address")?;
                self.nodes
                    .get_mut(Path::new(&id))
                    .ok_or("node-stopped")?
                    .mine(owner, workers, memory)?;
                Ok(json!({"started":true}))
            }
            Command::StopMining(id) => {
                if let Some(node) = self.nodes.get_mut(Path::new(&id)) {
                    node.stop_mining()?;
                }
                Ok(json!({"stopped":true}))
            }
            Command::WalletDirectory(network, action) => {
                let response = self.with_network(&network, |core| {
                    let request = match action {
                        WalletDirectoryAction::Read => json!({"op":"workspace"}),
                        WalletDirectoryAction::Set(path) => {
                            json!({"op":"wallet-directory","path":path})
                        }
                        WalletDirectoryAction::Reset => json!({"op":"default-wallet-directory"}),
                    };
                    core.execute(request, &[])
                })?;
                if self.core()?.network().name() == network {
                    self.with_catalog(response)
                } else {
                    Ok(response)
                }
            }
            Command::Restore(name, path, secret) => {
                let profile = restore(self.core()?, name, path, &secret)?;
                self.with_catalog(profile)
            }
            Command::Backup(id, path, secret) => {
                self.core()?.export_backup(&id, &path, &secret)?;
                Ok(json!({"saved":true}))
            }
            Command::Watch(..) => unreachable!("handled by the worker"),
        }
    }
}

fn setup_prompt(profile: &Value, node: Option<&str>) -> Value {
    json!({"setupRequired":true,"network":profile["network"],"node":node,"wallets":profile["wallets"]})
}

fn provision(core: &mut Workspace, setup: Command) -> RunResult<Value> {
    match setup {
        Command::Call(input, secret)
            if input["op"] == "create-wallet"
                || (input["op"] == "select-wallet" && secret.is_empty()) =>
        {
            core.execute(input, &secret)
        }
        Command::Restore(name, path, secret) => restore(core, name, path, &secret),
        _ => Err("wallet-setup-command".into()),
    }
}

fn restore(core: &mut Workspace, name: String, path: PathBuf, password: &[u8]) -> RunResult<Value> {
    let mut bytes = Vec::new();
    File::open(path)?.take(129).read_to_end(&mut bytes)?;
    core.execute(
        json!({"op":"restore-wallet","name":name,"envelope":STANDARD.encode(bytes)}),
        password,
    )
}

pub fn write_new(path: &Path, bytes: &[u8]) -> RunResult<()> {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    file.write_all(bytes)?;
    Ok(file.sync_all()?)
}

pub fn str_field<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or_default()
}

pub fn format_amount(value: Option<&str>) -> String {
    let Some(raw) = value.and_then(|text| text.parse::<i128>().ok()) else {
        return "—".into();
    };
    let units = raw.unsigned_abs();
    let total = (units / 100_000_000).to_string();
    let mut grouped = String::new();
    for (i, ch) in total.chars().enumerate() {
        if i != 0 && (total.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let fraction = units % 100_000_000;
    let prefix = if raw < 0 { "−" } else { "" };
    if fraction == 0 {
        return format!("{prefix}{grouped}.00");
    }
    let padded = format!("{fraction:08}");
    let end = padded.trim_end_matches('0').len().max(2);
    format!("{prefix}{grouped}.{}", &padded[..end])
}

pub fn date(value: Option<u64>, with_time: bool) -> Option<String> {
    let utc = time::OffsetDateTime::from_unix_timestamp(value?.try_into().ok()?).ok()?;
    let local = time::UtcOffset::local_offset_at(utc)
        .ok()
        .and_then(|offset| utc.checked_to_offset(offset));
    let zone = if local.is_some() { "" } else { " UTC" };
    let utc = local.unwrap_or(utc);
    let month = &utc.month().to_string()[..3];
    let day = utc.day();
    Some(if with_time {
        format!(
            "{month} {day} · {:02}:{:02}{zone}",
            utc.hour(),
            utc.minute()
        )
    } else {
        format!("{month} {day}")
    })
}

pub fn network_name(network: &str) -> &'static str {
    match network {
        "mainnet" => "Mainnet",
        "regtest" => "Regtest",
        _ => "Testnet",
    }
}

pub fn last_contact(value: Option<u64>) -> String {
    let Some(value) = value else {
        return "No successful contact".into();
    };
    let elapsed = now().saturating_sub(value);
    if elapsed < 45 {
        "Just now".into()
    } else if elapsed < 3600 {
        format!("{} min ago", elapsed / 60)
    } else {
        date(Some(value), true).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(operation: Value) -> Command {
        Command::Call(operation, Zeroizing::default())
    }

    #[test]
    fn original_client_contract_uses_current_wallet_and_profile_storage() -> RunResult<()> {
        let _kdf = crate::KDF_FIXTURE.lock().unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("restored-wallet-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let result = (|| {
            let mut backend = Backend::new(root.clone());
            let empty = backend.perform(Command::Open("regtest".into()))?;
            assert_eq!(empty["hasWallet"], false);
            let credential = b"Isolated test wallet password".to_vec();
            let created = backend.perform(Command::Call(
                json!({"op":"create-wallet","name":"Original client fixture"}),
                Zeroizing::new(credential.clone()),
            ))?;
            let id = str_field(&created, "walletId").to_owned();
            assert!(!id.is_empty());
            let path = root.join("private-backup.wallet");
            backend.perform(Command::Backup(
                id,
                path.clone(),
                Zeroizing::new(credential.clone()),
            ))?;
            let reopened = backend.perform(Command::Call(
                json!({"op":"unlock"}),
                Zeroizing::new(credential.clone()),
            ))?;
            let original_address = str_field(&reopened, "address");
            cairn::crypto::decode_address(Network::Regtest, original_address)?;
            let pending = backend.perform(Command::SwitchNetwork("testnet".into(), None, None))?;
            assert_eq!(pending["setupRequired"], true);
            assert_eq!(backend.profile()?["address"], original_address);
            assert!(
                backend
                    .perform(Command::UseNode("missing".into(), "regtest".into()))
                    .is_err()
            );
            assert_eq!(backend.profile()?["address"], original_address);
            let locked = backend.perform(call(json!({"op":"lock"})))?;
            assert_eq!(locked["locked"], true);
            assert!(locked["address"].is_null());
            let mut recovered = Backend::new(root.join("restore"));
            recovered.perform(Command::Open("regtest".into()))?;
            recovered.perform(Command::Restore(
                "Recovered".into(),
                path,
                Zeroizing::new(credential.clone()),
            ))?;
            let reopened = recovered.perform(Command::Call(
                json!({"op":"unlock"}),
                Zeroizing::new(credential),
            ))?;
            assert_eq!(reopened["address"], original_address);
            Ok(())
        })();
        fs::remove_dir_all(root)?;
        result
    }

    #[test]
    fn local_node_details_pin_and_shutdown_use_the_current_operator() -> RunResult<()> {
        let _kdf = crate::KDF_FIXTURE.lock().unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("restored-node-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let result = (|| {
            let mut backend = Backend::new(root.clone());
            backend.perform(Command::Open("regtest".into()))?;
            let directory = root.join("node");
            let saved = backend.perform(Command::StartNode(Box::new(crate::operator::Launch {
                config: cairn::operator::Launch {
                    network: Network::Regtest,
                    directory: directory.clone(),
                    bind: "127.0.0.1:0".parse()?,
                    advertise: None,
                    bootstrap: Vec::new(),
                    wallet_ids: Default::default(),
                    open_peers: false,
                    prune: None,
                },
                name: "Original client node".into(),
                existing: false,
                password: Zeroizing::new(b"Isolated node identity password".to_vec()),
            })))?;
            let id = str_field(&saved["nodes"][0], "id").to_owned();
            assert_eq!(saved["nodes"][0]["active"], false);
            let selected = backend.perform(Command::UseNode(id.clone(), "regtest".into()))?;
            assert_eq!(selected["nodes"][0]["active"], true);
            let details = backend.perform(Command::InspectNode(id.clone(), "regtest".into()))?;
            assert_eq!(details["chain"]["height"], 0);
            let invitation = backend.perform(Command::PhoneInfo(id.clone(), "regtest".into()))?;
            let peer = cairn::node::parse_invitation(str_field(&invitation, "code"))?;
            assert_eq!(peer.network, Network::Regtest);
            assert_eq!(invitation["fingerprint"], hex::encode(peer.id));
            let stopped = backend.perform(Command::StopNode(id, "regtest".into()))?;
            assert_eq!(stopped["nodes"][0]["state"], "stopped");
            assert_eq!(stopped["localConnection"], false);
            assert_eq!(
                cairn::store::Store::archive_network(&directory.join("chain.redb"))?,
                Network::Regtest,
            );
            Ok(())
        })();
        fs::remove_dir_all(root)?;
        result
    }
}
