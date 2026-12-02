use cairn_rust::{
    RunResult, now,
    wallet_client::{self, Workspace},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};
use zeroize::Zeroizing;

pub enum Command {
    Open(String),
    SwitchNetwork(String, Option<String>, Option<Box<Command>>),
    Call(Value, Zeroizing<Vec<u8>>),
    NodeStatus { catalog: bool },
    WalletDirectory(String, WalletDirectoryAction),
    Restore(String, PathBuf, Zeroizing<Vec<u8>>),
    Backup(String, PathBuf, Zeroizing<Vec<u8>>),
    SaveLocalProfile(String, PathBuf),
    SaveNodeWallet(String, Box<Command>),
    StartNode(Box<crate::operator::Launch>),
    ConfigureNode(String, String, String),
    StopNode(String, String),
    RemoveNode(String, String),
    RenameNode(String, String, String),
    UseNode(String, String),
    InspectNode(String, String),
    TestNode(String, String),
    PhoneInfo(String, String),
    MiningEndpoint(SyncSender<cairn_rust::rpc::Endpoint>),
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
}

type WatchJob = (WatchScope, Option<String>);
pub type WatchReply = (WatchScope, Result<Value, String>);

pub struct Service {
    jobs: SyncSender<(&'static str, u64, Command)>,
    pub replies: Receiver<Reply>,
    watches: SyncSender<WatchJob>,
    pub changes: Receiver<WatchReply>,
}

impl Service {
    pub fn start(path: PathBuf, ui: eframe::egui::Context) -> Self {
        let (jobs, requests) = mpsc::sync_channel(3);
        let (responses, replies) = mpsc::channel();
        let (watches, watch_requests) = mpsc::sync_channel::<WatchJob>(1);
        let (changes_out, changes) = mpsc::sync_channel(1);
        let watch_path = path.clone();
        let watch_ui = ui.clone();
        thread::spawn(move || {
            let mut opened = None::<(WatchScope, Workspace)>;
            while let Ok((scope, known)) = watch_requests.recv() {
                let result = (|| {
                    if !opened
                        .as_ref()
                        .is_some_and(|(current, _)| *current == scope)
                    {
                        opened = Some((
                            scope.clone(),
                            Workspace::open(&watch_path, &scope.network, true)?,
                        ));
                    }
                    let (_, target) = opened.as_mut().ok_or("workspace-unavailable")?;
                    target.execute(json!({"op":"wallet-change","known":known}), &[])
                })()
                .map_err(|e: Box<dyn std::error::Error + Send + Sync>| {
                    wallet_client::public_error(&e.to_string()).to_owned()
                });
                if result.is_err() {
                    opened = None;
                }
                if changes_out.send((scope, result)).is_err() {
                    break;
                }
                watch_ui.request_repaint();
            }
        });
        thread::spawn(move || {
            let mut workspace = None;
            while let Ok((kind, context, job)) = requests.recv() {
                let value = perform(&path, &mut workspace, job)
                    .map_err(|e| wallet_client::public_error(&e.to_string()).to_owned());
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
                ui.request_repaint();
            }
        });
        Self {
            jobs,
            replies,
            watches,
            changes,
        }
    }
    pub fn post(&self, kind: &'static str, context: u64, job: Command) -> bool {
        self.jobs.try_send((kind, context, job)).is_ok()
    }

