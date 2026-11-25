use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cairn_rust::{
    RunResult,
    codec::{HEADER_BYTES, Header, Outpoint, Tx},
    consensus::{GENESIS_TIME, Network, scan},
    node::Engine,
    phone::{self, Gateway, Pairing, PhoneClient},
    phone_wallet::MobileWallet,
    rpc::{Admin, Endpoint},
    store::{DEFAULT_DISK, Store},
    wallet,
    wallet_client::Workspace,
};
use serde_json::{Value, json};

struct Area(PathBuf);
impl Area {
    fn new() -> RunResult<Self> {
        let area = std::env::temp_dir().join(format!(
            "cairn-phone-{}",
            hex::encode(wallet::random::<16>()?)
        ));
        fs::create_dir(&area)?;
        Ok(Self(area))
    }
}
impl Drop for Area {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    engine: Arc<Engine>,
    phone: Arc<Pairing>,
    thread: Option<JoinHandle<RunResult<()>>>,
}
impl Fixture {
    fn new(path: &Path) -> RunResult<Self> {
        Self::on_network(path, Network::named("regtest")?)
    }
    fn on_network(path: &Path, net: Network) -> RunResult<Self> {
        let listener = Gateway::bind("127.0.0.1:0".parse()?, "localhost:0", net)?;
        let phone = listener.pairing();
        let engine = Arc::new(Engine::new(Store::open(path, net, None, DEFAULT_DISK)?));
        let node = engine.clone();
        let task = thread::spawn(move || listener.serve(node));
        Ok(Self {
            engine,
            phone,
            thread: Some(task),
        })
    }
    fn mine(&self, address: &str, count: u32) -> RunResult<()> {
        let net = self.engine.store.net;
        let public = wallet::decode_address(net, address)?;
        for _ in 0..count {
            let height = self.engine.store.tip()?.1.height + 1;
            let mut block = self
                .engine
                .template(public, Some(GENESIS_TIME + u64::from(height) * 10))?;
            let mut header = Header::decode(&block[..HEADER_BYTES])?;
            header.nonce = scan(&header, 5000)?.solution.ok_or("test-nonce")?.0;
            block[..HEADER_BYTES].copy_from_slice(&header.encode());
            assert!(self.engine.submit_block(&block)?.selected);
        }
        Ok(())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.engine.stop.store(true, Ordering::Release);
        if let Some(task) = self.thread.take() {
            let _ = task.join();
        }
    }
}

fn call(wallet: &mut MobileWallet, request: Value, password: &[u8]) -> RunResult<Value> {
    wallet.dispatch(&serde_json::to_vec(&request)?, password)
}

fn edit_invite(encoded: &str, edit: impl FnOnce(&mut Value)) -> RunResult<String> {
    let raw = URL_SAFE_NO_PAD.decode(
        encoded
            .strip_prefix("cairn-wallet:1:")
            .ok_or("test-invite")?,
    )?;
    let mut value = serde_json::from_slice(&raw)?;
    edit(&mut value);
    Ok("cairn-wallet:1:".to_owned() + &URL_SAFE_NO_PAD.encode(serde_json::to_vec(&value)?))
}

#[test]
fn concurrent_connections_consume_one_invitation_once() -> RunResult<()> {
    let temp = Area::new()?;
    let fixture = Fixture::new(&temp.0.join("node"))?;
    let net = fixture.engine.store.net;
    for _ in 0..12 {
        let invitation = fixture.phone.issue()?;
        let start = std::sync::Barrier::new(2);
        let results = thread::scope(|scope| {
            let enroll = || {
                start.wait();
                PhoneClient::pair(&invitation, net)
            };
            let first = scope.spawn(enroll);
            let second = enroll();
            (first.join().map_err(|_| "pairing test worker"), second)
        });
        match (results.0?, results.1) {
            (Ok(client), Err(error)) | (Err(error), Ok(client)) => {
                assert_eq!(error.to_string(), "phone-invitation-invalid");
                assert_eq!(client.call("status", json!({}))?["height"], 0);
            }
            _ => return Err("invitation must produce exactly one authenticated session".into()),
        }
    }
    assert_eq!(
        fixture.phone.devices()?["devices"].as_array().map(Vec::len),
        Some(12)
    );
    Ok(())
}

