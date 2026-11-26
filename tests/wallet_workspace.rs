use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
};

use cairn_rust::{
    RunResult,
    consensus::Network,
    node::Engine,
    rpc::Admin,
    store::{DEFAULT_DISK, Store},
    wallet,
    wallet_client::{Workspace, appearance, save_appearance},
};
use serde_json::json;

struct Directory(PathBuf);

impl Directory {
    fn new() -> RunResult<Self> {
        let path = std::env::temp_dir().join(format!(
            "cairn-workspace-{}",
            hex::encode(wallet::random::<12>()?)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct LocalNode {
    engine: Arc<Engine>,
    task: Option<JoinHandle<RunResult<()>>>,
}

impl LocalNode {
    fn start(profile: &Path, net: Network) -> RunResult<Self> {
        let engine = Arc::new(Engine::new(Store::open(profile, net, None, DEFAULT_DISK)?));
        let admin = Admin::bind(profile, net, 0)?;
        let service = engine.clone();
        let task = thread::spawn(move || admin.serve(service));
        Ok(Self {
            engine,
            task: Some(task),
        })
    }
}

impl Drop for LocalNode {
    fn drop(&mut self) {
        self.engine.stop.store(true, Ordering::Release);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

#[test]
fn testnet_workspace_detects_a_late_start_shutdown_and_restart() -> RunResult<()> {
    let root = Directory::new()?;
    let net = Network::named("testnet")?;
    let mut ui = Workspace::open(&root.0, "testnet", true)?;
    let profile = root.0.join("testnet-5m/node-v2");
    assert_eq!(
        ui.execute(json!({"op":"node-status"}), &[])?["problem"],
        "rpc-profile-not-running"
    );
    let first = LocalNode::start(&profile, net)?;
    let status = ui.execute(json!({"op":"node-status"}), &[])?;
    assert_eq!(status["state"], "connected");
    assert_eq!(status["chain"]["network"], "testnet");
    assert_eq!(status["chain"]["nextBlockWork"], "256");
    assert_eq!(
        status["chain"]["nextTarget"],
        hex::encode(net.genesis().target)
    );
    drop(first);
    assert_eq!(
        ui.execute(json!({"op":"reconnect"}), &[])?["state"],
        "disconnected"
    );
    let _restarted = LocalNode::start(&profile, net)?;
    assert_eq!(
        ui.execute(json!({"op":"node-status"}), &[])?["state"],
        "connected"
    );
    let mut wrong = Workspace::open(&root.0, "mainnet", true)?;
    assert_eq!(
        wrong
            .attach_local("Wrong network", &profile)
            .unwrap_err()
            .to_string(),
        "rpc-network-version"
    );
    Ok(())
}

#[test]
fn selecting_an_offline_saved_node_keeps_the_working_connection() -> RunResult<()> {
    let root = Directory::new()?;
    let net = Network::named("testnet")?;
    let first_path = root.0.join("testnet-5m/node-v2");
    let other_path = root.0.join("another-node");
    let _first = LocalNode::start(&first_path, net)?;
    let second = LocalNode::start(&other_path, net)?;
    let mut ui = Workspace::open(&root.0, "testnet", true)?;
    let registered = ui.attach_local("Other node", &other_path)?;
    let other = &registered["nodes"][1]["id"];
    ui.execute(json!({"op":"use-node","id":"desktop"}), &[])?;
    drop(second);
    assert_eq!(
        ui.execute(json!({"op":"use-node","id":other}), &[])
            .unwrap_err()
            .to_string(),
        "rpc-profile-not-running"
    );
    assert_eq!(
        ui.execute(json!({"op":"workspace"}), &[])?["nodes"][0]["active"],
        true
    );
    assert_eq!(
        ui.execute(json!({"op":"node-status"}), &[])?["state"],
        "connected"
    );
    Ok(())
}

#[test]
fn saving_local_profiles_preserves_selection_and_persists_stopped_nodes() -> RunResult<()> {
    let root = Directory::new()?;
    let net = Network::named("testnet")?;
    let active = LocalNode::start(&root.0.join("testnet-5m/node-v2"), net)?;
    let stopped = root.0.join("offline");
    drop(Store::open(&stopped, net, None, DEFAULT_DISK)?);
    let running = root.0.join("running");
    let _running = LocalNode::start(&running, net)?;
    assert_eq!(Store::profile_network(&stopped)?.name(), "testnet");
    assert_eq!(Store::profile_network(&running)?.name(), "testnet");
    let mut ui = Workspace::open(&root.0, "testnet", true)?;
    assert!(ui.save_local("Missing", &root.0).is_err());
    let saved = ui.save_local("Offline", &stopped)?;
    assert_eq!(saved["nodes"][0]["active"], true);
    assert_eq!(saved["nodes"][1]["active"], false);
    assert_eq!(
        ui.saved_local_states()[saved["nodes"][1]["id"].as_str().unwrap()],
        "stopped"
    );
    assert!(!stopped.join("rust-rpc.token").exists());
    assert_eq!(
        ui.save_local("Duplicate", &stopped)?["nodes"],
        saved["nodes"]
    );
    let saved = ui.save_local("Running", &running)?;
    assert_eq!(saved["nodes"][2]["active"], false);
    drop(ui);
    let mut reopened = Workspace::open(&root.0, "testnet", true)?;
    assert_eq!(
        reopened.execute(json!({"op":"workspace"}), &[])?["nodes"],
        saved["nodes"]
    );
    let status = reopened.execute(json!({"op":"node-status"}), &[])?;
    assert_eq!(status["state"], "connected");
    assert_eq!(status["chain"], active.engine.status()?);
    Ok(())
}

#[test]
fn existing_encrypted_wallet_stays_intact_and_requires_its_own_password() -> RunResult<()> {
    let root = Directory::new()?;
    let network = Network::named("regtest")?;
    let legacy_dir = root.0.join("regtest");
    fs::create_dir(&legacy_dir)?;
    let old_file = legacy_dir.join("local.wallet");
    let password = b"Isolated wallet case";
    let address = wallet::create(&old_file, network, password)?;
    let original = fs::read(&old_file)?;
    let mut ui = Workspace::open(&root.0, "regtest", false)?;
    let launch = ui.execute(json!({"op":"workspace"}), &[])?;
    assert_eq!(launch["hasWallet"], true);
    assert_eq!(launch["locked"], true);
    assert!(launch["address"].is_null());
    assert!(
        ui.execute(json!({"op":"unlock"}), b"Wrong fixture secret")
            .is_err()
    );
    assert!(
        ui.execute(json!({"op":"wallet-view","history":false}), &[])
            .is_err()
    );
    assert_eq!(
        ui.execute(json!({"op":"unlock"}), password)?["address"],
        address
    );
    assert!(
        ui.execute(json!({"op":"backup"}), b"Another bad secret")
            .is_err()
    );
    let backup = ui.execute(json!({"op":"backup"}), password)?;
    let recovered = ui.execute(
        json!({"op":"restore-wallet","name":"Recovery test","envelope":backup["envelope"]}),
        password,
    )?;
    assert_eq!(recovered["name"], "Recovery test");
    assert_eq!(recovered["locked"], true);
    assert_eq!(
        ui.execute(json!({"op":"unlock"}), password)?["address"],
        address
    );
    assert_eq!(fs::read(&old_file)?, original);
    let switched = ui.execute(json!({"op":"switch-network","network":"testnet"}), &[])?;
    assert_eq!(switched["network"], "testnet");
    assert_eq!(switched["hasWallet"], false);
    assert!(switched["address"].is_null());
    Ok(())
}

#[test]
fn local_metadata_conflicts_reject_stale_changes_and_keep_external_files() -> RunResult<()> {
    let root = Directory::new()?;
    let external = root.0.join("explicit.wallet");
    let password = b"Independent wallet case";
    let expected = wallet::create(&external, Network::named("regtest")?, password)?;
    let original = fs::read(&external)?;
    let mut one = Workspace::open(&root.0, "regtest", true)?;
    let mut stale = Workspace::open(&root.0, "regtest", true)?;
    let registration = one.open_file("Existing", &external, password)?;
    let id = registration["walletId"].as_str().unwrap();
    assert_eq!(
        one.execute(json!({"op":"unlock"}), password)?["address"],
        expected
    );
    assert_eq!(
        stale
            .open_file("Old window", &external, password)
            .unwrap_err()
            .to_string(),
        "workspace-reopen"
    );
    assert!(
        one.execute(
            json!({"op":"remove-wallet","id":id}),
            b"Wrong removal password"
        )
        .is_err()
    );
    assert_eq!(
        one.execute(json!({"op":"remove-wallet","id":id}), password)?["hasWallet"],
        false
    );
    assert_eq!(
        Workspace::open(&root.0, "regtest", true)?.execute(json!({"op":"workspace"}), &[])?["hasWallet"],
        false
    );
    assert_eq!(fs::read(&external)?, original);
    assert_eq!(appearance(&root.0), "system");
    save_appearance(&root.0, "dark")?;
    assert_eq!(appearance(&root.0), "dark");
    assert!(save_appearance(&root.0, "unknown").is_err());
    assert_eq!(appearance(&root.0), "dark");
    Ok(())
}

#[test]
fn interrupted_broadcast_is_visible_after_restart_only_to_the_unlocked_wallet() -> RunResult<()> {
    let root = Directory::new()?;
    let directory = root.0.join("regtest");
    fs::create_dir(&directory)?;
    let file = directory.join("local.wallet");
    let password = b"Isolated interruption test";
    wallet::create(&file, Network::named("regtest")?, password)?;
    let bytes = b"fixture representing a recorded payment";
    let id = wallet::Intents::open(&file)?.record(bytes)?;
    let sidecar = directory.join("local.wallet.rust-intents");
    fs::write(sidecar.join("broadcast-v1"), id)?;

    let mut app = Workspace::open(&root.0, "regtest", false)?;
    assert!(app.execute(json!({"op":"workspace"}), &[])?["uncertain"].is_null());
    assert_eq!(
        app.execute(json!({"op":"unlock"}), password)?["uncertain"],
        hex::encode(id)
    );
    assert_eq!(
        app.execute(json!({"op":"prepare","address":"unused","amount":"1"}), &[])
            .unwrap_err()
            .to_string(),
        "check-previous-payment"
    );
    assert!(app.execute(json!({"op":"lock"}), &[])?["uncertain"].is_null());
    assert!(
        app.execute(json!({"op":"payment-status","txid":hex::encode(id)}), &[])
            .is_err()
    );
    assert!(sidecar.join("broadcast-v1").is_file());
    Ok(())
}

#[test]
fn encrypted_snapshot_survives_offline_restart_and_rejects_corruption() -> RunResult<()> {
    use cairn_rust::{
        codec::{HEADER_BYTES, Header},
        consensus::scan,
    };

    let root = Directory::new()?;
    let net = Network::named("regtest")?;
    let chain = LocalNode::start(&root.0.join(net.storage_name()).join("node-v2"), net)?;
    let password = b"synthetic cache test wallet password";
    let mut ui = Workspace::open(&root.0, net.name(), true)?;
    let created = ui.execute(
        json!({"op":"create-wallet","name":"Snapshot test"}),
        password,
    )?;
    let cache = root.0.join(net.storage_name()).join(format!(
        "view-{}.cache",
        created["walletId"].as_str().unwrap()
    ));
    let open = ui.execute(json!({"op":"unlock"}), password)?;
    let owner = wallet::decode_address(net, open["address"].as_str().unwrap())?;
    for _ in 0..4 {
        let mut raw = chain.engine.template(owner, None)?;
        let mut header = Header::decode(&raw[..HEADER_BYTES])?;
        header.nonce = scan(&header, 100_000)?
            .solution
            .ok_or("test-no-solution")?
            .0;
        raw[..HEADER_BYTES].copy_from_slice(&header.encode());
        assert!(chain.engine.submit_block(&raw)?.selected);
    }
    let live = ui.execute(json!({"op":"wallet-view","history":true}), &[])?;
    // At height four, outputs from heights one and two can be spent in block five.
    assert_eq!(live["balance"]["spendable"], "10000000000");
    let encrypted = fs::read(&cache)?;
    assert!(!encrypted.windows(10).any(|bytes| bytes == b"\"spendable"));
    drop(ui);
    drop(chain);

    let mut offline = Workspace::open(&root.0, net.name(), true)?;
    assert!(
        offline
            .execute(json!({"op":"wallet-view","history":true}), &[])
            .is_err()
    );
    assert!(
        offline
            .execute(json!({"op":"unlock"}), b"wrong password for test only")
            .is_err()
    );
    assert!(offline.execute(json!({"op":"workspace"}), &[])?["cachedView"].is_null());
    let open = offline.execute(json!({"op":"unlock"}), password)?;
    assert_eq!(open["cachedView"]["balance"], live["balance"]);
    assert_eq!(open["cachedView"]["history"], live["history"]);
    assert!(open["cachedView"]["cachedAt"].is_u64());
    assert!(
        offline
            .execute(
                json!({"op":"prepare","address":open["address"],"amount":"1"}),
                &[]
            )
            .is_err()
    );

    offline.execute(json!({"op":"lock"}), &[])?;
    let alternate = offline.execute(json!({"op":"create-wallet","name":"Alternate"}), password)?;
    assert!(offline.execute(json!({"op":"unlock"}), password)?["cachedView"].is_null());
    offline.execute(json!({"op":"select-wallet","id":created["walletId"]}), &[])?;
    assert_ne!(created["walletId"], alternate["walletId"]);
    let mut corrupt = encrypted;
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&cache, &corrupt)?;
    assert!(offline.execute(json!({"op":"unlock"}), password)?["cachedView"].is_null());
    Ok(())
}