    pub fn watch(&self, scope: WatchScope, known: Option<String>) -> bool {
        self.watches.try_send((scope, known)).is_ok()
    }
}

pub(super) fn perform(
    path: &std::path::Path,
    active: &mut Option<Workspace>,
    job: Command,
) -> RunResult<Value> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use cairn_rust::{rpc, store};
    if let Command::Open(network) = job {
        let mut next = Workspace::open(path, &network, true)?;
        let mut profile = next.execute(json!({"op":"workspace"}), &[])?;
        profile["savedCatalog"] = next.node_catalog();
        *active = Some(next);
        return Ok(profile);
    }
    if let Command::SwitchNetwork(network, node, setup) = job {
        return change_network(path, active, network, node, setup.map(|job| *job));
    }
    let core = active.as_mut().ok_or("workspace-unavailable")?;
    match job {
        Command::NodeStatus { catalog } => {
            let mut status = core.execute(json!({"op":"node-status"}), &[])?;
            if catalog {
                status["savedCatalog"] = core.node_catalog();
            }
            Ok(status)
        }
        Command::Call(input, secret) => {
            let include_states = matches!(
                input["op"].as_str(),
                Some("reconnect" | "connect-node" | "replace-node-trust")
            );
            let mut response = core.execute(input, &secret)?;
            if include_states {
                response["savedCatalog"] = core.node_catalog();
            }
            Ok(response)
        }
        Command::SaveLocalProfile(name, directory) => {
            let net = store::Store::profile_network(&directory)?;
            let setup = with_network(core, path, net.name(), |target| {
                save_local_profile(target, &name, &directory)
            })?;
            Ok(node_catalog(core, setup))
        }
        Command::SaveNodeWallet(network, setup) => {
            let current = core.network().name() == network;
            let mut profile = with_network(core, path, &network, |target| {
                provision_wallet(target, *setup)
            })?;
            if current {
                profile["savedCatalog"] = core.node_catalog();
                Ok(json!({"currentProfile":profile}))
            } else {
                Ok(json!({"network":network}))
            }
        }
        Command::StartNode(launch) => {
            let net = cairn_rust::consensus::Network::named(&launch.network)?;
            let ports = launch.run()?;
            let result = launch.save_settings(ports).and_then(|()| {
                with_network(core, path, &launch.network, |target| {
                    save_local_profile(target, &launch.name, &launch.directory)
                })
            });
            match result {
                Ok(setup) => Ok(node_catalog(core, setup)),
                Err(_) => {
                    rpc::stop_profile(&launch.directory, net)
                        .map_err(|_| "node-started-not-attached")?;
                    Err("node-start-registration".into())
                }
            }
        }
        Command::ConfigureNode(id, name, network) => {
            let directory = with_network(core, path, &network, |target| target.local_profile(&id))?;
            let settings = crate::operator::NodeOptions::saved(&name, directory, &network)?;
            Ok(serde_json::to_value(settings)?)
        }
        Command::StopNode(id, network) => {
            with_network(core, path, &network, |target| target.stop_local_node(&id))?;
            Ok(core.node_catalog())
        }
        Command::RemoveNode(id, network) => {
            with_network(core, path, &network, |target| {
                target.execute(json!({"op":"remove-node","id":id}), &[])
            })?;
            let mut profile = core.execute(json!({"op":"workspace"}), &[])?;
            profile["savedCatalog"] = core.node_catalog();
            Ok(profile)
        }
        Command::RenameNode(id, network, name) => {
            let name = with_network(core, path, &network, |target| {
                target.rename_node(&id, &name)
            })?;
            Ok(json!({"id":id,"network":network,"name":name,"savedCatalog":core.node_catalog()}))
        }
        Command::UseNode(id, network) => {
            if core.network().name() != network {
                return change_network(path, active, network, Some(id), None);
            }
            let mut profile = core.execute(json!({"op":"use-node","id":id}), &[])?;
            profile["savedCatalog"] = core.node_catalog();
            Ok(profile)
        }
        Command::InspectNode(id, network) => with_network(core, path, &network, |target| {
            let mut detail = target.node_details(&id)?;
            detail["id"] = json!(id);
            if detail["local"] == false {
                return Ok(detail);
            }
            let directory = target.local_profile(&id)?;
            let ports = crate::operator::NodeOptions::saved(
                str_field(&detail, "name"),
                directory,
                &network,
            )
            .ok()
            .and_then(|settings| settings.last_ports);
            detail["lastPorts"] = serde_json::to_value(ports)?;
            Ok(detail)
        }),
        Command::TestNode(id, network) => with_network(core, path, &network, |target| {
            let mut result = target.execute(json!({"op":"test-node","id":id}), &[])?;
            result["id"] = json!(id);
            result["network"] = json!(network);
            Ok(result)
        }),
        Command::PhoneInfo(id, network) => with_network(core, path, &network, |target| {
            let profile = target.local_profile(&id)?;
            let net = target.network();
            let endpoint = rpc::Endpoint::for_profile(&profile, net)?;
            endpoint.call("phone-info", json!({}))
        }),
        Command::MiningEndpoint(out) => {
            out.try_send(core.local_endpoint()?)
                .map_err(|_| "mining-stopped")?;
            Ok(json!({"started":true}))
        }
        Command::WalletDirectory(network, action) => {
            with_network(core, path, &network, |target| match action {
                WalletDirectoryAction::Read => target.execute(json!({"op":"workspace"}), &[]),
                WalletDirectoryAction::Set(folder) => target.set_wallet_directory(&folder),
                WalletDirectoryAction::Reset => {
                    target.execute(json!({"op":"default-wallet-directory"}), &[])
                }
            })
        }
        Command::Restore(name, path, secret) => restore(core, name, path, &secret),
        Command::Backup(id, path, secret) => {
            let result = core.execute(json!({"op":"backup","id":id}), &secret)?;
            let envelope = result["envelope"].as_str().ok_or("wallet-backup-format")?;
            store::write_new(&path, &STANDARD.decode(envelope)?)?;
            Ok(json!({"saved":true}))
        }
        Command::Open(_) | Command::SwitchNetwork(..) => unreachable!(),
    }
}