#[test]
fn phone_pairing_tolerates_delayed_tls_handshake() -> RunResult<()> {
    let temp = Area::new()?;
    let net = Network::named("regtest")?;
    let gateway = Gateway::bind("127.0.0.1:0".parse()?, "127.0.0.1:0", net)?;
    let phone = gateway.pairing();
    let invitation = phone.issue()?;
    let engine = Arc::new(Engine::new(Store::open(
        &temp.0.join("node"),
        net,
        None,
        DEFAULT_DISK,
    )?));
    let server = engine.clone();
    let thread = thread::spawn(move || {
        // The listener is already bound. TCP connects immediately, but TLS is delayed.
        thread::sleep(std::time::Duration::from_millis(750));
        gateway.serve(server)
    });
    let _fixture = Fixture {
        engine,
        phone,
        thread: Some(thread),
    };
    let client = PhoneClient::pair(&invitation, net)?;
    assert_eq!(client.call("status", json!({}))?["height"], 0);
    Ok(())
}

#[test]
fn testnet_wallet_pairs_and_reconnects_with_an_explicit_testnet_invitation() -> RunResult<()> {
    let temp = Area::new()?;
    let net = Network::named("testnet")?;
    let fixture = Fixture::on_network(&temp.0.join("node"), net)?;
    let directory = temp.0.join("workspace");
    let mut client = Workspace::open(&directory, "testnet", false)?;
    assert_eq!(
        client.execute(json!({"op":"reconnect"}), &[])?["state"],
        "unconfigured"
    );
    let invitation = fixture.phone.issue()?;
    let mut mainnet = Workspace::open(&directory, "mainnet", false)?;
    let request = json!({"op":"pair-node","name":"Testnet node","invitation":invitation});
    assert_eq!(
        mainnet
            .execute(request.clone(), &[])
            .unwrap_err()
            .to_string(),
        "phone-invitation-network"
    );
    let preview = mainnet.execute(
        json!({"op":"preview-invitation","invitation":invitation}),
        &[],
    )?;
    assert_eq!(preview["network"], "testnet");
    assert!(
        preview["fingerprint"]
            .as_str()
            .is_some_and(|value| value.len() == 64)
    );
    assert_eq!(
        mainnet.execute(json!({"op":"workspace"}), &[])?["nodes"],
        json!([])
    );
    client.execute(request, &[])?;
    // Pairing to a closed port reports a transport failure and keeps the active node.
    let unused = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = unused.local_addr()?.to_string();
    drop(unused);
    let unreachable = edit_invite(&fixture.phone.issue()?, |value| {
        value["address"] = json!(address);
    })?;
    let before = client.execute(json!({"op":"workspace"}), &[])?["nodes"].clone();
    let error = client
        .execute(
            json!({"op":"pair-node","name":"Unavailable node","invitation":unreachable}),
            &[],
        )
        .unwrap_err();
    // Some Windows configurations silently drop packets to a closed port.
    assert!(matches!(
        error.to_string().as_str(),
        "phone-port-refused" | "phone-connect-timeout"
    ));
    assert_eq!(
        client.execute(json!({"op":"workspace"}), &[])?["nodes"],
        before
    );
    assert_eq!(
        client.execute(json!({"op":"reconnect"}), &[])?["state"],
        "connected"
    );
    drop(client);
    let mut reopened = Workspace::open(&directory, "testnet", false)?;
    let status = reopened.execute(json!({"op":"reconnect"}), &[])?;
    assert_eq!(status["state"], "connected");
    assert_eq!(status["chain"]["network"], "testnet");
    Ok(())
}

