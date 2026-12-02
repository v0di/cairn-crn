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
    let profile = root.0.join("testnet-37m/node-v2");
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
fn catalog_treats_both_storage_modes_as_local_without_rewriting_profiles() -> RunResult<()> {
    let root = Directory::new()?;
    let net = Network::named("regtest")?;
    let full = root.0.join("archive");
    let pruned = root.0.join("pruned");
    drop(Store::open(&full, net, None, DEFAULT_DISK)?);
    drop(Store::open(&pruned, net, Some(12), DEFAULT_DISK)?);
    let original = fs::read(pruned.join("chain.redb"))?;
    let mut wallet = Workspace::open(&root.0, "regtest", true)?;
    wallet.save_local("Archive", &full)?;
    wallet.save_local("Pruned", &pruned)?;
    let catalog = wallet.node_catalog();
    assert_eq!(catalog["nodes"][0]["nodeType"], "local");
    assert_eq!(catalog["nodes"][1]["nodeType"], "local");
    assert_eq!(fs::read(pruned.join("chain.redb"))?, original);
    fs::write(pruned.join("chain.redb"), &original[..128])?;
    assert!(Store::profile_network(&pruned).is_err());
    assert_eq!(wallet.node_catalog()["nodes"][1]["nodeType"], "local");
    assert_eq!(fs::read(pruned.join("chain.redb"))?, &original[..128]);
    Ok(())
}

