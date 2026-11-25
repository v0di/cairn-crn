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
    Call(Value, Zeroizing<Vec<u8>>),
    Existing(String, PathBuf, Zeroizing<Vec<u8>>),
    Restore(String, PathBuf, Zeroizing<Vec<u8>>),
    Backup(PathBuf, Zeroizing<Vec<u8>>),
    SaveLocalProfile(String, PathBuf),
    StartNode(Box<crate::operator::Launch>),
    ConfigureNode(String, String, String),
    StopNode(String, String),
    RemoveNode(String, String),
    RenameNode(String, String, String),
    UseNode(String, String),
    InspectNode(String, String),
    InviteNode(String, String),
    MiningEndpoint(SyncSender<cairn_rust::rpc::Endpoint>),
}

pub struct Reply {
    pub kind: &'static str,
    pub context: u64,
    pub value: Result<Value, String>,
    pub qr: Option<eframe::egui::ColorImage>,
}

pub struct Service {
    jobs: SyncSender<(&'static str, u64, Command)>,
    pub replies: Receiver<Reply>,
}

impl Service {
    pub fn start(path: PathBuf, ui: eframe::egui::Context) -> Self {
        let (jobs, requests) = mpsc::sync_channel(3);
        let (responses, replies) = mpsc::channel();
        thread::spawn(move || {
            let mut workspace = None;
            while let Ok((kind, context, job)) = requests.recv() {
                let mut qr = None;
                let value = perform(&path, &mut workspace, job)
                    .and_then(|mut value| {
                        if kind == "issue-invitation" {
                            let Value::String(code) = value["invitation"].take() else {
                                return Err("phone-invitation-format".into());
                            };
                            let code = Zeroizing::new(code);
                            qr = Some(crate::qr::encode(&code)?);
                        }
                        Ok(value)
                    })
                    .map_err(|e| wallet_client::public_error(&e.to_string()).to_owned());
                if responses
                    .send(Reply {
                        kind,
                        context,
                        value,
                        qr,
                    })
                    .is_err()
                {
                    break;
                }
                ui.request_repaint();
            }
        });
        Self { jobs, replies }
    }
    pub fn post(&self, kind: &'static str, context: u64, job: Command) -> bool {
        self.jobs.try_send((kind, context, job)).is_ok()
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
        next.select_local_profiles();
        let mut profile = next.execute(json!({"op":"workspace"}), &[])?;
        profile["savedCatalog"] = next.local_node_catalog();
        *active = Some(next);
        return Ok(profile);
    }
    let core = active.as_mut().ok_or("workspace-unavailable")?;
    match job {
        Command::Call(input, secret) => {
            let include_states = matches!(input["op"].as_str(), Some("node-status" | "reconnect"));
            let mut response = core.execute(input, &secret)?;
            if include_states {
                response["savedCatalog"] = core.local_node_catalog();
            }
            Ok(response)
        }
        Command::SaveLocalProfile(name, directory) => {
            let net = store::Store::profile_network(&directory)?;
            with_network(core, path, net.name(), |target| {
                target.save_local(&name, &directory)
            })?;
            Ok(core.local_node_catalog())
        }
        Command::StartNode(launch) => {
            let net = cairn_rust::consensus::Network::named(&launch.network)?;
            let ports = launch.run()?;
            let result = launch.save_settings(ports).and_then(|()| {
                with_network(core, path, &launch.network, |target| {
                    target.save_local(&launch.name, &launch.directory)
                })
            });
            if result.is_err() {
                rpc::stop_profile(&launch.directory, net)
                    .map_err(|_| "node-started-not-attached")?;
                return Err("node-start-registration".into());
            }
            Ok(core.local_node_catalog())
        }
        Command::ConfigureNode(id, name, network) => {
            let directory = with_network(core, path, &network, |target| target.local_profile(&id))?;
            let settings = crate::operator::NodeOptions::saved(&name, directory, &network)?;
            Ok(serde_json::to_value(settings)?)
        }
        Command::StopNode(id, network) => {
            with_network(core, path, &network, |target| target.stop_local_node(&id))?;
            Ok(core.local_node_catalog())
        }
        Command::RemoveNode(id, network) => {
            with_network(core, path, &network, |target| {
                target.execute(json!({"op":"remove-node","id":id}), &[])
            })?;
            let mut profile = core.execute(json!({"op":"workspace"}), &[])?;
            profile["savedCatalog"] = core.local_node_catalog();
            Ok(profile)
        }
        Command::RenameNode(id, network, name) => {
            let name = with_network(core, path, &network, |target| {
                target.local_profile(&id)?;
                target.rename_node(&id, &name)
            })?;
            Ok(
                json!({"id":id,"network":network,"name":name,"savedCatalog":core.local_node_catalog()}),
            )
        }
        Command::UseNode(id, network) => {
            let mut next = if core.network().name() == network {
                None
            } else {
                let mut target = Workspace::open(path, &network, true)?;
                target.select_local_profiles();
                Some(target)
            };
            let target = next.as_mut().unwrap_or(core);
            target.local_profile(&id)?;
            let mut profile = target.execute(json!({"op":"use-node","id":id}), &[])?;
            profile["savedCatalog"] = target.local_node_catalog();
            if let Some(next) = next {
                *active = Some(next);
            }
            Ok(profile)
        }
        Command::InspectNode(id, network) => with_network(core, path, &network, |target| {
            let mut detail = target.local_node_details(&id)?;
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
        Command::InviteNode(id, network) => with_network(core, path, &network, |target| {
            let profile = target.local_profile(&id)?;
            let net = target.network();
            let endpoint = rpc::Endpoint::for_profile(&profile, net)?;
            let mut response = endpoint.call("phone-invite", json!({}))?;
            let code = response["invitation"]
                .as_str()
                .ok_or("phone-invitation-format")?;
            let invitation = cairn_rust::phone::inspect(code, net)?;
            response["address"] = json!(invitation.address);
            response["expires"] = json!(invitation.expires);
            Ok(response)
        }),
        Command::MiningEndpoint(out) => {
            out.try_send(core.local_endpoint()?)
                .map_err(|_| "mining-stopped")?;
            Ok(json!({"started":true}))
        }
        Command::Existing(name, path, secret) => core.open_file(&name, &path, &secret),
        Command::Restore(name, path, secret) => {
            let envelope = STANDARD.encode(rpc::bounded(&path, 4096)?);
            core.execute(
                json!({"op":"restore-wallet","name":name,"envelope":envelope}),
                &secret,
            )
        }
        Command::Backup(path, secret) => {
            let result = core.execute(json!({"op":"backup"}), &secret)?;
            let envelope = result["envelope"].as_str().ok_or("wallet-backup-format")?;
            store::write_new(&path, &STANDARD.decode(envelope)?)?;
            Ok(json!({"saved":true}))
        }
        Command::Open(_) => unreachable!(),
    }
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
    fn figures_keep_exact_grains_and_missing_amounts_are_visible() {
        assert_eq!(format_amount(Some("42507318649275")), "425,073.18649275");
        assert_eq!(format_amount(Some("-64725100365")), "−647.25100365");
        assert_eq!(format_amount(Some("1000")), "0.00001");
        assert_eq!(format_amount(Some("0")), "0.00");
        assert_eq!(format_amount(None), "—");
    }

    #[test]
    fn renaming_a_stopped_node_is_scoped_to_its_network_and_persists() -> RunResult<()> {
        use cairn_rust::store::{DEFAULT_DISK, Store};

        let id = hex::encode(wallet::random::<12>()?);
        let base = std::env::temp_dir().join(format!("cairn-rename-{id}"));
        for network in ["testnet", "regtest"] {
            let profile = base.join(network).join("node-v2");
            drop(Store::open(
                &profile,
                Network::named(network)?,
                None,
                DEFAULT_DISK,
            )?);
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
    fn live_service_reopens_a_previous_wallet_and_clears_it_on_network_switch() -> RunResult<()> {
        let random = u64::from_be_bytes(wallet::random()?);
        let base = std::env::temp_dir().join(format!("cairn-client-compat-{random}"));
        let owner = base.join("regtest");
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