#[test]
fn workspace_pairs_and_authorizes_an_exact_payment_through_the_existing_gateway() -> RunResult<()> {
    let temp = Area::new()?;
    let fixture = Fixture::new(&temp.0.join("node"))?;
    let directory = temp.0.join("workspace");
    let mut client = Workspace::open(&directory, "regtest", false)?;
    let password = b"Isolated workspace node";
    let created = client.execute(
        json!({"op":"create-wallet","name":"Gateway test"}),
        password,
    )?;
    assert_eq!(created["locked"], true);
    let active = client.execute(json!({"op":"unlock"}), password)?;
    let address = active["address"].as_str().ok_or("test-address")?;
    fixture.mine(address, 8)?;
    let invitation = fixture.phone.issue()?;
    let details = client.execute(
        json!({"op":"inspect-invitation","invitation":invitation}),
        &[],
    )?;
    assert_eq!(details["network"], "regtest");
    assert!(details["fingerprint"].is_string());
    let paired = client.execute(
        json!({"op":"pair-node","name":"Regtest node","invitation":invitation}),
        &[],
    )?;
    let node = &paired["nodes"][0]["id"];
    let tested = client.execute(json!({"op":"test-node","id":node}), &[])?;
    assert_eq!(tested["network"], "regtest");
    let view = client.execute(json!({"op":"wallet-view","history":true}), &[])?;
    assert_eq!(view["history"]["entries"][0]["time"], GENESIS_TIME + 80);
    let recipient = wallet::address(fixture.engine.store.net, [45; 32])?;
    let draft = json!({"op":"prepare","address":recipient,"amount":"1.00000001"});
    let reviewed = client.execute(draft, &[])?;
    assert_eq!(reviewed["amount"], "100000001");
    assert_eq!(
        reviewed["total"],
        (100_000_001 + wallet::MIN_FEE).to_string()
    );
    let rejected = client.execute(
        json!({"op":"send","approval":reviewed["approval"]}),
        b"incorrect-password",
    );
    assert_eq!(
        rejected.unwrap_err().to_string(),
        "wallet-authentication-failed"
    );
    let result = client.execute(
        json!({"op":"send","approval":reviewed["approval"]}),
        password,
    )?;
    assert!(result["uncertain"].is_null());
    assert_eq!(
        client
            .execute(
                json!({"op":"send","approval":reviewed["approval"]}),
                password
            )
            .unwrap_err()
            .to_string(),
        "payment-review-expired"
    );
    let id = &result["txid"];
    assert_eq!(
        client.execute(json!({"op":"payment-status","txid":id}), &[])?["state"],
        "mempool"
    );
    fixture.mine(address, 1)?;
    assert_eq!(
        client.execute(json!({"op":"payment-status","txid":id}), &[])?["state"],
        "confirmed"
    );
    let mut restarted = Workspace::open(&directory, "regtest", false)?;
    assert_eq!(
        restarted.execute(json!({"op":"workspace"}), &[])?["locked"],
        true
    );
    assert_eq!(
        restarted.execute(json!({"op":"unlock"}), password)?["address"],
        address
    );
    Ok(())
}

#[test]
fn transfer_separates_the_input_limit_from_insufficient_funds() -> RunResult<()> {
    use std::collections::BTreeSet;

    const CRN: u64 = 100_000_000;
    let temp = Area::new()?;
    let fixture = Fixture::new(&temp.0.join("node"))?;
    let net = fixture.engine.store.net;
    let mut mobile = MobileWallet::open(&temp.0.join("wallet"), "regtest")?;
    let wallet = call(
        &mut mobile,
        json!({"op":"create"}),
        b"Isolated funding fixture",
    )?;
    let source = wallet["address"].as_str().ok_or("test-address")?;
    let owner = wallet::decode_address(net, source)?;
    let destination = wallet::address(net, [45; 32])?;
    fixture.mine(source, 134)?;
    let admin = Admin::bind(&temp.0, net, 0)?;
    let engine = fixture.engine.clone();
    let server = thread::spawn(move || admin.serve(engine));
    let checks = (|| {
        call(
            &mut mobile,
            json!({"op":"pair","invitation":fixture.phone.issue()?}),
            &[],
        )?;
        let split = call(
            &mut mobile,
            json!({"op":"prepare","address":destination,"amount":"6400"}),
            &[],
        )?;
        assert_eq!(split["funding"]["singlePayment"], "640000000000");
        assert_eq!(split["funding"]["maxInputs"], 128);
        assert!(split.get("approval").is_none());
        let shortfall = call(
            &mut mobile,
            json!({"op":"prepare","address":destination,"amount":"6700"}),
            &[],
        )?;
        assert!(shortfall["funding"]["singlePayment"].is_null());
        assert!(shortfall["funding"]["available"].is_string());
        assert!(shortfall.get("approval").is_none());
        assert_eq!(
            call(
                &mut mobile,
                json!({"op":"send","approval":"00000000000000000000000000000000"}),
                &[]
            )
            .unwrap_err()
            .to_string(),
            "payment-review-expired"
        );
        let endpoint = Endpoint::for_profile(&temp.0, net)?;
        let fee = wallet::MIN_FEE;
        let max = 128 * 50 * CRN;
        let eligible = endpoint.balance(source)?["spendable"]
            .as_str()
            .ok_or("test-balance")?
            .parse::<u64>()?;
        assert!(eligible > max);
        let error = endpoint
            .prepare(owner, &destination, max, fee, &BTreeSet::new())
            .unwrap_err();
        let info = error
            .downcast_ref::<wallet::FundingError>()
            .expect("funding details");
        assert_eq!(info.input_limit, Some(max));
        assert_eq!(info.available, eligible);
        assert_eq!(info.required, max + fee);
        let error = endpoint
            .prepare(owner, &destination, eligible, fee, &BTreeSet::new())
            .unwrap_err();
        let info = error
            .downcast_ref::<wallet::FundingError>()
            .expect("funding details");
        assert_eq!(info.input_limit, None);
        assert_eq!(info.available, eligible);
        let first = endpoint.call("utxos", json!({"address":source,"page":0}))?;
        let reserved = first["coins"]
            .as_array()
            .unwrap()
            .iter()
            .map(|coin| {
                Ok(Outpoint {
                    id: cairn_rust::hex_array(coin["txid"].as_str().unwrap())?,
                    index: coin["index"].as_u64().unwrap().try_into()?,
                })
            })
            .collect::<RunResult<BTreeSet<_>>>()?;
        let (raw, paid_fee) = endpoint.prepare(owner, &destination, 25 * CRN, fee, &reserved)?;
        let tx = Tx::decode(&raw)?;
        assert_eq!(paid_fee, fee);
        assert_eq!(tx.inputs.len(), 1);
        assert!(!reserved.contains(&tx.inputs[0].point));
        assert_eq!(tx.outputs[0].amount, 25 * CRN);
        Ok(())
    })();
    fixture.engine.stop.store(true, Ordering::Release);
    server.join().map_err(|_| "test-admin-thread")??;
    checks
}