fn save_local_profile(
    workspace: &mut Workspace,
    name: &str,
    path: &std::path::Path,
) -> RunResult<Option<Value>> {
    let profile = workspace.save_local(name, path)?;
    if profile["hasWallet"] == true {
        return Ok(None);
    }
    Ok(Some(wallet_setup_prompt(workspace, None)?))
}

fn node_catalog(workspace: &Workspace, setup: Option<Value>) -> Value {
    let mut catalog = workspace.node_catalog();
    if let Some(setup) = setup {
        catalog["walletSetup"] = setup;
    }
    catalog
}

fn wallet_setup_prompt(workspace: &Workspace, node: Option<&str>) -> RunResult<Value> {
    Ok(json!({
        "setupRequired":true, "network":workspace.network().name(), "node":node,
        "wallets":workspace.saved_wallet_choices()?,
    }))
}

fn provision_wallet(workspace: &mut Workspace, setup: Command) -> RunResult<Value> {
    match setup {
        Command::Call(input, secret) if input["op"] == "create-wallet" => {
            workspace.execute(input, &secret)
        }
        Command::Call(input, secret) if input["op"] == "select-wallet" && secret.is_empty() => {
            workspace.execute(input, &[])
        }
        Command::Restore(name, file, secret) => restore(workspace, name, file, &secret),
        _ => Err("wallet-setup-command".into()),
    }
}

fn change_network(
    path: &std::path::Path,
    active: &mut Option<Workspace>,
    network: String,
    node: Option<String>,
    setup: Option<Command>,
) -> RunResult<Value> {
    let mut next = Workspace::open(path, &network, true)?;
    let current = next.execute(json!({"op":"workspace"}), &[]);
    if let Some(id) = node.as_deref() {
        let profile = current.as_ref().map_err(|error| error.to_string())?;
        if !profile["nodes"]
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|row| row["id"] == id))
        {
            return Err("node-selection".into());
        }
    }
    let provisioning = setup.is_some();
    let mut profile = if let Some(setup) = setup {
        provision_wallet(&mut next, setup)?
    } else {
        match current {
            Ok(profile) if profile["hasWallet"] == true => profile,
            result => {
                if let Err(error) = result
                    && error.to_string() != "wallet-file-missing"
                {
                    return Err(error);
                }
                return wallet_setup_prompt(&next, node.as_deref());
            }
        }
    };
    if let Some(id) = node {
        let result = next.execute(json!({"op":"use-node","id":id}), &[]);
        match result {
            Ok(state) => profile = state,
            Err(_) if provisioning => return Err("wallet-saved-node-unavailable".into()),
            Err(error) => return Err(error),
        }
    }
    profile["savedCatalog"] = next.node_catalog();
    *active = Some(next);
    Ok(profile)
}

