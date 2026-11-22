use std::{fs, path::PathBuf};

use cairn_rust::{
    RunResult,
    consensus::Network,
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
