use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
};

use cairn_rust::{
    RunResult,
    codec::{Block, HEADER_BYTES, Header, Outpoint, Tx},
    consensus::{GENESIS_TIME, Network, scan, tx_id},
    node::{Engine, PoolPolicy},
    phone::{ConnectionDetails, Gateway, PhoneClient},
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
    phone: Value,
    thread: Option<JoinHandle<RunResult<()>>>,
}
impl Fixture {
    fn new(path: &Path) -> RunResult<Self> {
        Self::on_network(path, Network::named("regtest")?)
    }
    fn on_network(path: &Path, net: Network) -> RunResult<Self> {
        Self::with_policy(path, net, PoolPolicy::default())
    }
    fn with_policy(path: &Path, net: Network, policy: PoolPolicy) -> RunResult<Self> {
        let mut engine =
            Engine::new(Store::open(path, net, None, DEFAULT_DISK)?).with_pool_policy(policy)?;
        let listener = Gateway::bind("127.0.0.1:0".parse()?, "localhost:0", net, path, None)?;
        let phone = listener.info();
        engine.phone_info = Some(phone.clone());
        let engine = Arc::new(engine);
        let node = engine.clone();
        let task = thread::spawn(move || listener.serve(node));
        Ok(Self {
            engine,
            phone,
            thread: Some(task),
        })
    }
    fn connect_request(&self, name: Option<&str>) -> Value {
        let mut request = json!({"op":"connect-node","address":self.phone["address"],"fingerprint":self.phone["fingerprint"]});
        if let Some(name) = name {
            request["name"] = json!(name);
        }
        request
    }