#[test]
fn pairing_rejects_hostname_cert_network_replay_and_revokes_device() -> RunResult<()> {
    let temp = Area::new()?;
    let local = Fixture::new(&temp.0.join("node"))?;
    let other = Fixture::new(&temp.0.join("other-node"))?;
    let net = local.engine.store.net;
    let invite = local.phone.issue()?;
    let preview = phone::inspect(&invite, net)?;
    assert!(preview.address.starts_with("localhost:"));
    assert!(phone::inspect(&invite, Network::named("testnet")?).is_err());
    assert!(phone::inspect(&edit_invite(&invite, |doc| doc["expires"] = json!(1))?, net).is_err());
    let wrong_host = edit_invite(&invite, |doc| {
        doc["address"] = json!(preview.address.replace("localhost", "127.0.0.1"))
    })?;
    assert!(PhoneClient::pair(&wrong_host, net).is_err());
    let other_addr = phone::inspect(&other.phone.issue()?, net)?.address;
    let wrong_cert = edit_invite(&invite, |doc| doc["address"] = json!(other_addr))?;
    assert!(PhoneClient::pair(&wrong_cert, net).is_err());
    let client = PhoneClient::pair(&invite, net)?;
    assert!(PhoneClient::pair(&invite, net).is_err());
    assert_eq!(client.call("status", json!({}))?["height"], 0);
    for control in [
        "shutdown",
        "peers",
        "submit-block",
        "phone-invite",
        "phone-devices",
        "phone-revoke",
        "template",
    ] {
        assert_eq!(
            client.call(control, json!({})).unwrap_err().to_string(),
            "phone-method"
        );
    }
    assert!(local.engine.running());
    let devices = local.phone.devices()?;
    let id = cairn_rust::hex_array(devices["devices"][0]["id"].as_str().ok_or("test-device")?)?;
    assert!(local.phone.revoke(id)?);
    assert_eq!(
        client.call("status", json!({})).unwrap_err().to_string(),
        "phone-authentication"
    );
    let old = local.phone.issue()?;
    let new = local.phone.issue()?;
    assert!(PhoneClient::pair(&old, net).is_err());
    assert!(PhoneClient::pair(&new, net).is_ok());
    Ok(())
}