#[test]
fn selecting_an_offline_saved_node_keeps_the_working_connection() -> RunResult<()> {
    let root = Directory::new()?;
    let net = Network::named("testnet")?;
    let first_path = root.0.join("testnet-37m/node-v2");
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
    let active = LocalNode::start(&root.0.join("testnet-37m/node-v2"), net)?;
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
    let legacy_dir = root.0.join("regtest-37m");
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
    let restore =
        json!({"op":"restore-wallet","name":"Recovery test","envelope":backup["envelope"]});
    assert_eq!(
        ui.execute(restore.clone(), password)
            .unwrap_err()
            .to_string(),
        "wallet-already-listed"
    );
    let mut fresh = Workspace::open(&root.0.join("fresh"), "regtest", false)?;
    let recovered = fresh.execute(restore, password)?;
    assert_eq!(recovered["name"], "Recovery test");
    assert_eq!(recovered["locked"], true);
    assert_eq!(
        fresh.execute(json!({"op":"unlock"}), password)?["address"],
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
fn discovery_rename_backup_delete_and_restore_preserve_the_wallet_identity() -> RunResult<()> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let root = Directory::new()?;
    let selected = root.0.join("chosen");
    fs::create_dir(&selected)?;
    let external = selected.join("Original.wallet");
    let unrelated = selected.join("Unrelated.wallet");
    let backup = root.0.join("Unrelated-to-the-catalog.wallet");
    let password = b"Independent wallet case";
    let net = Network::named("regtest")?;
    let expected = wallet::create(&external, net, password)?;
    let other = wallet::create(&unrelated, net, b"Another password for another wallet")?;
    let original = fs::read(&external)?;
    let other_bytes = fs::read(&unrelated)?;
    fs::write(selected.join("broken.wallet"), b"invalid wallet file")?;
    wallet::create(
        &selected.join("other-network.wallet"),
        Network::named("testnet")?,
        password,
    )?;

    let mut ui = Workspace::open(&root.0, "regtest", true)?;
    let mut stale = Workspace::open(&root.0, "regtest", true)?;
    let catalog = ui.set_wallet_directory(&selected)?;
    assert_eq!(catalog["wallets"].as_array().unwrap().len(), 2);
    let row = catalog["wallets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["address"] == expected)
        .unwrap();
    let id = &row["id"];
    let delete = json!({"op":"remove-wallet","id":id,"address":expected,"fileRef":row["fileRef"]});
    assert!(catalog["locked"] == true && catalog["address"].is_null());
    assert_eq!(
        stale
            .set_wallet_directory(&selected)
            .unwrap_err()
            .to_string(),
        "workspace-reopen"
    );

    let named = ui.execute(json!({"op":"rename-wallet","id":id,"name":"Savings"}), &[])?;
    assert_eq!(named["wallets"][0]["name"], "Savings");
    assert_eq!(fs::read(&external)?, original);
    let mut ui = Workspace::open(&root.0, "regtest", true)?;
    assert_eq!(
        ui.execute(json!({"op":"workspace"}), &[])?["wallets"][0]["name"],
        "Savings"
    );
    ui.execute(json!({"op":"select-wallet","id":id}), &[])?;
    assert_eq!(
        ui.execute(json!({"op":"unlock"}), password)?["address"],
        expected
    );

    let response = ui.execute(json!({"op":"backup","id":id}), password)?;
    fs::write(
        &backup,
        STANDARD.decode(response["envelope"].as_str().unwrap())?,
    )?;
    assert_eq!(fs::read(&backup)?, original);
    let restore =
        json!({"op":"restore-wallet","name":"Recovered savings","envelope":response["envelope"]});
    assert_eq!(
        ui.execute(restore.clone(), password)
            .unwrap_err()
            .to_string(),
        "wallet-already-listed"
    );
    assert!(
        ui.execute(delete.clone(), b"Wrong removal password")
            .is_err()
    );
    assert_eq!(fs::read(&external)?, original);

    let duplicate = selected.join("Duplicate.wallet");
    fs::copy(&external, &duplicate)?;
    let duplicate_row = {
        std::thread::sleep(std::time::Duration::from_millis(2050));
        let catalog = ui.execute(json!({"op":"workspace"}), &[])?;
        assert_eq!(catalog["wallets"].as_array().unwrap().len(), 2);
        catalog["wallets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["address"] == expected)
            .unwrap()
            .clone()
    };
    let duplicate_delete =
        json!({"op":"remove-wallet","id":id,"address":expected,"fileRef":duplicate_row["fileRef"]});
    assert_eq!(
        ui.execute(duplicate_delete, password)
            .unwrap_err()
            .to_string(),
        "wallet-delete-duplicate"
    );
    fs::remove_file(duplicate)?;

    let moved = selected.join("Moved.wallet");
    fs::rename(&external, &moved)?;
    assert_eq!(
        ui.execute(delete.clone(), password)
            .unwrap_err()
            .to_string(),
        "wallet-file-changed"
    );
    assert_eq!(fs::read(&moved)?, original);
    fs::rename(&moved, &external)?;

    let guard = fs::OpenOptions::new()
        .write(true)
        .open(selected.join(".cairn-wallet-workspace.lock"))?;
    guard.try_lock()?;
    assert_eq!(
        ui.execute(delete.clone(), password)
            .unwrap_err()
            .to_string(),
        "workspace-busy"
    );
    drop(guard);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Allow the password check to open the wallet but deny renaming or deleting it.
        let share_read_write = 1 | 2;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(share_read_write)
            .open(&external)?;
        assert_eq!(
            ui.execute(delete.clone(), password)
                .unwrap_err()
                .to_string(),
            "wallet-delete-filesystem"
        );
        assert_eq!(fs::read(&external)?, original);
        drop(held);
    }
    let remaining = ui.execute(delete, password)?;
    assert!(!external.exists());
    assert_eq!(remaining["wallets"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["wallets"][0]["address"], other);
    assert_eq!(fs::read(&unrelated)?, other_bytes);
    assert_eq!(fs::read(&backup)?, original);
    assert_eq!(
        ui.execute(restore, password)?["wallets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        ui.execute(json!({"op":"unlock"}), password)?["address"],
        expected
    );

    fs::remove_file(&unrelated)?;
    std::thread::sleep(std::time::Duration::from_millis(2050));
    assert_eq!(
        ui.execute(json!({"op":"workspace"}), &[])?["wallets"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let reset = ui.execute(json!({"op":"default-wallet-directory"}), &[])?;
    assert_eq!(reset["hasWallet"], false);
    assert_eq!(appearance(&root.0), "system");
    save_appearance(&root.0, "dark")?;
    assert_eq!(appearance(&root.0), "dark");
    assert!(save_appearance(&root.0, "unknown").is_err());
    Ok(())
}

#[test]
fn interrupted_broadcast_is_visible_after_restart_only_to_the_unlocked_wallet() -> RunResult<()> {
    let root = Directory::new()?;
    let directory = root.0.join("regtest-37m");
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