    fn dial(&self, net: Network) -> RunResult<PhoneClient> {
        PhoneClient::connect(
            self.phone["address"].as_str().ok_or("test-endpoint")?,
            self.phone["fingerprint"].as_str().ok_or("test-pin")?,
            net,
        )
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

#[test]
fn connection_qr_is_preview_only_and_shared_by_desktop_and_mobile() -> RunResult<()> {
    let temp = Area::new()?;
    let fixture = Fixture::new(&temp.0.join("node"))?;
    let details: ConnectionDetails = ConnectionDetails::new(
        fixture.phone["address"].as_str().ok_or("test-endpoint")?,
        fixture.engine.store.net,
        fixture.phone["fingerprint"].as_str().ok_or("test-pin")?,
    )?;
    let code = details.encode()?;
    for desktop in [false, true] {
        let base = temp.0.join(if desktop { "desktop" } else { "mobile" });
        let mut wallet = Workspace::open(&base, "regtest", desktop)?;
        let fields = wallet.execute(json!({"op":"inspect-connection-code","code":code}), &[])?;
        assert_eq!(fields, serde_json::to_value(&details)?);
        assert_eq!(
            wallet.execute(json!({"op":"workspace"}), &[])?["nodes"],
            json!([])
        );
        assert!(!base.join("regtest-37m/client-workspace-v1.json").exists());
        let explicit = json!({"op":"connect-node","name":"Scanned fixture","address":fields["address"],"fingerprint":fields["fingerprint"]});
        let selected = wallet.execute(explicit, &[])?;
        assert_eq!(selected["endpoint"], details.address);
        assert_eq!(selected["nodes"][0]["local"], false);
        assert_eq!(selected["verifiedNode"]["state"], "connected");
    }
    let mut legacy_mobile = MobileWallet::open(&temp.0.join("legacy"), "regtest")?;
    let parsed = call(
        &mut legacy_mobile,
        json!({"op":"inspect-connection-code","code":code}),
        &[],
    )?;
    assert_eq!(parsed, serde_json::to_value(details)?);
    assert!(call(&mut legacy_mobile, json!({"op":"wallet"}), &[])?["endpoint"].is_null());
    Ok(())
}

#[test]
fn desktop_remote_selection_and_trust_are_atomic_across_contending_writers() -> RunResult<()> {
    let temp = Area::new()?;
    let a = Fixture::new(&temp.0.join("a"))?;
    let b = Fixture::new(&temp.0.join("b"))?;
    let base = temp.0.join("desktop");
    let root = base.join("regtest-37m");
    let mut desktop = Workspace::open(&base, "regtest", true)?;
    let mut stale = Workspace::open(&base, "regtest", true)?;
    let added = desktop.execute(a.connect_request(Some("A")), &[])?;
    let id = added["nodes"][0]["id"].clone();
    assert_eq!(
        stale
            .execute(b.connect_request(Some("B")), &[])
            .unwrap_err()
            .to_string(),
        "workspace-reopen"
    );
    let first = fs::read(root.join("client-workspace-v1.json"))?;
    let lease = fs::OpenOptions::new()
        .write(true)
        .open(root.join("client-workspace.lock"))?;
    lease.try_lock()?;
    assert_eq!(
        desktop
            .execute(b.connect_request(Some("B")), &[])
            .unwrap_err()
            .to_string(),
        "workspace-busy"
    );
    drop(lease);
    assert_eq!(fs::read(root.join("client-workspace-v1.json"))?, first);
    for fingerprint in [Value::String(String::new()), b.phone["fingerprint"].clone()] {
        let mut input = a.connect_request(Some("A"));
        input["fingerprint"] = fingerprint;
        assert_eq!(
            desktop.execute(input.clone(), &[]).unwrap_err().to_string(),
            "node-trust-confirmation"
        );
        input["op"] = json!("replace-node-trust");
        assert_eq!(
            desktop.execute(input, &[]).unwrap_err().to_string(),
            "phone-identity"
        );
    }
    assert_eq!(fs::read(root.join("client-workspace-v1.json"))?, first);
    assert_eq!(
        desktop.execute(json!({"op":"reconnect"}), &[])?["state"],
        "connected"
    );
    assert_eq!(
        desktop.execute(a.connect_request(Some("A")), &[])?["nodes"][0]["id"],
        id
    );
    assert_eq!(fs::read(root.join("client-workspace-v1.json"))?, first);
    let before_switch = desktop.execute(json!({"op":"node-status"}), &[])?;
    assert_eq!(before_switch["traffic"]["scope"], "wallet");
    assert!(before_switch["traffic"]["downloaded"].as_u64().unwrap() > 0);
    assert!(before_switch["traffic"]["uploaded"].as_u64().unwrap() > 0);
    assert!(before_switch["chain"].get("peerTraffic").is_none());
    desktop.execute(b.connect_request(Some("B")), &[])?;
    assert_eq!(
        desktop.node_catalog()["nodes"].as_array().map(Vec::len),
        Some(2)
    );
    desktop.execute(json!({"op":"use-node","id":id}), &[])?;
    let after_switch = desktop.execute(json!({"op":"node-status"}), &[])?;
    assert!(after_switch["traffic"]["downRate"].is_null());
    assert!(after_switch["traffic"]["upRate"].is_null());
    desktop.execute(
        json!({"op":"rename-node","id":id,"name":"Home external"}),
        &[],
    )?;
    drop(desktop);
    let mut reopened = Workspace::open(&base, "regtest", true)?;
    assert_eq!(
        reopened.execute(json!({"op":"node-status"}), &[])?["endpoint"],
        a.phone["address"]
    );
    reopened.execute(json!({"op":"remove-node","id":id}), &[])?;
    assert!(a.engine.running());
    assert_eq!(
        reopened.execute(json!({"op":"node-status"}), &[])?["state"],
        "unconfigured"
    );
    Ok(())
}

#[test]
fn legacy_desktop_connection_is_read_and_damaged_trust_stays_offline() -> RunResult<()> {
    let temp = Area::new()?;
    let node = Fixture::new(&temp.0.join("node"))?;
    let base = temp.0.join("wallet");
    let mut old = MobileWallet::open(&base, "regtest")?;
    call(&mut old, node.connect_request(None), &[])?;
    drop(old);
    let mut desktop = Workspace::open(&base, "regtest", true)?;
    assert_eq!(
        desktop.execute(json!({"op":"node-status"}), &[])?["state"],
        "connected"
    );
    let upgraded = desktop.execute(node.connect_request(Some("Migrated")), &[])?;
    assert_ne!(upgraded["nodes"][0]["id"], "previous");
    drop(desktop);
    let index = base.join("regtest-37m/client-workspace-v1.json");
    let mut document: Value = serde_json::from_slice(&fs::read(&index)?)?;
    document["nodes"][0]["trust"] = Value::Null;
    let damaged = serde_json::to_vec(&document)?;
    fs::write(&index, &damaged)?;
    let mut desktop = Workspace::open(&base, "regtest", true)?;
    assert_eq!(
        desktop.execute(json!({"op":"reconnect"}), &[])?["state"],
        "disconnected"
    );
    assert_eq!(
        desktop
            .execute(node.connect_request(Some("Migrated")), &[])
            .unwrap_err()
            .to_string(),
        "node-trust-confirmation"
    );
    assert_eq!(fs::read(&index)?, damaged);
    let mut repair = node.connect_request(Some("Migrated"));
    repair["op"] = json!("replace-node-trust");
    assert_eq!(
        desktop.execute(repair, &[])?["verifiedNode"]["state"],
        "connected"
    );
    Ok(())
}

#[test]
fn independent_clients_connect_concurrently_without_credentials() -> RunResult<()> {
    let temp = Area::new()?;
    let fixture = Fixture::new(&temp.0.join("node"))?;
    let net = fixture.engine.store.net;
    for _ in 0..12 {
        let barrier = std::sync::Barrier::new(2);
        thread::scope(|scope| -> RunResult<()> {
            let dial = || {
                barrier.wait();
                fixture.dial(net)
            };
            let first = scope.spawn(dial);
            let second = dial()?;
            assert_eq!(second.call("status", json!({}))?["height"], 0);
            assert_eq!(
                first.join().map_err(|_| "test worker")??.address(),
                second.address()
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn phone_connection_tolerates_delayed_tls_handshake() -> RunResult<()> {
    let temp = Area::new()?;
    let net = Network::named("regtest")?;
    let profile = temp.0.join("node");
    let engine = Arc::new(Engine::new(Store::open(&profile, net, None, DEFAULT_DISK)?));
    let gateway = Gateway::bind("127.0.0.1:0".parse()?, "127.0.0.1:0", net, &profile, None)?;
    let phone = gateway.info();
    let server = engine.clone();
    let thread = thread::spawn(move || {
        // The listener is already bound. TCP connects immediately, but TLS is delayed.
        thread::sleep(std::time::Duration::from_millis(750));
        gateway.serve(server)
    });
    let fixture = Fixture {
        engine,
        phone,
        thread: Some(thread),
    };
    let client = fixture.dial(net)?;
    assert_eq!(client.call("status", json!({}))?["height"], 0);
    Ok(())
}

#[test]
fn testnet_wallet_validates_chain_and_reconnects_to_saved_address() -> RunResult<()> {
    let temp = Area::new()?;
    let net = Network::named("testnet")?;
    let fixture = Fixture::on_network(&temp.0.join("node"), net)?;
    let directory = temp.0.join("workspace");
    let mut client = Workspace::open(&directory, "testnet", false)?;
    assert_eq!(
        client.execute(json!({"op":"reconnect"}), &[])?["state"],
        "unconfigured"
    );
    let mut mainnet = Workspace::open(&directory, "mainnet", false)?;
    let request = fixture.connect_request(Some("Testnet node"));
    assert_eq!(
        mainnet
            .execute(request.clone(), &[])
            .unwrap_err()
            .to_string(),
        "phone-network"
    );
    assert_eq!(
        mainnet.execute(json!({"op":"workspace"}), &[])?["nodes"],
        json!([])
    );
    client.execute(request.clone(), &[])?;
    let repeated = client.execute(request, &[])?;
    assert_eq!(repeated["nodes"].as_array().map(Vec::len), Some(1));
    // Pairing to a closed port reports a transport failure and keeps the active node.
    let unused = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = unused.local_addr()?.to_string();
    drop(unused);
    let mut unreachable = fixture.connect_request(Some("Unavailable node"));
    unreachable["address"] = json!(address);
    let before = client.execute(json!({"op":"workspace"}), &[])?["nodes"].clone();
    let error = client.execute(unreachable, &[]).unwrap_err();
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
fn workspace_connects_and_authorizes_an_exact_payment() -> RunResult<()> {
    let temp = Area::new()?;
    let fixture = Fixture::new(&temp.0.join("node"))?;
    let directory = temp.0.join("workspace");
    // The desktop wallet has its own directory and no node profile or executable.
    let mut client = Workspace::open(&directory, "regtest", true)?;
    let initial = client.execute(json!({"op":"workspace"}), &[])?;
    assert_eq!(initial["nodes"], json!([]));
    assert!(!directory.join("regtest-37m/node-v2").exists());
    let password = b"Isolated workspace node";
    let created = client.execute(
        json!({"op":"create-wallet","name":"Gateway test"}),
        password,
    )?;
    assert_eq!(created["locked"], true);
    let active = client.execute(json!({"op":"unlock"}), password)?;
    let address = active["address"].as_str().ok_or("test-address")?;
    fixture.mine(address, 8)?;
    let paired = client.execute(fixture.connect_request(Some("Regtest node")), &[])?;
    let node = &paired["nodes"][0]["id"];
    assert_eq!(paired["nodes"][0]["local"], false);
    assert_eq!(paired["verifiedNode"]["chain"]["height"], 8);
    assert!(
        client
            .local_profile(node.as_str().ok_or("test-node-id")?)
            .is_err()
    );
    assert!(client.local_endpoint().is_err());
    assert!(client.execute(json!({"op":"phone-info"}), &[]).is_err());
    let tested = client.execute(json!({"op":"test-node","id":node}), &[])?;
    assert_eq!(tested["network"], "regtest");
    let view = client.execute(json!({"op":"wallet-view","history":true}), &[])?;
    assert_eq!(view["history"]["entries"][0]["time"], GENESIS_TIME + 80);
    let recipient = wallet::address(fixture.engine.store.net, [45; 32])?;
    let estimates = client.execute(json!({"op":"fee-estimates"}), &[])?;
    assert_eq!(estimates["unit"], "grains/kB");
    let example = client.execute(
        json!({"op":"fee-preview","address":"","amount":"","feeRate":"20000"}),
        &[],
    )?;
    assert_eq!(example["options"]["standard"]["fee"], "1000");
    assert_eq!(example["options"]["custom"]["example"], true);
    assert_eq!(example["options"]["custom"]["fee"], "4700");
    let live = client.execute(
        json!({"op":"fee-preview","address":recipient,"amount":"1.00000001","feeRate":"20000"}),
        &[],
    )?;
    assert_eq!(live["options"]["custom"]["example"], false);
    assert_eq!(live["options"]["custom"]["fee"], "4700");
    let maximum = client.execute(
        json!({"op":"prepare","address":recipient,"amount":"max",
            "feePriority":"custom","feeRate":"20000"}),
        &[],
    )?;
    assert_eq!(maximum["total"], view["balance"]["spendable"]);
    assert_eq!(maximum["feeSelection"]["priority"], "custom");
    let draft = json!({"op":"prepare","address":recipient,"amount":"1.00000001",
        "feePriority":"custom","feeRate":"20000"});
    let reviewed = client.execute(draft, &[])?;
    assert_eq!(reviewed["amount"], "100000001");
    assert_eq!(reviewed["bytes"], 235);
    assert_eq!(reviewed["feeRate"], "20000");
    assert_eq!(reviewed["fee"], "4700");
    assert_eq!(reviewed["total"], "100004701");
    let max_fee = client.execute(
        json!({"op":"fee-preview","address":recipient,"amount":"max","feeRate":"20000"}),
        &[],
    )?;
    assert_eq!(max_fee["options"]["custom"]["fee"], maximum["fee"]);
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
    let pending = client.execute(json!({"op":"wallet-view","history":true}), &[])?;
    assert_eq!(&pending["history"]["entries"][0]["txid"], id);
    assert_eq!(pending["history"]["entries"][0]["status"], "pending");
    assert_eq!(pending["history"]["entries"][0]["net"], "-100004701");
    assert_eq!(pending["history"]["pendingSupported"], true);
    let receiver = wallet::decode_address(fixture.engine.store.net, &recipient)?;
    let remote = fixture.engine.wallet_history(receiver, None, None)?;
    assert_eq!(&remote["entries"][0]["txid"], id);
    assert_eq!(remote["entries"][0]["net"], "100000001");
    let cursor = format!("{:08x}{:04x}", !8u32, !0u16);
    let older = client.execute(
        json!({"op":"history","cursor":cursor,"tip":pending["history"]["tip"]}),
        &[],
    )?;
    assert_eq!(&older["entries"][0]["txid"], id);
    assert_eq!(older["entries"][0]["status"], "pending");
    fixture.mine(address, 1)?;
    let block = fixture.engine.store.tip()?.0;
    let breakdown = fixture.engine.store.block_fees(block)?;
    assert_eq!(breakdown["fees"], "4700");
    assert_eq!(breakdown["transactions"][0]["feeRate"], "20000");
    let settled = client.execute(json!({"op":"wallet-view","history":true}), &[])?;
    assert!(
        settled["history"]["entries"]
            .as_array()
            .is_some_and(|rows| rows
                .iter()
                .any(|row| &row["txid"] == id && row["status"] == "confirmed"))
    );
    assert!(
        settled["history"]["entries"]
            .as_array()
            .is_some_and(|rows| rows
                .iter()
                .any(|row| row["coinbase"] == true && row["status"] == "immature"))
    );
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
fn fee_rate_orders_templates_evicts_low_bids_and_limits_replacement() -> RunResult<()> {
    let temp = Area::new()?;
    let net = Network::named("regtest")?;
    let policy = PoolPolicy {
        max_transactions: 2,
        replace_by_fee: true,
        ..PoolPolicy::default()
    };
    let fixture = Fixture::with_policy(&temp.0.join("node"), net, policy)?;
    let signing = ed25519_dalek::SigningKey::from_bytes(&[19; 32]);
    let owner = signing.verifying_key().to_bytes();
    fixture.mine(&wallet::address(net, owner)?, 9)?;
    let coins = fixture
        .engine
        .store
        .owner_coins(owner, 0, 32)?
        .into_iter()
        .filter(|(_, coin)| coin.height <= 7)
        .collect::<Vec<_>>();
    let recipient = [45; 32];
    let make = |fee: u64, amount: u64, selection: &[usize]| -> RunResult<Vec<u8>> {
        let (unsigned, actual) = wallet::construct(
            net,
            owner,
            recipient,
            amount,
            fee,
            selection
                .iter()
                .map(|&i| (coins[i].0, coins[i].1.output.amount)),
        )?;
        assert_eq!(actual, fee);
        wallet::sign(&unsigned, net, &signing)
    };
    let small = make(1000, 100_000_000, &[0])?;
    let small_id = fixture.engine.submit_tx(small)?;
    let large = make(9000, 5_100_000_000, &[1, 2])?;
    let large_id = fixture.engine.submit_tx(large)?;
    let faster = make(8000, 100_000_000, &[3])?;
    let faster_id = fixture.engine.submit_tx(faster)?;
    assert_eq!(fixture.engine.transaction(small_id)?["state"], "unknown");
    assert_eq!(fixture.engine.transaction(large_id)?["state"], "mempool");
    let low_bump = make(8010, 100_000_000, &[3])?;
    assert_eq!(
        fixture.engine.submit_tx(low_bump).unwrap_err().to_string(),
        "mempool-replacement-fee"
    );
    let faster_bump = fixture.engine.submit_tx(make(9000, 100_000_000, &[3])?)?;
    assert_eq!(
        fixture.engine.transaction(faster_id)?["replacedBy"],
        hex::encode(faster_bump)
    );
    let activity = fixture.engine.wallet_history(owner, None, None)?;
    assert!(activity["entries"].as_array().is_some_and(|rows| {
        rows.iter()
            .any(|row| row["txid"] == hex::encode(faster_id) && row["status"] == "replaced")
    }));
    let raw = fixture.engine.template(owner, Some(GENESIS_TIME + 100))?;
    let block = Block::decode(&raw)?;
    assert_eq!(block.txs.len(), 3);
    assert_eq!(tx_id(block.txs[1].raw), faster_bump);
    assert_eq!(tx_id(block.txs[2].raw), large_id);
    assert_eq!(
        block.txs[0].outputs[0].amount,
        cairn_rust::consensus::subsidy(10) + 18000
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
        call(&mut mobile, fixture.connect_request(None), &[])?;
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
fn strict_identity_chain_and_operator_method_isolation() -> RunResult<()> {
    let temp = Area::new()?;
    let local = Fixture::new(&temp.0.join("node"))?;
    let other = Fixture::new(&temp.0.join("other-node"))?;
    let net = local.engine.store.net;
    let address = local.phone["address"].as_str().ok_or("test endpoint")?;
    let pin = local.phone["fingerprint"].as_str().ok_or("test pin")?;
    let wrong_pin = other.phone["fingerprint"].as_str().ok_or("test pin")?;
    for rejected in ["", wrong_pin] {
        assert_eq!(
            PhoneClient::connect(address, rejected, net)
                .err()
                .ok_or("unexpected trust")?
                .to_string(),
            "phone-identity"
        );
    }
    assert_eq!(
        PhoneClient::connect(address, pin, Network::named("testnet")?)
            .err()
            .ok_or("wrong chain accepted")?
            .to_string(),
        "phone-network"
    );
    let client = local.dial(net)?;
    assert_eq!(client.call("status", json!({}))?["height"], 0);
    for control in [
        "shutdown",
        "peers",
        "submit-block",
        "phone-info",
        "phone-invite",
        "template",
        "pair",
    ] {
        assert_eq!(
            client.call(control, json!({})).unwrap_err().to_string(),
            "phone-method"
        );
    }
    assert!(local.engine.running());
    Ok(())
}

#[test]
fn pinned_connection_survives_node_restart_with_same_profile() -> RunResult<()> {
    let temp = Area::new()?;
    let profile = temp.0.join("node");
    let original = Fixture::new(&profile)?;
    let net = original.engine.store.net;
    let endpoint = original.phone["address"]
        .as_str()
        .ok_or("test endpoint")?
        .replace("localhost", "127.0.0.1");
    let info = original.phone.clone();
    let saved = original.dial(net)?;
    drop(original);
    assert!(saved.call("status", json!({})).is_err());
    let gateway = Gateway::bind(endpoint.parse()?, &endpoint, net, &profile, None)?;
    assert_eq!(gateway.info()["fingerprint"], info["fingerprint"]);
    let engine = Arc::new(Engine::new(Store::open(&profile, net, None, DEFAULT_DISK)?));
    let server = engine.clone();
    let phone = gateway.info();
    let restarted = Fixture {
        engine,
        phone,
        thread: Some(thread::spawn(move || gateway.serve(server))),
    };
    assert_eq!(saved.call("status", json!({}))?["height"], 0);
    drop(restarted);
    Ok(())
}

#[test]
fn phone_connection_reports_failed_storage_and_can_be_retried() -> RunResult<()> {
    let temp = Area::new()?;
    let node = Fixture::new(&temp.0.join("node"))?;
    let root = temp.0.join("phone");
    let mut phone = MobileWallet::open(&root, "regtest")?;
    let profile = root.join("regtest-37m");
    let token = profile.join("connection.token");
    let password = b"Test-only storage fixture password";
    let receiving = call(&mut phone, json!({"op":"create"}), password)?["address"].clone();
    fs::create_dir(&token)?;
    let error = call(&mut phone, node.connect_request(None), &[]).unwrap_err();
    assert_eq!(error.to_string(), "phone-connection-save");
    assert_eq!(fs::read_dir(&profile)?.count(), 2);
    let wallet = call(&mut phone, json!({"op":"wallet"}), &[])?;
    assert!(wallet["endpoint"].is_null());
    assert_eq!(wallet["address"], receiving);

    fs::remove_dir(&token)?;
    call(&mut phone, node.connect_request(None), &[])?;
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
fn phone_wallet_restores_persists_node_connection_reviews_sends_and_reads_activity() -> RunResult<()>
{
    let temp = Area::new()?;
    let node = Fixture::new(&temp.0.join("node"))?;
    let password = b"Disposal test passphrase";
    let mut alice = MobileWallet::open(&temp.0.join("alice"), "regtest")?;
    call(&mut alice, node.connect_request(None), &[])?;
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
    call(&mut alice, node.connect_request(None), &[])?;
    drop(alice);
    let mut alice = MobileWallet::open(&temp.0.join("alice"), "regtest")?;
    call(&mut alice, json!({"op":"unlock"}), password)?;
    call(&mut bob, node.connect_request(None), &[])?;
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