#[test]
fn phone_pairing_reports_failed_storage_and_can_be_retried() -> RunResult<()> {
    let temp = Area::new()?;
    let node = Fixture::new(&temp.0.join("node"))?;
    let root = temp.0.join("phone");
    let mut phone = MobileWallet::open(&root, "regtest")?;
    let profile = root.join("regtest");
    let token = profile.join("connection.token");
    let password = b"Test-only storage fixture password";
    let receiving = call(&mut phone, json!({"op":"create"}), password)?["address"].clone();
    fs::create_dir(&token)?;
    let error = call(
        &mut phone,
        json!({"op":"pair","invitation":node.phone.issue()?}),
        &[],
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "phone-connection-save");
    assert_eq!(fs::read_dir(&profile)?.count(), 2);
    let wallet = call(&mut phone, json!({"op":"wallet"}), &[])?;
    assert!(wallet["endpoint"].is_null());
    assert_eq!(wallet["address"], receiving);

    fs::remove_dir(&token)?;
    call(
        &mut phone,
        json!({"op":"pair","invitation":node.phone.issue()?}),
        &[],
    )?;
    let mut reopened = MobileWallet::open(&root, "regtest")?;
    let initial = call(&mut reopened, json!({"op":"wallet"}), &[])?;
    assert_eq!(initial["locked"], true);
    assert_eq!(initial["hasWallet"], true);
    assert!(initial["address"].is_null());
    assert!(
        call(
            &mut reopened,
            json!({"op":"unlock"}),
            b"Wrong fixture password"
        )
        .is_err()
    );
    for operation in [
        "balance",
        "history",
        "backup",
        "prepare",
        "send",
        "intents",
        "rebroadcast",
    ] {
        let error = call(&mut reopened, json!({"op":operation}), &[]).unwrap_err();
        assert_eq!(error.to_string(), "wallet-locked", "{operation}");
    }
    assert_eq!(
        call(&mut reopened, json!({"op":"unlock"}), password)?["address"],
        receiving
    );
    let locked = call(&mut reopened, json!({"op":"lock"}), &[])?;
    assert_eq!(locked["locked"], true);
    assert!(locked["address"].is_null());
    assert_eq!(locked["endpoint"], initial["endpoint"]);
    assert_eq!(
        call(&mut reopened, json!({"op":"unlock"}), password)?["address"],
        receiving
    );
    assert_eq!(
        call(&mut reopened, json!({"op":"balance"}), &[])?["spendable"],
        "0"
    );
    Ok(())
}

