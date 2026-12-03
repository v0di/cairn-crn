use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use cairn_rust::{
    RunResult,
    codec::{Block, HEADER_BYTES, Header, Output, encode_block, encode_tx},
    consensus::{GENESIS_TIME, Network, asert, block_id, merkle, scan, subsidy, tx_id},
    store::{DEFAULT_DISK, Store},
    wallet, wire,
};
use ed25519_dalek::SigningKey;
use redb::{Database, ReadableTable, TableDefinition};
use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_cairn-rust");
const TEST_PASSWORD: &[u8] = b"Cairn disposable integration test password";

fn node_command() -> Command {
    let executable = std::env::var_os("CAIRN_TEST_BIN").unwrap_or_else(|| BIN.into());
    Command::new(executable)
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> RunResult<Self> {
        let directory = std::env::temp_dir().join(format!(
            "cairn-rust-{}",
            hex::encode(wallet::random::<16>()?)
        ));
        fs::create_dir(&directory)?;
        Ok(Self(directory))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(network: &str, dir: &Path, args: &[&str], password: bool) -> RunResult<Value> {
    let mut cmd = node_command();
    cmd.args(args)
        .args(["--network", network, "--dir"])
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if password {
        cmd.arg("--password-stdin");
    }
    let mut child = cmd.spawn()?;
    if password {
        let mut input = child.stdin.take().ok_or("stdin")?;
        input.write_all(TEST_PASSWORD)?;
        input.write_all(b"\n")?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

struct Node {
    dir: PathBuf,
    port: u16,
    rpc: u16,
    child: Child,
}

impl Node {
    fn start(dir: &Path, peers: &[u16], keep: bool) -> RunResult<Self> {
        let mut start = node_command();
        start
            .args(["node", "start", "--network", "regtest", "--dir"])
            .arg(dir)
            .args(["--port", "0", "--rpc-port", "0", "--allow-local"])
            .stdout(Stdio::piped());
        if keep {
            start.args(["--prune-keep", "8"]);
        }
        for port in peers {
            start.args(["--peer", &format!("127.0.0.1:{port}")]);
        }
        let mut child = start.spawn()?;
        let mut output = BufReader::new(child.stdout.take().ok_or("node-stdout")?);
        let mut ready = String::new();
        let parsed = (|| -> RunResult<(u16, u16)> {
            output.read_line(&mut ready)?;
            let info: Value = serde_json::from_str(&ready)?;
            Ok((
                u16::try_from(info["port"].as_u64().ok_or("node-port")?)?,
                u16::try_from(info["rpcPort"].as_u64().ok_or("node-rpc")?)?,
            ))
        })();
        let (port, rpc) = match parsed {
            Ok(result) => result,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        // Drain shutdown output while this test owns the child.
        thread::spawn(move || {
            let _ = std::io::copy(&mut output, &mut std::io::sink());
        });
        Ok(Self {
            dir: dir.into(),
            port,
            rpc,
            child,
        })
    }

    fn cli(&self, args: &[&str], password: bool) -> RunResult<Value> {
        call("regtest", &self.dir, args, password)
    }
    fn mine(&self, address: &str, count: u32, time: Option<u64>) -> RunResult<Value> {
        let count = count.to_string();
        let time = time.map(|time| time.to_string());
        let mut args = vec!["mine", "local", "--address", address, "--count", &count];
        if let Some(time) = &time {
            args.extend(["--time", time]);
        }
        self.cli(&args, false)
    }
    fn stop(&mut self) -> RunResult<()> {
        self.cli(&["node", "shutdown"], false)?;
        assert!(self.child.wait()?.success());
        Ok(())
    }
    fn crash(&mut self) -> RunResult<()> {
        self.child.kill()?;
        self.child.wait()?;
        Ok(())
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn wait<T>(label: &str, mut condition: impl FnMut() -> RunResult<Option<T>>) -> RunResult<T> {
    let end = Instant::now() + Duration::from_secs(35);
    while Instant::now() < end {
        if let Some(value) = condition()? {
            return Ok(value);
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(format!("timeout:{label}").into())
}

fn converge(nodes: &[&Node], height: u64) -> RunResult<Value> {
    let mut snapshots = Vec::new();
    let result = wait(&format!("chain-convergence-{height}"), || {
        snapshots.clear();
        for node in nodes {
            snapshots.push(node.cli(&["node", "status"], false)?);
        }
        let first = &snapshots[0];
        if first["height"] != height {
            return Ok(None);
        }
        for other in &snapshots[1..] {
            if other["tip"] != first["tip"] {
                return Ok(None);
            }
        }
        Ok(Some(first.clone()))
    });
    result.map_err(|error| format!("{error}: {}", json!(snapshots)).into())
}

#[test]
fn six_process_discovery_wallet_mining_recovery() -> RunResult<()> {
    let area = Temp::new()?;
    let mut seed = Node::start(&area.0.join("seed"), &[], false)?;
    let mut nodes = (0..4)
        .map(|index| Node::start(&area.0.join(format!("peer-{index}")), &[seed.port], false))
        .collect::<RunResult<Vec<_>>>()?;
    let alice = area.0.join("alice.wallet");
    let bob = area.0.join("bob.wallet");
    let backup = area.0.join("backup.wallet");
    let restored = area.0.join("restored.wallet");
    let alice_text = alice.to_str().ok_or("test-path")?;
    let bob_text = bob.to_str().ok_or("test-path")?;
    let sender = seed.cli(&["wallet", "create", "--wallet", alice_text], true)?["address"]
        .as_str()
        .ok_or("address")?
        .to_owned();
    let recipient = seed.cli(&["wallet", "create", "--wallet", bob_text], true)?["address"]
        .as_str()
        .ok_or("address")?
        .to_owned();
    seed.mine(&sender, 4, None)?;
    converge(&[&seed, &nodes[0], &nodes[1], &nodes[2], &nodes[3]], 4)?;
    let funds = seed.cli(&["wallet", "balance", "--wallet", alice_text], false)?;
    assert_eq!(funds["confirmed"], "20000000000");
    assert_eq!(funds["spendable"], "10000000000");
    assert_eq!(funds["immature"], "10000000000");
    let transfer = seed.cli(
        &[
            "tx",
            "transfer",
            "--wallet",
            alice_text,
            "--address",
            &recipient,
            "--amount",
            "100000000",
            "--fee",
            "1000",
            "--yes",
        ],
        true,
    )?;
    let id = transfer["txid"].as_str().ok_or("txid")?;
    wait("transaction-relay", || {
        let recipient_ready =
            nodes[3].cli(&["tx", "status", "--txid", id], false)?["state"] == "mempool";
        let miner_ready =
            nodes[1].cli(&["tx", "status", "--txid", id], false)?["state"] == "mempool";
        Ok((recipient_ready && miner_ready).then_some(()))
    })?;
    let pend = nodes[3].cli(&["wallet", "balance", "--wallet", bob_text], false)?;
    assert_eq!(pend["unconfirmed"], "100000000");
    nodes[1].mine(&sender, 1, None)?;
    converge(&[&seed, &nodes[0], &nodes[1], &nodes[2], &nodes[3]], 5)?;
    assert_eq!(
        nodes[0].cli(&["tx", "status", "--txid", id], false)?["confirmations"],
        1
    );
    let learned = nodes[0].cli(&["node", "peers"], false)?;
    assert!(
        learned["addresses"]
            .as_array()
            .ok_or("peer-addresses")?
            .len()
            >= 2
    );
    seed.stop()?;
    nodes[2].mine(&sender, 1, None)?;
    let tip = converge(&[&nodes[0], &nodes[1], &nodes[2], &nodes[3]], 6)?;
    nodes[0].crash()?;
    let restarted = Node::start(&area.0.join("peer-0"), &[nodes[1].port], false)?;
    let fresh = Node::start(&area.0.join("fresh"), &[nodes[3].port], false)?;
    assert_eq!(
        converge(&[&restarted, &fresh, &nodes[3]], 6)?["tip"],
        tip["tip"]
    );
    fresh.cli(
        &[
            "wallet",
            "backup",
            "--wallet",
            bob_text,
            "--out",
            backup.to_str().ok_or("backup-path")?,
        ],
        false,
    )?;
    let restored_text = restored.to_str().ok_or("restored-path")?;
    assert_eq!(
        fresh.cli(
            &[
                "wallet",
                "restore",
                "--wallet",
                restored_text,
                "--file",
                backup.to_str().ok_or("backup-path")?
            ],
            true
        )?["address"],
        recipient
    );
    let confirmed = fresh.cli(&["wallet", "rescan", "--wallet", restored_text], false)?;
    assert_eq!(confirmed["spendable"], "100000000");
    assert_eq!(
        fresh.cli(&["wallet", "balance", "--wallet", bob_text], false)?,
        confirmed
    );
    drop(fresh);
    assert_eq!(
        call(
            "regtest",
            &area.0.join("fresh"),
            &["chain", "verify"],
            false
        )?["verified"],
        true
    );
    Ok(())
}

fn make_block(
    network: Network,
    parent: &Header,
    clock: u64,
    owner: [u8; 32],
    reward: u64,
) -> RunResult<Vec<u8>> {
    let coin = encode_tx(
        network.id,
        1,
        parent.height + 1,
        0,
        &[],
        &[Output {
            owner,
            amount: reward,
        }],
    )?;
    let mut header = Header {
        version: 1,
        network: network.id,
        height: parent.height + 1,
        parent: block_id(parent),
        merkle: merkle(&[tx_id(&coin)]),
        time: clock,
        target: asert(network, parent.height, parent.time),
        nonce: 0,
    };
    header.nonce = scan(&header, 250_000)?.solution.ok_or("test-nonce")?.0;
    Ok(encode_block(&header, &[&coin])?)
}

#[test]
fn corrupted_wallet_index_fails_reads_and_cannot_be_silently_repaired_by_a_fork() -> RunResult<()> {
    let area = Temp::new()?;
    let net = Network::named("regtest")?;
    let profile = area.0.join("index-corruption");
    let alice = [13; 32];
    let bob = [14; 32];
    let store = Store::open(&profile, net, None, DEFAULT_DISK)?;
    let raw = make_block(net, &net.genesis(), GENESIS_TIME + 600, alice, subsidy(1))?;
    let old = store.add(&raw, GENESIS_TIME + 900)?.id;
    drop(store);

    let db = Database::open(profile.join("chain.redb"))?;
    let write = db.begin_write()?;
    {
        let mut owners = write.open_table(TableDefinition::<&[u8], &[u8]>::new("owners"))?;
        let (key, mut row) = {
            let (key, row) = owners.iter()?.next().ok_or("test-coin")??;
            (key.value().to_vec(), row.value().to_vec())
        };
        row[7] ^= 1;
        owners.insert(key.as_slice(), row.as_slice())?;
    }
    write.commit()?;
    drop(db);

    let store = Store::open(&profile, net, None, DEFAULT_DISK)?;
    assert_eq!(
        store.owner_coins(alice, 0, 1).unwrap_err().to_string(),
        "corrupt-owner-index"
    );
    let candidate = make_block(net, &net.genesis(), GENESIS_TIME + 1, bob, subsidy(1))?;
    let before = store.integrity_digest()?;
    assert_eq!(
        store
            .add(&candidate, GENESIS_TIME + 900)
            .unwrap_err()
            .to_string(),
        "corrupt-owner-index"
    );
    assert_eq!(store.integrity_digest()?, before);
    assert_eq!(store.tip()?.0, old);
    Ok(())
}

#[test]
fn peer_retries_a_future_block_when_its_timestamp_becomes_acceptable() -> RunResult<()> {
    let area = Temp::new()?;
    let ahead = area.0.join("ahead");
    let net = Network::named("regtest")?;
    let time = cairn_rust::now() + 130;
    let store = Store::open(&ahead, net, None, DEFAULT_DISK)?;
    let raw = make_block(net, &net.genesis(), time, [22; 32], subsidy(1))?;
    let block = store.add(&raw, time)?.id;
    drop(store);
    let mut source = Node::start(&ahead, &[], false)?;
    let mut follower = Node::start(&area.0.join("follower"), &[source.port], false)?;
    wait("future-block-peer-connected", || {
        let status = follower.cli(&["node", "status"], false)?;
        Ok((status["connections"] == 1).then_some(()))
    })?;
    if cairn_rust::now() + 120 < time {
        assert_eq!(follower.cli(&["node", "status"], false)?["height"], 0);
    }
    assert_eq!(
        converge(&[&source, &follower], 1)?["tip"],
        hex::encode(block)
    );
    follower.stop()?;
    source.stop()?;
    Ok(())
}

#[test]
fn fork_pruning_corruption_and_format_guard() -> RunResult<()> {
    let area = Temp::new()?;
    let net = Network::named("regtest")?;
    let alice = SigningKey::from_bytes(&[17; 32]).verifying_key().to_bytes();
    let bob = SigningKey::from_bytes(&[19; 32]).verifying_key().to_bytes();
    let path = area.0.join("pruned");
    let pruned = Store::open(&path, net, Some(8), DEFAULT_DISK)?;
    let archival = Store::open(&area.0.join("archive"), net, None, DEFAULT_DISK)?;
    assert_eq!(
        Store::open(&path, net, Some(8), DEFAULT_DISK)
            .err()
            .ok_or("pruned-profile-opened-twice")?
            .to_string(),
        "profile-in-use"
    );
    let mut slow = net.genesis();
    let mut first = None;
    let mut first_block = None;
    for i in 1..=20 {
        let raw = make_block(
            net,
            &slow,
            GENESIS_TIME + 500 + 10 * i,
            alice,
            subsidy(slow.height + 1),
        )?;
        if first.is_none() {
            first = Some(tx_id(Block::decode(&raw)?.txs[0].raw));
            first_block = Some(raw.clone());
        }
        slow = Block::decode(&raw)?.header;
        archival.add(&raw, GENESIS_TIME + 900)?;
        pruned.add(&raw, GENESIS_TIME + 900)?;
    }
    assert_eq!(pruned.status()?["bodyCount"], 9);
    assert!(pruned.proof(&first.ok_or("first-tx")?)?.is_some());
    let mut repeated = first_block.ok_or("first-block")?;
    assert!(!pruned.add(&repeated, GENESIS_TIME + 900)?.new);
    assert!(!archival.add(&repeated, GENESIS_TIME + 900)?.new);
    *repeated.last_mut().ok_or("encoded-block")? ^= 1;
    for store in [&pruned, &archival] {
        let before = store.integrity_digest()?;
        assert_eq!(
            store
                .add(&repeated, GENESIS_TIME + 900)
                .unwrap_err()
                .to_string(),
            "duplicate-block-body"
        );
        assert_eq!(store.integrity_digest()?, before);
    }
    assert!(pruned.export(&area.0.join("invalid-export")).is_err());
    let mut fast = net.genesis();
    let mut selected = false;
    for i in 1..=8 {
        let raw = make_block(net, &fast, GENESIS_TIME + i, bob, subsidy(fast.height + 1))?;
        fast = Block::decode(&raw)?.header;
        let first = archival.add(&raw, GENESIS_TIME + 900)?;
        let second = pruned.add(&raw, GENESIS_TIME + 900)?;
        assert_eq!(first.selected, second.selected);
        selected |= second.selected;
    }
    assert!(selected);
    assert_eq!(pruned.tip()?.0, block_id(&fast));
    assert_eq!(
        pruned.owner_history(alice, None, None)?["entries"],
        json!([])
    );
    assert_eq!(
        pruned.owner_history(bob, None, None)?["entries"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(pruned.integrity_digest()?, archival.integrity_digest()?);
    let prior = pruned.status()?;
    let bad = make_block(
        net,
        &fast,
        GENESIS_TIME + 9,
        bob,
        subsidy(fast.height + 1) + 1,
    )?;
    assert_eq!(
        pruned
            .add(&bad, GENESIS_TIME + 900)
            .unwrap_err()
            .to_string(),
        "reward"
    );
    assert_eq!(prior, pruned.status()?);
    drop(pruned);
    assert_eq!(
        Store::open(&path, Network::named("testnet")?, Some(8), DEFAULT_DISK)
            .err()
            .ok_or("wrong-network-profile-opened")?
            .to_string(),
        "database-network-format-or-policy"
    );
    let reopened = Store::open(&path, net, Some(8), DEFAULT_DISK)?;
    assert_eq!(reopened.tip()?.0, block_id(&fast));
    drop(reopened);
    fs::rename(path.join("chain.redb"), path.join("saved.redb"))?;
    assert!(Store::open(&path, net, Some(8), DEFAULT_DISK).is_err());
    fs::write(path.join("chain.redb"), [0u8; 256])?;
    assert!(Store::open(&path, net, Some(8), DEFAULT_DISK).is_err());
    Ok(())
}

#[test]
fn transport_rejects_wrong_authentication_and_malformed_frames() -> RunResult<()> {
    let area = Temp::new()?;
    let net = Network::named("regtest")?;
    let mut node = Node::start(&area.0.join("node"), &[], false)?;
    let rpc: SocketAddr = format!("127.0.0.1:{}", node.rpc).parse()?;
    let mut stream = wire::connect(rpc)?;
    wire::write(
        &mut stream,
        wire::ADMIN_MAGIC,
        &json!({"method":"shutdown","params":{},"token":"00".repeat(32),"network":net.id,"version":1}),
    )?;
    let mut budget = wire::Budget::default();
    let response = wait("auth-response", || {
        wire::read(&mut stream, wire::ADMIN_MAGIC, 1024, &mut budget)
    })?;
    assert_eq!(response["error"], "rpc-authentication");
    assert_eq!(node.cli(&["node", "status"], false)?["height"], 0);
    let mut wire_peer = TcpStream::connect(("127.0.0.1", node.port))?;
    wire::configure(&wire_peer)?;
    let mut ingress = wire::Budget::default();
    let hello = wait("peer-hello", || {
        wire::read(&mut wire_peer, wire::PEER_MAGIC, 512, &mut ingress)
    })?;
    assert_eq!(hello["network"], net.id);
    wire_peer.write_all(b"CRN1\xff\xff\xff\xff")?;
    wait("oversized-frame-disconnected", || {
        Ok(
            match wire::read(&mut wire_peer, wire::PEER_MAGIC, 512, &mut ingress) {
                Ok(_) => None,
                Err(_) => Some(()),
            },
        )
    })?;
    for bytes in [
        b"{\"a\":1,\"a\":1}".as_slice(),
        b"{\"a\":1.0}",
        b"{ \"a\":1}",
        b"{\"z\":1,\"a\":2}",
        b"{\"n\":9007199254740992}",
    ] {
        assert!(wire::decode(bytes).is_err());
    }
    assert_eq!(wire::decode(b"{\"a\":1}")?["a"], 1);
    node.stop()?;
    Ok(())
}

#[test]
fn slow_block_delivery_keeps_transport_and_recovers_without_reconnect() -> RunResult<()> {
    let area = Temp::new()?;
    let net = Network::named("regtest")?;
    let genesis = net.genesis();
    let owner = SigningKey::from_bytes(&[29; 32]).verifying_key().to_bytes();
    let raw = make_block(net, &genesis, GENESIS_TIME + 10, owner, subsidy(1))?;
    let id = hex::encode(block_id(&Header::decode(&raw[..HEADER_BYTES])?));
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let (release, delayed) = mpsc::channel();
    let mut node = Node::start(&area.0.join("slow-block-follower"), &[port], false)?;
    // This fixture offers a valid block and continues its session while the body is delayed.
    let fixture = {
        let id = id.clone();
        thread::spawn(move || -> RunResult<()> {
            let (mut socket, _) = wait("follower-dial", || match listener.accept() {
                Ok(peer) => Ok(Some(peer)),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
                Err(error) => Err(error.into()),
            })?;
            wire::configure(&socket)?;
            let mut budget = wire::Budget::default();
            wait("follower-greeting", || {
                wire::read(&mut socket, wire::PEER_MAGIC, 512, &mut budget)
            })?;
            wire::write(
                &mut socket,
                wire::PEER_MAGIC,
                &json!({"t":"hello", "network":net.id,
                "genesis":hex::encode(block_id(&genesis)), "listen":port, "version":1, "nonce":"ab".repeat(16)}),
            )?;
            let clock = Instant::now();
            let mut sent = false;
            let mut pulse = clock;
            while clock.elapsed() < Duration::from_secs(65) {
                match delayed.try_recv() {
                    Ok(()) => {
                        wire::write(
                            &mut socket,
                            wire::PEER_MAGIC,
                            &json!({"t":"object","kind":"b","id":id,"data":hex::encode(&raw)}),
                        )?;
                        sent = true;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                let frame = wire::read(&mut socket, wire::PEER_MAGIC, wire::LIMIT, &mut budget)?;
                if frame.as_ref().is_some_and(|frame| frame["t"] == "sync") {
                    let ids = if sent { Vec::new() } else { vec![&id] };
                    wire::write(
                        &mut socket,
                        wire::PEER_MAGIC,
                        &json!({"t":"inv","kind":"b","ids":ids}),
                    )?;
                }
                if pulse.elapsed() >= Duration::from_secs(2) {
                    wire::write(
                        &mut socket,
                        wire::PEER_MAGIC,
                        &json!({"t":"addr","addresses":[]}),
                    )?;
                    pulse = Instant::now();
                }
            }
            Err("slow-peer-fixture-deadline".into())
        })
    };
    let result = (|| -> RunResult<()> {
        wait("downloading", || {
            let status = node.cli(&["node", "status"], false)?;
            Ok((status["sync"]["phase"] == "downloading").then_some(()))
        })?;
        let stalled = wait("stalled-download", || {
            let status = node.cli(&["node", "status"], false)?;
            Ok((status["sync"]["phase"] == "stalled").then_some(status))
        })?;
        assert_eq!(stalled["connections"], 1);
        assert_eq!(stalled["sync"]["pendingBlocks"], 0);
        release.send(())?;
        let recovered = wait("recovered-sync", || {
            let status = node.cli(&["node", "status"], false)?;
            Ok((status["tip"] == id && status["sync"]["phase"] == "caught-up").then_some(status))
        })?;
        assert_eq!(recovered["connections"], 1);
        assert!(recovered["sync"]["lastProgress"].is_u64());
        Ok(())
    })();
    drop(release);
    let peer_result = fixture.join().map_err(|_| "slow-peer-fixture-panicked")?;
    result?;
    peer_result?;
    node.stop()?;
    assert_eq!(node.cli(&["chain", "verify"], false)?["verified"], true);
    Ok(())
}

#[test]
fn tcp_partition_prefers_shorter_higher_work_chain() -> RunResult<()> {
    let area = Temp::new()?;
    let net = Network::named("regtest")?;
    let left = Node::start(&area.0.join("left"), &[], false)?;
    let right = Node::start(&area.0.join("right"), &[], false)?;
    let good = wallet::address(
        net,
        SigningKey::from_bytes(&[33; 32]).verifying_key().to_bytes(),
    )?;
    let other = wallet::address(
        net,
        SigningKey::from_bytes(&[41; 32]).verifying_key().to_bytes(),
    )?;
    for i in 1..=20 {
        left.mine(&other, 1, Some(GENESIS_TIME + 500 + 10 * i))?;
    }
    for i in 1..=8 {
        right.mine(&good, 1, Some(GENESIS_TIME + i))?;
    }
    let longer = left.cli(&["node", "status"], false)?;
    let shorter = right.cli(&["node", "status"], false)?;
    assert_eq!(longer["height"], 20);
    assert_eq!(shorter["height"], 8);
    let value =
        |report: &Value| -> u128 { report["work"].as_str().unwrap().parse::<u128>().unwrap() };
    assert!(value(&shorter) > value(&longer));
    let bridge = Node::start(&area.0.join("bridge"), &[left.port, right.port], false)?;
    let selected = converge(&[&left, &right, &bridge], 8)?;
    assert_eq!(selected["tip"], shorter["tip"]);
    assert_eq!(selected["work"], shorter["work"]);
    Ok(())
}

#[test]
fn malformed_signatures_conflicts_and_monetary_conservation() -> RunResult<()> {
    use cairn_rust::{
        codec::{HEADER_BYTES, Input, Outpoint, Tx},
        node::Engine,
    };
    let area = Temp::new()?;
    let net = Network::named("regtest")?;
    let key = SigningKey::from_bytes(&[71; 32]);
    let owner = key.verifying_key().to_bytes();
    let to = SigningKey::from_bytes(&[73; 32]).verifying_key().to_bytes();
    let engine = Engine::new(Store::open(&area.0.join("node"), net, None, DEFAULT_DISK)?);
    let mut parent = net.genesis();
    let mut source = None;
    for i in 1..=4 {
        let raw = make_block(net, &parent, GENESIS_TIME + 10 * i, owner, 5_000_000_000)?;
        let parsed = Block::decode(&raw)?;
        if i == 1 {
            source = Some(tx_id(parsed.txs[0].raw));
        }
        parent = parsed.header;
        engine.submit_block(&raw)?;
    }
    let point = Outpoint {
        id: source.ok_or("source")?,
        index: 0,
    };
    let send = |value| -> RunResult<Vec<u8>> {
        let unsigned = encode_tx(
            net.id,
            0,
            0,
            0,
            &[Input {
                point,
                owner,
                signature: [0; 64],
            }],
            &[
                Output {
                    owner: to,
                    amount: value,
                },
                Output {
                    owner,
                    amount: 5_000_000_000 - value - 1000,
                },
            ],
        )?;
        wallet::sign(&unsigned, net, &key)
    };
    let raw = send(100_000_000)?;
    let mut invalid = raw.clone();
    invalid[21 + 68] ^= 1;
    assert_eq!(
        engine.submit_tx(invalid).unwrap_err().to_string(),
        "signature"
    );
    let id = engine.submit_tx(raw)?;
    assert_eq!(
        engine
            .submit_tx(send(100_001_000)?)
            .unwrap_err()
            .to_string(),
        "mempool-conflict"
    );
    let mut block = engine.template(owner, Some(GENESIS_TIME + 50))?;
    let mut header = Header::decode(&block[..HEADER_BYTES])?;
    header.nonce = scan(&header, 1000)?.solution.ok_or("test-nonce")?.0;
    block[..HEADER_BYTES].copy_from_slice(&header.encode());
    let b = Block::decode(&block)?;
    assert_eq!(b.txs[0].outputs[0].amount, 5_000_001_000);
    assert_eq!(tx_id(b.txs[1].raw), id);
    engine.submit_block(&block)?;
    let sum = |public| -> RunResult<u64> {
        Ok(engine
            .store
            .owner_coins(public, 0, 64)?
            .iter()
            .map(|(_, coin)| coin.output.amount)
            .sum())
    };
    assert_eq!(sum(to)?, 100_000_000);
    assert_eq!(sum(to)? + sum(owner)?, 25_000_000_000);
    assert!(
        engine
            .submit_tx(send(100_001_000)?)
            .unwrap_err()
            .to_string()
            .contains("missing-input")
    );
    assert_eq!(Tx::decode(b.txs[1].raw)?.outputs.len(), 2);
    Ok(())
}