fn restore(core: &mut Workspace, name: String, path: PathBuf, secret: &[u8]) -> RunResult<Value> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let envelope = STANDARD.encode(cairn_rust::rpc::bounded(&path, 4096)?);
    core.execute(
        json!({"op":"restore-wallet","name":name,"envelope":envelope}),
        secret,
    )
}

fn with_network<T>(
    current: &mut Workspace,
    base: &std::path::Path,
    network: &str,
    operate: impl FnOnce(&mut Workspace) -> RunResult<T>,
) -> RunResult<T> {
    if current.network().name() == network {
        operate(current)
    } else {
        operate(&mut Workspace::open(base, network, true)?)
    }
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
    let month = &utc.month().to_string()[..3];
    let day = utc.day();
    Some(if with_time {
        format!("{month} {day} · {:02}:{:02}", utc.hour(), utc.minute())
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
    use cairn_rust::{consensus::Network, wallet};

    #[test]
    fn directory_selection_for_another_network_preserves_the_unlocked_workspace() -> RunResult<()> {
        let id = hex::encode(wallet::random::<12>()?);
        let base = std::env::temp_dir().join(format!("cairn-directory-target-{id}"));
        let folder = base.join("mainnet-wallets");
        std::fs::create_dir_all(&folder)?;
        let mut active = None;
        let call = |operation: Value| Command::Call(operation, Zeroizing::default());
        let password = b"Isolated directory regression";
        perform(&base, &mut active, Command::Open("regtest".into()))?;
        for operation in [
            json!({"op":"create-wallet","name":"Regtest wallet"}),
            json!({"op":"unlock"}),
        ] {
            perform(
                &base,
                &mut active,
                Command::Call(operation, Zeroizing::new(password.to_vec())),
            )?;
        }
        let before = perform(&base, &mut active, call(json!({"op":"workspace"})))?;
        assert_eq!(before["locked"], false);
        assert!(before["address"].is_string());
        let edit = |action| Command::WalletDirectory("mainnet".into(), action);
        let original = perform(&base, &mut active, edit(WalletDirectoryAction::Read))?;
        assert_eq!(original["network"], "mainnet");
        let saved = perform(
            &base,
            &mut active,
            edit(WalletDirectoryAction::Set(folder.clone())),
        )?;
        assert_eq!(
            saved["walletDirectory"],
            folder.canonicalize()?.to_string_lossy().as_ref()
        );
        let persisted = perform(&base, &mut active, edit(WalletDirectoryAction::Read))?;
        assert_eq!(persisted["walletDirectory"], saved["walletDirectory"]);
        let reset = perform(&base, &mut active, edit(WalletDirectoryAction::Reset))?;
        assert_eq!(reset["walletDirectory"], original["walletDirectory"]);
        assert_eq!(
            perform(&base, &mut active, call(json!({"op":"workspace"})))?,
            before
        );
        Ok(())
    }

    #[test]
    fn status_catalog_is_collected_only_when_requested() -> RunResult<()> {
        let id = hex::encode(wallet::random::<12>()?);
        let base = std::env::temp_dir().join(format!("cairn-status-{id}"));
        let mut active = None;
        perform(&base, &mut active, Command::Open("regtest".into()))?;
        let lean = perform(&base, &mut active, Command::NodeStatus { catalog: false })?;
        let mut full = perform(&base, &mut active, Command::NodeStatus { catalog: true })?;
        assert!(lean.get("savedCatalog").is_none());
        assert!(
            full.as_object_mut()
                .unwrap()
                .remove("savedCatalog")
                .unwrap()["nodes"]
                .is_array()
        );
        assert_eq!(lean, full);
        Ok(())
    }

    #[test]
    fn figures_keep_exact_grains_and_missing_amounts_are_visible() {
        assert_eq!(format_amount(Some("42507318649275")), "425,073.18649275");
        assert_eq!(format_amount(Some("-64725100365")), "−647.25100365");
        assert_eq!(format_amount(Some("1000")), "0.00001");
        assert_eq!(format_amount(Some("0")), "0.00");
        assert_eq!(format_amount(Some("3700000000000000")), "37,000,000.00");
        assert_eq!(format_amount(None), "—");
    }

    #[test]
    fn renaming_a_stopped_node_is_scoped_to_its_network_and_persists() -> RunResult<()> {
        use cairn_rust::store::{DEFAULT_DISK, Store};

        let id = hex::encode(wallet::random::<12>()?);
        let base = std::env::temp_dir().join(format!("cairn-rename-{id}"));
        for network in ["testnet", "regtest"] {
            let net = Network::named(network)?;
            let profile = base.join(net.storage_name()).join("node-v2");
            drop(Store::open(&profile, net, None, DEFAULT_DISK)?);
        }
        let mut active = None;
        let before = perform(&base, &mut active, Command::Open("testnet".into()))?;
        let original_node = before["nodes"][0].clone();
        assert_eq!(original_node["id"], "desktop");

        let error = perform(
            &base,
            &mut active,
            Command::RenameNode("desktop".into(), "regtest".into(), " ".into()),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "name-length-or-character");
        let result = perform(
            &base,
            &mut active,
            Command::RenameNode("desktop".into(), "regtest".into(), "  Regtest lab  ".into()),
        )?;
        assert_eq!(result["name"], "Regtest lab");
        let catalog = result["savedCatalog"]["nodes"]
            .as_array()
            .ok_or("catalog-missing")?;
        assert!(catalog.iter().any(|row| row["id"] == "desktop"
            && row["network"] == "regtest"
            && row["name"] == "Regtest lab"
            && row["state"] == "stopped"
            && row["active"] == false));
        let workspace = active.as_mut().ok_or("workspace-missing")?;
        assert_eq!(workspace.network().name(), "testnet");
        assert_eq!(
            workspace.execute(json!({"op":"workspace"}), &[])?["nodes"][0],
            original_node
        );
        let mut reopened = Workspace::open(&base, "regtest", true)?;
        assert_eq!(
            reopened.execute(json!({"op":"workspace"}), &[])?["nodes"][0]["name"],
            "Regtest lab"
        );
        Ok(())
    }

    #[test]
    fn missing_destination_wallet_opens_options_without_changing_the_current_session()
    -> RunResult<()> {
        let id = u64::from_be_bytes(wallet::random()?);
        let base = std::env::temp_dir().join(format!("cairn-moved-wallet-{id}"));
        let password = b"Disposable moved wallet test";
        let net = Network::named("mainnet")?;
        let folder = base.join("wallets");
        let original_file = folder.join("Moved wallet.wallet");
        let still_present = folder.join("Available wallet.wallet");
        std::fs::create_dir_all(&folder)?;
        let usable_address = wallet::create(&still_present, net, password)?;
        wallet::create(&original_file, net, password)?;
        let mut candidate = Workspace::open(&base, "mainnet", true)?;
        let catalog = candidate.set_wallet_directory(&folder)?;
        let available = &catalog["wallets"][0];
        let moved = &catalog["wallets"][1];
        candidate.execute(json!({"op":"select-wallet","id":moved["id"]}), &[])?;
        let node_path = base.join("saved-mainnet");
        drop(cairn_rust::store::Store::open(
            &node_path,
            net,
            None,
            cairn_rust::store::DEFAULT_DISK,
        )?);
        drop(candidate);
        std::fs::rename(&original_file, base.join("moved-but-preserved.wallet"))?;

        let mut active = None;
        perform(&base, &mut active, Command::Open("testnet".into()))?;
        perform(
            &base,
            &mut active,
            Command::Call(
                json!({"op":"create-wallet","name":"Source wallet"}),
                Zeroizing::new(password.to_vec()),
            ),
        )?;
        let current = perform(
            &base,
            &mut active,
            Command::Call(json!({"op":"unlock"}), Zeroizing::new(password.to_vec())),
        )?;
        let catalog = perform(
            &base,
            &mut active,
            Command::SaveLocalProfile("Other network node".into(), node_path),
        )?;
        let saved_node = catalog["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Other network node")
            .unwrap();
        assert_eq!(saved_node["state"], "stopped");
        assert_eq!(saved_node["active"], false);
        assert_eq!(catalog["walletSetup"]["network"], "mainnet");
        assert_eq!(
            catalog["walletSetup"]["wallets"],
            json!([{"id":available["id"],"name":"Available wallet"}])
        );
        let node_id = str_field(saved_node, "id").to_owned();

        let prompt = perform(
            &base,
            &mut active,
            Command::UseNode(node_id.clone(), "mainnet".into()),
        )?;
        assert_eq!(prompt["setupRequired"], true);
        assert_eq!(prompt["network"], "mainnet");
        assert_eq!(prompt["node"], node_id);
        assert_eq!(
            prompt["wallets"],
            json!([{"id":available["id"],"name":"Available wallet"}])
        );
        let unchanged = perform(
            &base,
            &mut active,
            Command::Call(json!({"op":"workspace"}), Zeroizing::default()),
        )?;
        assert_eq!(unchanged["network"], "testnet");
        assert_eq!(unchanged["address"], current["address"]);
        assert_eq!(unchanged["locked"], false);

        let error = perform(
            &base,
            &mut active,
            Command::SwitchNetwork(
                "mainnet".into(),
                Some(node_id),
                Some(Box::new(Command::Call(
                    json!({"op":"select-wallet","id":moved["id"]}),
                    Zeroizing::default(),
                ))),
            ),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "wallet-file-missing");
        assert_eq!(active.as_ref().unwrap().network().name(), "testnet");

        let result = perform(
            &base,
            &mut active,
            Command::SaveNodeWallet(
                "mainnet".into(),
                Box::new(Command::Call(
                    json!({"op":"select-wallet","id":available["id"]}),
                    Zeroizing::default(),
                )),
            ),
        )?;
        assert_eq!(result["network"], "mainnet");
        let unchanged = perform(
            &base,
            &mut active,
            Command::Call(json!({"op":"workspace"}), Zeroizing::default()),
        )?;
        assert_eq!(unchanged["network"], "testnet");
        assert_eq!(unchanged["address"], current["address"]);
        assert_eq!(unchanged["locked"], false);

        let selected = perform(
            &base,
            &mut active,
            Command::SwitchNetwork("mainnet".into(), None, None),
        )?;
        assert_eq!(selected["locked"], true);
        assert_eq!(selected["network"], "mainnet");
        let unlocked = perform(
            &base,
            &mut active,
            Command::Call(json!({"op":"unlock"}), Zeroizing::new(password.to_vec())),
        )?;
        assert_eq!(unlocked["address"], usable_address);
        assert!(base.join("moved-but-preserved.wallet").is_file());
        Ok(())
    }

    #[test]
    fn a_network_switch_waits_for_a_valid_wallet_and_preserves_the_active_session() -> RunResult<()>
    {
        let id = u64::from_be_bytes(wallet::random()?);
        let base = std::env::temp_dir().join(format!("cairn-switch-wallet-{id}"));
        let password = b"Disposable setup password";
        let mut active = None;
        perform(&base, &mut active, Command::Open("testnet".into()))?;
        perform(
            &base,
            &mut active,
            Command::Call(
                json!({"op":"create-wallet","name":"Original"}),
                Zeroizing::new(password.to_vec()),
            ),
        )?;
        let original = perform(
            &base,
            &mut active,
            Command::Call(json!({"op":"unlock"}), Zeroizing::new(password.to_vec())),
        )?;
        let prompt = perform(
            &base,
            &mut active,
            Command::SwitchNetwork("regtest".into(), None, None),
        )?;
        assert_eq!(
            prompt,
            json!({"setupRequired":true,"network":"regtest","node":null,"wallets":[]})
        );
        let unchanged = perform(
            &base,
            &mut active,
            Command::Call(json!({"op":"workspace"}), Zeroizing::default()),
        )?;
        assert_eq!(unchanged["network"], "testnet");
        assert_eq!(unchanged["address"], original["address"]);
        assert_eq!(unchanged["locked"], false);

        let backup = base.join("disposable.wallet");
        wallet::create(&backup, Network::named("regtest")?, password)?;
        let restore = |secret: &[u8]| {
            Command::SwitchNetwork(
                "regtest".into(),
                None,
                Some(Box::new(Command::Restore(
                    "Restored".into(),
                    backup.clone(),
                    Zeroizing::new(secret.to_vec()),
                ))),
            )
        };
        assert!(perform(&base, &mut active, restore(b"wrong password")).is_err());
        assert_eq!(active.as_ref().unwrap().network().name(), "testnet");
        let restored = perform(&base, &mut active, restore(password))?;
        assert_eq!(restored["network"], "regtest");
        assert_eq!(restored["hasWallet"], true);
        assert_eq!(restored["locked"], true);
        assert_eq!(restored["name"], "Restored");
        let back = perform(
            &base,
            &mut active,
            Command::SwitchNetwork("testnet".into(), None, None),
        )?;
        assert_eq!(back["walletId"], original["walletId"]);
        assert_eq!(back["network"], "testnet");

        let stopped = base.join("offline-mainnet");
        let mainnet = Network::named("mainnet")?;
        drop(cairn_rust::store::Store::open(
            &stopped,
            mainnet,
            None,
            cairn_rust::store::DEFAULT_DISK,
        )?);
        let mut candidate = Workspace::open(&base, "mainnet", true)?;
        candidate.save_local("Stopped node", &stopped)?;
        let catalog = candidate.node_catalog();
        let node = catalog["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Stopped node")
            .unwrap();
        let result = perform(
            &base,
            &mut active,
            Command::SwitchNetwork(
                "mainnet".into(),
                Some(str_field(node, "id").into()),
                Some(Box::new(Command::Call(
                    json!({"op":"create-wallet","name":"Saved even if offline"}),
                    Zeroizing::new(password.to_vec()),
                ))),
            ),
        );
        assert_eq!(
            result.unwrap_err().to_string(),
            "wallet-saved-node-unavailable"
        );
        assert_eq!(active.as_ref().unwrap().network().name(), "testnet");
        let saved = perform(
            &base,
            &mut active,
            Command::SwitchNetwork("mainnet".into(), None, None),
        )?;
        assert_eq!(saved["name"], "Saved even if offline");
        Ok(())
    }

    #[test]
    fn live_service_reopens_a_previous_wallet_and_clears_it_on_network_switch() -> RunResult<()> {
        let random = u64::from_be_bytes(wallet::random()?);
        let base = std::env::temp_dir().join(format!("cairn-client-compat-{random}"));
        let owner = base.join("regtest-37m");
        std::fs::create_dir_all(&owner)?;
        let previous = owner.join("local.wallet");
        let secret = b"Isolated encrypted client test";
        let address = wallet::create(&previous, Network::named("regtest")?, secret)?;
        let original = std::fs::read(&previous)?;
        let mut state = None;
        let first = perform(&base, &mut state, Command::Open("regtest".into()))?;
        assert_eq!(first["locked"], true);
        assert!(first["address"].is_null());
        let authorized = perform(
            &base,
            &mut state,
            Command::Call(json!({"op":"unlock"}), Zeroizing::new(secret.to_vec())),
        )?;
        assert_eq!(authorized["address"], address);
        let switched = perform(&base, &mut state, Command::Open("testnet".into()))?;
        assert_eq!(switched["network"], "testnet");
        assert_eq!(switched["hasWallet"], false);
        assert!(switched["address"].is_null());
        assert_eq!(std::fs::read(previous)?, original);
        Ok(())
    }
}