#[test]
fn phone_wallet_restores_persists_pairing_reviews_sends_and_reads_activity() -> RunResult<()> {
    let temp = Area::new()?;
    let node = Fixture::new(&temp.0.join("node"))?;
    let password = b"Disposal test passphrase";
    let mut alice = MobileWallet::open(&temp.0.join("alice"), "regtest")?;
    call(
        &mut alice,
        json!({"op":"pair","invitation":node.phone.issue()?}),
        &[],
    )?;
    drop(alice);
    let mut alice = MobileWallet::open(&temp.0.join("alice"), "regtest")?;
    let mut bob = MobileWallet::open(&temp.0.join("bob"), "regtest")?;
    let alice_address = call(&mut alice, json!({"op":"create"}), password)?["address"]
        .as_str()
        .ok_or("alice")?
        .to_owned();
    let bob_address = call(&mut bob, json!({"op":"create"}), password)?["address"]
        .as_str()
        .ok_or("bob")?
        .to_owned();
    let backup = call(&mut alice, json!({"op":"backup"}), &[])?;
    let mut restored = MobileWallet::open(&temp.0.join("restored"), "regtest")?;
    assert!(
        call(
            &mut restored,
            json!({"op":"restore","envelope":backup["envelope"]}),
            b"A different test password"
        )
        .is_err()
    );
    assert_eq!(
        call(
            &mut restored,
            json!({"op":"restore","envelope":backup["envelope"]}),
            password
        )?["address"],
        alice_address
    );
    let invite = node.phone.issue()?;
    call(&mut alice, json!({"op":"pair","invitation":invite}), &[])?;
    drop(alice);
    let mut alice = MobileWallet::open(&temp.0.join("alice"), "regtest")?;
    call(&mut alice, json!({"op":"unlock"}), password)?;
    call(
        &mut bob,
        json!({"op":"pair","invitation":node.phone.issue()?}),
        &[],
    )?;
    node.mine(&alice_address, 4)?;
    assert_eq!(
        call(&mut alice, json!({"op":"balance"}), &[])?["spendable"],
        "10000000000"
    );
    let prepared = call(
        &mut alice,
        json!({"op":"prepare","address":bob_address,"amount":"1.25"}),
        &[],
    )?;
    assert_eq!(prepared["address"], bob_address);
    assert_eq!(prepared["amount"], "125000000");
    assert_eq!(prepared["fee"], "1000");
    assert!(
        call(
            &mut alice,
            json!({"op":"send","approval":"00".repeat(16)}),
            password
        )
        .is_err()
    );
    assert!(
        call(
            &mut alice,
            json!({"op":"send","approval":prepared["approval"]}),
            password
        )
        .is_err()
    );
    let prepared = call(
        &mut alice,
        json!({"op":"prepare","address":bob_address,"amount":"1.25"}),
        &[],
    )?;
    let sent = call(
        &mut alice,
        json!({"op":"send","approval":prepared["approval"]}),
        password,
    )?;
    assert!(sent.get("uncertain").is_none());
    let pending = call(&mut bob, json!({"op":"wallet-view","history":true}), &[])?;
    assert_eq!(pending["balance"]["unconfirmed"], "125000000");
    assert_eq!(pending["balance"]["spendable"], "0");
    assert_eq!(pending["history"]["tip"], pending["balance"]["tip"]);
    node.mine(&alice_address, 1)?;
    let bob_history = call(
        &mut bob,
        json!({"op":"history","tip":null,"cursor":null}),
        &[],
    )?;
    assert_eq!(bob_history["entries"][0]["net"], "125000000");
    assert_eq!(bob_history["entries"][0]["txid"], sent["txid"]);
    let confirmed = call(&mut bob, json!({"op":"wallet-view","history":true}), &[])?;
    assert_eq!(confirmed["balance"]["spendable"], "125000000");
    assert_eq!(confirmed["balance"]["unconfirmed"], "0");
    assert_eq!(confirmed["balance"]["height"], 5);
    assert_eq!(confirmed["history"], bob_history);
    let alice_history = call(
        &mut alice,
        json!({"op":"history","tip":null,"cursor":null}),
        &[],
    )?;
    let ordinary = &alice_history["entries"][0];
    assert_eq!(ordinary["net"], "-125001000");
    assert_eq!(ordinary["spent"], "5000000000");
    assert_eq!(ordinary["received"], "4874999000");
    call(&mut bob, json!({"op":"disconnect"}), &[])?;
    assert!(call(&mut bob, json!({"op":"balance"}), &[]).is_err());
    Ok(())
}

#[test]
fn history_pagination_is_tip_bound_and_keeps_pruned_activity() -> RunResult<()> {
    let temp = Area::new()?;
    let net = Network::named("regtest")?;
    let store = Store::open(&temp.0, net, Some(8), DEFAULT_DISK)?;
    let engine = Engine::new(store);
    let public = ed25519_dalek::SigningKey::from_bytes(&[13; 32])
        .verifying_key()
        .to_bytes();
    for height in 1..=56 {
        let mut block = engine.template(public, Some(GENESIS_TIME + 10 * height))?;
        let mut header = Header::decode(&block[..HEADER_BYTES])?;
        header.nonce = scan(&header, 5000)?.solution.ok_or("test-nonce")?.0;
        block[..HEADER_BYTES].copy_from_slice(&header.encode());
        engine.submit_block(&block)?;
    }
    let page = engine.store.owner_history(public, None, None)?;
    let tip = cairn_rust::hex_array(page["tip"].as_str().ok_or("test-tip")?)?;
    let cursor = cairn_rust::hex_array(page["cursor"].as_str().ok_or("test-cursor")?)?;
    assert_eq!(page["entries"].as_array().ok_or("test-list")?.len(), 50);
    let rest = engine
        .store
        .owner_history(public, Some(cursor), Some(tip))?;
    assert_eq!(rest["entries"].as_array().ok_or("test-list")?.len(), 6);
    assert_eq!(rest["entries"][5]["height"], 1);
    assert!(rest["cursor"].is_null());
    assert!(
        engine
            .store
            .owner_history(public, Some(cursor), Some([0; 32]))
            .is_err()
    );
    assert_eq!(engine.store.status()?["bodyCount"], 9);
    Ok(())
}
