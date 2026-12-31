use base64::{Engine, engine::general_purpose::STANDARD};
use cairn::Network;
use std::{
    io::{self, BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use cairn::{
    crypto,
    header_chain::HeaderChain,
    ledger::Block,
    light_wallet::{FilterPolicy, WalletScan},
    node::{self, Admission, Client, Node, Peer, PublicServices, Rejection, TransactionStatus},
    pow,
    store::{MIB, PruneLimit, Store},
    transaction::{Body, Outpoint, Output, Transaction},
    transport::{Identity, Service},
    wallet::Recovery,
    wallet_client::Workspace,
    wallet_file,
    wallet_session::WalletSession,
};

const TIMEOUT: Duration = Duration::from_secs(20);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::getrandom(&mut random).unwrap();
        let file = std::env::temp_dir().join(format!("cairn-net-{}", hex::encode(random)));
        std::fs::create_dir(&file).unwrap();
        Self(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.join("mining-cache"));
        let _ = std::fs::remove_dir_all(self.0.join("wallet-check"));
        for i in 0..6 {
            let _ = std::fs::remove_file(self.0.join(format!("node-{i}.redb")));
        }
        for name in [
            "sender.cpw",
            "payment.tx",
            "existing.tx",
            "recovered.redb",
            "main.redb",
            "test.redb",
            "cairn/endpoint-trust-v2.json",
            "cairn/endpoint-trust-v2.lock",
        ] {
            let _ = std::fs::remove_file(self.0.join(name));
        }
        let _ = std::fs::remove_dir(self.0.join("cairn"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

struct Process {
    child: Child,
    peer: Peer,
}

impl Process {
    fn start(path: &Path, wallet: &Identity, follow: Option<Peer>) -> Self {
        Self::start_with_public(path, wallet, follow, "")
    }

    fn start_with_public(
        path: &Path,
        wallet: &Identity,
        follow: Option<Peer>,
        roles: &str,
    ) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "node_process_entry", "--nocapture"])
            .env("CAIRN_TEST_NODE_DATABASE", path)
            .env("CAIRN_TEST_NETWORK", wallet.network().name())
            .env("CAIRN_TEST_WALLET_PIN", hex::encode(wallet.id()))
            .env("CAIRN_TEST_PUBLIC_ROLES", roles)
            .env(
                "CAIRN_TEST_SYNC_PEER",
                follow.map_or_else(String::new, node::invitation),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let (tx, rx) = mpsc::channel();
        let output = BufReader::new(child.stdout.take().unwrap());
        thread::spawn(move || {
            for line in output.lines().map_while(std::result::Result::ok) {
                if let Some(invitation) = line.strip_prefix("CAIRN_TEST_READY ") {
                    let _ = tx.send(invitation.to_string());
                }
            }
        });
        let invitation = match rx.recv_timeout(TIMEOUT) {
            Ok(invitation) => invitation,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("node {:?} did not start: {error}", path.file_name());
            }
        };
        Self {
            child,
            peer: node::parse_invitation(&invitation).unwrap(),
        }
    }

    fn stop(&mut self) -> bool {
        if let Some(mut input) = self.child.stdin.take()
            && let Err(error) = input.write_all(b"stop\n")
        {
            eprintln!("fixture stop request for PID {}: {error}", self.child.id());
        }
        let process = self.child.id();
        let start = Instant::now();
        while start.elapsed() < TIMEOUT {
            if let Some(status) = self.child.try_wait().unwrap() {
                if !status.success() {
                    eprintln!("fixture PID {process} exited with {status}");
                }
                return status.success();
            }
            thread::sleep(Duration::from_millis(20));
        }
        eprintln!("fixture PID {process} exceeded the {TIMEOUT:?} shutdown deadline");
        let _ = self.child.kill();
        let _ = self.child.wait();
        false
    }

    fn crash(&mut self) {
        self.child.kill().unwrap();
        assert!(!self.child.wait().unwrap().success());
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[test]
fn node_process_entry() {
    let Some(path) = std::env::var_os("CAIRN_TEST_NODE_DATABASE") else {
        return;
    };
    let path = Path::new(&path);
    let wallet_pin = hex::decode(std::env::var("CAIRN_TEST_WALLET_PIN").unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let follow = std::env::var("CAIRN_TEST_SYNC_PEER").unwrap();
    let roles = std::env::var("CAIRN_TEST_PUBLIC_ROLES").unwrap_or_default();
    let services = PublicServices {
        wallet_sync: roles.contains('w'),
        mining: roles.contains('m'),
    };
    let network =
        Network::named(&std::env::var("CAIRN_TEST_NETWORK").unwrap_or_else(|_| "regtest".into()))
            .unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let store = if path.exists() {
        Store::open(network, path, now)
    } else {
        Store::create(network, path)
    }
    .unwrap();
    let node = Arc::new(Node::new(store).unwrap());
    let identity = Arc::new(Identity::generate(network).unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_input = Arc::clone(&stop);
    thread::spawn(move || {
        let mut input = String::new();
        let _ = io::stdin().read_line(&mut input);
        stop_input.store(true, Ordering::Relaxed);
    });
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let peer = Peer {
        network,
        endpoint: listener.local_addr().unwrap(),
        id: identity.id(),
    };
    // The serial libtest formatter can print the test name before uncaptured output.
    println!("\nCAIRN_TEST_READY {}", node::invitation(peer));
    thread::scope(|scope| {
        let peers = if follow.is_empty() {
            vec![]
        } else {
            vec![node::parse_invitation(&follow).unwrap()]
        };
        let manager = Arc::clone(&node);
        let key = Arc::clone(&identity);
        let signal = Arc::clone(&stop);
        scope.spawn(move || {
            manager
                .follow_network_with_services(&peers, &key, peer.endpoint, services, &signal)
                .unwrap()
        });
        let admission = Admission {
            open_peers: true,
            wallets: [wallet_pin].into(),
            ..Admission::default()
        };
        let result =
            node.serve_with_services(listener, identity, Arc::new(admission), services, &stop);
        stop.store(true, Ordering::Relaxed);
        result.unwrap();
    });
}

#[test]
fn public_jobs_scan_and_submit_across_isolated_nodes() {
    let scratch = Scratch::new();
    let network = Network::Regtest;
    let wallet_key = Identity::generate(network).unwrap();
    let mut seed =
        Process::start_with_public(&scratch.0.join("node-0.redb"), &wallet_key, None, "wm");
    let mut follower = Process::start_with_public(
        &scratch.0.join("node-1.redb"),
        &wallet_key,
        Some(seed.peer),
        "wm",
    );
    let mut disabled = Process::start(&scratch.0.join("node-2.redb"), &wallet_key, None);
    let reward = [43; 64];
    let stop = AtomicBool::new(false);
    assert!(Client::connect_public(disabled.peer, Service::Mining).is_err());
    assert!(Client::connect_public(disabled.peer, Service::WalletSync).is_err());
    assert!(Client::connect_public(seed.peer, Service::Wallet).is_err());
    assert!(
        Client::connect_public(
            Peer {
                id: [42; 64],
                ..seed.peer
            },
            Service::Mining
        )
        .is_err()
    );
    assert!(disabled.stop());

    let mut provider = Client::connect_public(seed.peer, Service::Mining).unwrap();
    let mut other = Client::connect_public(follower.peer, Service::Mining).unwrap();
    let mut wallet = Client::connect_public(seed.peer, Service::WalletSync).unwrap();
    let mut ordinary_peer = Client::connect(seed.peer, &wallet_key, Service::Peer).unwrap();
    assert!(wallet.balance(&reward).is_err());
    assert!(wallet.mining_template().is_err());
    assert!(provider.template(&reward, 7).is_err());
    assert!(ordinary_peer.template(&reward, 7).is_err());
    assert!(ordinary_peer.balance(&reward).is_err());
    drop(ordinary_peer);
    await_result("signed service advertisement propagated", || {
        wallet
            .discovered_services(cairn::now())
            .is_ok_and(|records| {
                records
                    .iter()
                    .any(|record| record.peer == follower.peer && record.services.mining)
            })
    });
    let mut headers = HeaderChain::new(network).unwrap();
    let template = provider.mining_template().unwrap();
    headers.check_next(&template.header, cairn::now()).unwrap();
    let mut changed = template.header.clone();
    changed.target = [0xff; 64];
    assert!(headers.check_next(&changed, cairn::now()).is_err());
    let mut noncanonical = template.encode();
    noncanonical.push(0);
    assert!(cairn::template::MiningTemplate::decode(&noncanonical).is_err());
    let mut block = template.subsidy_only(reward, 13).unwrap();
    block.header = pow::mine(&block.header, 64, 1, pow::MEMORY_KIB, &stop)
        .unwrap()
        .unwrap();
    assert!(wallet.submit_block(&block).is_err());
    assert!(other.submit_block(&block).unwrap());
    await_result("candidate propagated away from the submission node", || {
        wallet
            .status()
            .is_ok_and(|status| status.tip == block.header.id())
    });
    headers.synchronize(&mut wallet, &stop).unwrap();
    let mut wallets = vec![wallet];
    let mut scan = WalletScan::new(network, [reward]);
    assert!(
        scan.synchronize(
            &headers,
            &mut wallets[..1],
            FilterPolicy::RequireTwoNodes,
            &stop
        )
        .is_err()
    );
    assert!(scan.balance(&headers).is_err());
    drop(wallets);
    let mut wallets: Vec<_> =
        cairn::service_discovery::connect(network, &[seed.peer], Service::WalletSync, true, &stop)
            .unwrap()
            .into_iter()
            .map(|(_, client)| client)
            .collect();
    assert_eq!(wallets.len(), 2);
    let scan_start = Instant::now();
    scan.synchronize(&headers, &mut wallets, FilterPolicy::RequireTwoNodes, &stop)
        .unwrap();
    eprintln!(
        "one-block wallet quorum scan with one matched body: {} ms",
        scan_start.elapsed().as_millis()
    );
    assert_eq!(scan.balance(&headers).unwrap().spendable, 0);
    assert_eq!(scan.balance(&headers).unwrap().immature, 5_000_000_000);
    assert_eq!(scan.history(&headers).unwrap().len(), 1);
    drop((wallets, other, provider));
    let started = Instant::now();
    let mut miner = Command::new(env!("CARGO_BIN_EXE_cairn-miner"))
        .current_dir(&scratch.0)
        .env("LOCALAPPDATA", &scratch.0)
        .env("XDG_CONFIG_HOME", &scratch.0)
        .args([
            "--network",
            "regtest",
            "--once",
            "--node",
            &follower.peer.endpoint.to_string(),
            "--trust-on-first-use",
            "--reward",
            &crypto::address(network, &reward),
        ])
        .spawn()
        .unwrap();
    let success = loop {
        if let Some(status) = miner.try_wait().unwrap() {
            break status.success();
        }
        if started.elapsed() >= TIMEOUT {
            let _ = miner.kill();
            let _ = miner.wait();
            break false;
        }
        thread::sleep(Duration::from_millis(20));
    };
    assert!(success);
    let trust =
        cairn::address_connection::TrustBook::new(scratch.0.join("cairn/endpoint-trust-v2.json"));
    assert_eq!(
        trust.pin(network, follower.peer.endpoint).unwrap(),
        Some(follower.peer.id)
    );
    eprintln!(
        "independent miner process startup through accepted block: {} ms",
        started.elapsed().as_millis()
    );
    assert!(!scratch.0.join("wallet.cpw").exists());
    let mut accepted = 0;
    let mut found_both = false;
    let mut kept_follower = false;
    let mut failure = None;
    cairn::miner::mine(
        cairn::miner::Config {
            network,
            endpoints: &[seed.peer],
            discover: true,
            reward,
            workers: 1,
            memory_kib: pow::MEMORY_KIB,
        },
        &stop,
        |event| match event {
            cairn::miner::Event::Hashing { peers, .. } => {
                found_both |= accepted == 0 && peers == 2;
                kept_follower |= accepted == 1 && peers == 1;
                true
            }
            cairn::miner::Event::Accepted { .. } => {
                accepted += 1;
                if accepted == 1 {
                    assert!(seed.stop());
                }
                accepted < 2
            }
            cairn::miner::Event::Waiting(error) => {
                failure = Some(error);
                false
            }
            _ => true,
        },
    )
    .unwrap();
    assert_eq!(failure, None);
    assert_eq!(accepted, 2);
    assert!(found_both && kept_follower);
    assert!(follower.stop());
}

#[test]
fn scoped_service_discovery_respects_chain_role_and_opt_out() {
    for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
        let scratch = Scratch::new();
        let key = Identity::generate(network).unwrap();
        let mut seed = Process::start_with_public(&scratch.0.join("node-0.redb"), &key, None, "wm");
        let mut miner =
            Process::start_with_public(&scratch.0.join("node-1.redb"), &key, Some(seed.peer), "m");
        let mut wallet =
            Process::start_with_public(&scratch.0.join("node-2.redb"), &key, Some(seed.peer), "w");
        let stop = AtomicBool::new(false);
        let discovered = |service, enabled| {
            cairn::service_discovery::connect(network, &[seed.peer], service, enabled, &stop).map(
                |sessions| {
                    sessions
                        .into_iter()
                        .map(|(peer, _)| peer)
                        .collect::<Vec<_>>()
                },
            )
        };
        await_result("scoped mining offer on selected chain", || {
            discovered(Service::Mining, true).is_ok_and(|peers| peers == [seed.peer, miner.peer])
        });
        await_result("scoped wallet offer on selected chain", || {
            discovered(Service::WalletSync, true)
                .is_ok_and(|peers| peers == [seed.peer, wallet.peer])
        });
        // The previous probe sockets can briefly count against the per-host limit
        // until the server reaps them. Keep the exact opt-out assertion on success.
        for service in [Service::Mining, Service::WalletSync] {
            await_result("opt-out uses the configured seed only", || {
                discovered(service, false).is_ok_and(|peers| {
                    assert_eq!(peers, [seed.peer]);
                    true
                })
            });
        }
        let requested = if network == Network::Mainnet {
            Network::Testnet
        } else {
            Network::Mainnet
        };
        await_result("mining endpoint proves its actual network", || {
            cairn::miner::probe_endpoint(requested, miner.peer.endpoint).is_ok_and(|peer| {
                assert_eq!(peer, miner.peer);
                true
            })
        });
        assert!(
            cairn::service_discovery::connect(
                requested,
                &[seed.peer],
                Service::Mining,
                true,
                &stop
            )
            .is_err()
        );
        if network == Network::Regtest {
            use cairn::{
                miner::{self, Event},
                miner_profiles::Profiles,
            };
            let root = scratch.0.join("mining-cache");
            let profiles = Profiles::new(&root);
            let configured = [seed.peer];
            let run = |enabled| {
                let mut provider = None;
                miner::mine_cached(
                    miner::Config {
                        network,
                        endpoints: &configured,
                        discover: enabled,
                        reward: [7; 64],
                        workers: 1,
                        memory_kib: pow::MEMORY_KIB,
                    },
                    &stop,
                    |event| match event {
                        Event::Template(template) => {
                            provider = Some(template.source);
                            false
                        }
                        Event::Waiting(_) => false,
                        _ => true,
                    },
                    &root,
                    None,
                )
                .unwrap();
                provider
            };
            await_result("authenticated mining fallback persisted", || {
                run(true).is_some() && profiles.discoveries(network).unwrap() == [miner.peer]
            });
            assert!(profiles.discoveries(Network::Mainnet).unwrap().is_empty());
            assert!(seed.stop());
            await_result(
                "cached fallback survives a miner restart with the seed offline",
                || run(true) == Some(miner.peer),
            );
            profiles.forget_discovery(miner.peer).unwrap();
            assert!(run(true).is_none());
            assert!(profiles.discoveries(network).unwrap().is_empty());
        } else {
            assert!(seed.stop());
        }
        assert!(wallet.stop());
        assert!(miner.stop());
    }
}

#[test]
fn mainnet_and_testnet_serve_independent_genesis_over_loopback() {
    let scratch = Scratch::new();
    let main = Identity::generate(Network::Mainnet).unwrap();
    let test = Identity::generate(Network::Testnet).unwrap();
    let mut main_node = Process::start(&scratch.0.join("main.redb"), &main, None);
    let mut test_node = Process::start(&scratch.0.join("test.redb"), &test, None);
    let mut main_client = Client::connect(main_node.peer, &main, Service::Wallet).unwrap();
    let mut test_client = Client::connect(test_node.peer, &test, Service::Wallet).unwrap();
    let main_tip = main_client.status().unwrap();
    let test_tip = test_client.status().unwrap();
    assert_eq!(main_tip.height, 0);
    assert_eq!(test_tip.height, 0);
    assert_eq!(main_tip.tip, Block::genesis(Network::Mainnet).header.id());
    assert_eq!(test_tip.tip, Block::genesis(Network::Testnet).header.id());
    assert_ne!(main_tip.tip, test_tip.tip);
    let wrong = Peer {
        network: Network::Testnet,
        ..main_node.peer
    };
    assert!(Client::connect(wrong, &test, Service::Wallet).is_err());
    drop((main_client, test_client));
    assert!(main_node.stop());
    assert!(test_node.stop());
}

fn await_result<F: FnMut() -> bool>(label: &str, mut check: F) {
    let start = Instant::now();
    while start.elapsed() < TIMEOUT {
        if check() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out: {label}");
}

#[test]
fn full_input_budget_round_trips_over_the_wire_and_commits_as_one_payment() {
    let scratch = Scratch::new();
    let network = Network::Regtest;
    let identity = Identity::generate(network).unwrap();
    let key = Recovery::generate(network)
        .unwrap()
        .spending_key(0)
        .unwrap();
    let owner = crypto::owner(network, &key.public_key());
    let path = scratch.0.join("node-0.redb");
    let mut store = Store::create(network, &path).unwrap();
    let stop = AtomicBool::new(false);
    let mut rewards = vec![];
    for height in 1..=5 {
        let mut payments = Vec::new();
        if height >= 4 {
            payments.push(
                Transaction::authorize(
                    Body {
                        network,
                        height: 0,
                        extra: 0,
                        inputs: vec![Outpoint {
                            txid: rewards[height - 4],
                            index: 0,
                        }],
                        outputs: vec![
                            Output {
                                owner,
                                amount: 39_062_499
                            };
                            128
                        ],
                    },
                    &[&key],
                )
                .unwrap(),
            );
        }
        let mut block = store
            .chain()
            .template(
                &store.tip_id(),
                store.chain().tip().time + 10,
                height as u64,
                if height <= 2 { owner } else { [10; 64] },
                payments,
            )
            .unwrap();
        block.header = pow::mine(&block.header, 2048, 1, pow::MEMORY_KIB, &stop)
            .unwrap()
            .unwrap();
        rewards.push(block.transactions()[0].id());
        store.accept(block, cairn::now()).unwrap();
    }
    drop(store);
    let mut server = Process::start_with_public(&path, &identity, None, "wm");
    let mut wallet = Client::connect(server.peer, &identity, Service::Wallet).unwrap();
    let (_, coins) = wallet.coins(&owner).unwrap();
    assert_eq!(coins.len(), 256);
    let fee = 2000;
    let amount = 256 * 39_062_499 - fee;
    let draft = cairn::payment::Draft::prepare(&mut wallet, owner, [11; 64], amount, fee).unwrap();
    assert_eq!(draft.review().input_count, 256);
    let signed = draft.authorize(&mut wallet, &key).unwrap();
    assert_eq!(wallet.submit_transaction(&signed).unwrap(), signed.id());
    let mut miner = Client::connect_public(server.peer, Service::Mining).unwrap();
    let template = miner.mining_template().unwrap();
    assert_eq!(template.advertised_fees, fee);
    assert_eq!(template.transactions()[0].id(), signed.id());
    let mut accepted = None;
    cairn::miner::mine(
        cairn::miner::Config {
            network,
            endpoints: &[server.peer],
            discover: false,
            reward: [10; 64],
            workers: 1,
            memory_kib: pow::MEMORY_KIB,
        },
        &stop,
        |event| match event {
            cairn::miner::Event::Accepted { id, .. } => {
                accepted = Some(id);
                false
            }
            cairn::miner::Event::Waiting(error) => panic!("mining failed: {error}"),
            _ => true,
        },
    )
    .unwrap();
    let mut sync = Client::connect_public(server.peer, Service::WalletSync).unwrap();
    let block = sync.public_block(&accepted.unwrap()).unwrap();
    assert_eq!(
        block.transactions()[0].body().outputs[0].amount,
        5_000_002_000
    );
    assert_eq!(block.transactions()[1].encode(), signed.encode());
    assert!(block.encode().len() > 1_048_576);
    assert_eq!(wallet.balance(&[11; 64]).unwrap().spendable, amount);
    drop((wallet, miner, sync));
    assert!(server.stop());
    let reopened = Store::open(network, &path, cairn::now()).unwrap();
    assert_eq!(reopened.tip_id(), block.header.id());
    reopened.verify(cairn::now()).unwrap();
}

#[test]
fn pruned_node_syncs_reopens_reorganizes_and_supports_archival_wallet_fallback() {
    let scratch = Scratch::new();
    let network = Network::Regtest;
    let recovery = Recovery::generate(network).unwrap();
    let key = recovery.spending_key(0).unwrap();
    let owner = crypto::owner(network, &key.public_key());
    let other = [93; 64];
    let wallet = Identity::generate(network).unwrap();
    let archive = scratch.0.join("node-0.redb");
    let pruned = scratch.0.join("node-1.redb");
    let fresh = scratch.0.join("node-2.redb");
    let recovered = scratch.0.join("recovered.redb");
    let clock = cairn::now();
    let genesis = Block::genesis(network).header;
    let stop = AtomicBool::new(false);
    let limit = PruneLimit::from_mib(2).unwrap();
    assert!(PruneLimit::from_mib(0).is_err());
    assert!(PruneLimit::from_mib(1).is_err());
    assert!(PruneLimit::from_mib(u64::MAX).is_err());

    let append = |store: &mut Store, parent, height, reward, transactions| {
        let mut block = store
            .chain()
            .template(&parent, genesis.time + height, height, reward, transactions)
            .unwrap();
        block.header = pow::mine(&block.header, 2048, 1, pow::MEMORY_KIB, &stop)
            .unwrap()
            .expect("bounded fixture mining");
        let id = block.header.id();
        store.accept(block.clone(), clock).unwrap();
        assert_eq!(store.block_bytes(&id).unwrap(), Some(block.encode()));
        block
    };
    let original_tip;
    let initial_txid;
    {
        let mut store = Store::create(network, &archive).unwrap();
        assert!(store.set_prune_limit(limit).is_err());
        let first = append(&mut store, genesis.id(), 1, owner, Vec::new());
        initial_txid = first.transactions()[0].id();
        let second = append(&mut store, first.header.id(), 2, other, Vec::new());
        let third = append(&mut store, second.header.id(), 3, other, Vec::new());
        let mut parent = third.header.id();
        let mut inputs = vec![Outpoint {
            txid: initial_txid,
            index: 0,
        }];
        for height in 4..=7 {
            let tx = Transaction::authorize(
                Body {
                    network,
                    height: 0,
                    extra: 0,
                    outputs: vec![
                        Output {
                            owner,
                            amount: 1_000_004 - height
                        };
                        128
                    ],
                    inputs: inputs.clone(),
                },
                &vec![&key; inputs.len()],
            )
            .unwrap();
            inputs = (0..128)
                .map(|index| Outpoint {
                    txid: tx.id(),
                    index,
                })
                .collect();
            let block = append(&mut store, parent, height, other, vec![tx]);
            parent = block.header.id();
        }
        original_tip = parent;
        assert_eq!(store.chain().balance(&owner).unwrap(), (127_999_616, 0));
    }
    let cli = Command::new(env!("CARGO_BIN_EXE_cairn-node"))
        .args(["--network", "regtest", "init"])
        .arg(&pruned)
        .args(["--prune-mib", "2"])
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    assert!(String::from_utf8_lossy(&cli.stdout).contains("storage=pruned limit_mib=2"));
    assert_eq!(Store::archive_network(&pruned).unwrap(), network);
    assert!(Store::open(Network::Testnet, &pruned, clock).is_err());

    let mut seed = Process::start_with_public(&archive, &wallet, None, "w");
    let mut follower = Process::start_with_public(&pruned, &wallet, Some(seed.peer), "w");
    await_result("pruned full validation from archival peer", || {
        Client::connect_public(follower.peer, Service::WalletSync)
            .and_then(|mut client| client.status())
            .is_ok_and(|status| status.tip == original_tip)
    });
    {
        let mut header_source = Client::connect_public(follower.peer, Service::WalletSync).unwrap();
        let mut headers = HeaderChain::new(network).unwrap();
        headers.synchronize(&mut header_source, &stop).unwrap();
        assert_eq!(headers.tip().id(), original_tip);
        drop(header_source);
        let mut history = WalletScan::new(network, [owner]);
        let mut sources = [Client::connect_public(follower.peer, Service::WalletSync).unwrap()];
        assert_eq!(
            history
                .synchronize(
                    &headers,
                    &mut sources,
                    FilterPolicy::TrustConfiguredNode,
                    &stop
                )
                .unwrap_err()
                .to_string(),
            "wallet-history-pruned"
        );
        assert!(history.balance(&headers).is_err());
        let mut sources = [
            sources.into_iter().next().unwrap(),
            Client::connect_public(seed.peer, Service::WalletSync).unwrap(),
        ];
        history
            .synchronize(&headers, &mut sources, FilterPolicy::RequireTwoNodes, &stop)
            .unwrap();
        assert_eq!(history.balance(&headers).unwrap().spendable, 127_999_616);
        assert_eq!(history.history(&headers).unwrap().len(), 5);
        let mut trusted = Client::connect(follower.peer, &wallet, Service::Wallet).unwrap();
        assert_eq!(trusted.balance(&owner).unwrap().spendable, 127_999_616);
        assert_eq!(trusted.history(&owner, None).unwrap().entries.len(), 5);
        assert_eq!(trusted.coins(&owner).unwrap().1.len(), 128);

        let new = Node::new(Store::create(network, &fresh).unwrap()).unwrap();
        let mut source = Client::connect(follower.peer, &wallet, Service::Peer).unwrap();
        assert_eq!(
            new.synchronize(&mut source, &stop).unwrap_err().to_string(),
            "block-pruned"
        );
        assert_eq!(new.status().unwrap().height, 0);
        let mut source = Client::connect(seed.peer, &wallet, Service::Peer).unwrap();
        assert_eq!(new.synchronize(&mut source, &stop).unwrap(), 7);
        assert_eq!(new.status().unwrap().tip, original_tip);
    }
    {
        use serde_json::json;
        let mut wallet = Workspace::open(&scratch.0.join("wallet-check"), network.name()).unwrap();
        let password = b"disposable pruned wallet fixture";
        wallet
            .execute(
                json!({"op":"restore-wallet","name":"Historical wallet",
            "envelope":STANDARD.encode(recovery.seal(password).unwrap())}),
                password,
            )
            .unwrap();
        wallet.execute(json!({"op":"unlock"}), password).unwrap();
        let peer = follower.peer;
        let preferred = hex::encode(peer.id);
        wallet
            .execute(
                json!({"op":"connect-node","name":"Pruned","address":peer.endpoint.to_string(),
            "fingerprint":preferred,"mode":"trusted"}),
                &[],
            )
            .unwrap();
        let request = json!({"op":"refresh","wallet":true,"expectedNode":preferred});
        await_result("application pauses on discarded history", || {
            let result = wallet.execute(request.clone(), &[]).unwrap();
            result["node"]["walletSync"]["problem"] == "wallet-history-pruned"
                && result["view"].is_null()
        });
        let peer = seed.peer;
        wallet
            .execute(
                json!({"op":"connect-node","name":"Archival","address":peer.endpoint.to_string(),
            "fingerprint":hex::encode(peer.id),"mode":"trusted"}),
                &[],
            )
            .unwrap();
        wallet
            .execute(json!({"op":"use-node","id":preferred}), &[])
            .unwrap();
        await_result(
            "application scans through its saved archival fallback",
            || {
                let result = wallet.execute(request.clone(), &[]).unwrap();
                result["view"]["balance"]["spendable"] == "127999616"
            },
        );
    }
    assert!(follower.stop());
    {
        let mut store = Store::open(network, &pruned, clock).unwrap();
        assert_eq!(store.tip_id(), original_tip);
        let state = store.pruned_storage().unwrap();
        assert_eq!(state.discarded_blocks, 5);
        assert!(state.retained_bytes > MIB && state.retained_bytes <= 2 * MIB);
        assert_eq!(
            store.chain().confirmed_height(&initial_txid).unwrap(),
            Some(1)
        );
        assert!(store.verify(clock).is_err());
        store.verify_retained(clock).unwrap();
        store
            .set_prune_limit(PruneLimit::from_mib(2).unwrap())
            .unwrap();
    }
    assert!(seed.stop());
    let fork_tip;
    {
        let mut store = Store::open(network, &archive, clock).unwrap();
        let mut parent = genesis.id();
        for height in 1..=8 {
            parent = append(&mut store, parent, height, other, Vec::new())
                .header
                .id();
        }
        assert_eq!(store.tip_id(), parent);
        fork_tip = parent;
        store.verify(clock).unwrap();
    }
    let mut seed = Process::start_with_public(&archive, &wallet, None, "w");
    let mut follower = Process::start_with_public(&pruned, &wallet, Some(seed.peer), "w");
    await_result("pruned fork crosses discarded blocks", || {
        Client::connect(follower.peer, &wallet, Service::Wallet)
            .and_then(|mut client| client.balance(&owner))
            .is_ok_and(|balance| {
                balance.status.tip == fork_tip && balance.spendable == 0 && balance.immature == 0
            })
    });
    follower.crash();
    assert!(seed.stop());
    let before = std::fs::read(&pruned).unwrap();
    assert_eq!(
        Store::recover_pruned(network, &pruned, &recovered, clock).unwrap(),
        fork_tip
    );
    assert_eq!(std::fs::read(&pruned).unwrap(), before);
    Store::compact_pruned(network, &recovered, clock).unwrap();
    let restored = Store::open(network, &recovered, clock).unwrap();
    assert_eq!(restored.tip_id(), fork_tip);
    assert_eq!(restored.chain().balance(&owner).unwrap(), (0, 0));
    assert_eq!(
        restored.chain().confirmed_height(&initial_txid).unwrap(),
        None
    );
    assert_eq!(restored.pruned_storage().unwrap().limit.mib(), 2);
    restored.verify_retained(clock).unwrap();
}

fn retry_state_contention<T>(
    mut request: impl FnMut() -> cairn::RunResult<T>,
) -> cairn::RunResult<T> {
    let start = Instant::now();
    loop {
        let result = request();
        let busy = result.as_ref().err().is_some_and(|error| {
            error
                .downcast_ref::<Rejection>()
                .is_some_and(|reason| reason.to_string() == "busy")
        });
        if !busy || start.elapsed() >= TIMEOUT {
            return result;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn mine_at(client: &mut Client, owner: &[u8; 64], time: u64, extra: u64) -> Block {
    let mut candidate = retry_state_contention(|| client.template(owner, extra)).unwrap();
    candidate.header.time = time;
    candidate.header = pow::mine(
        &candidate.header,
        300,
        1,
        pow::MEMORY_KIB,
        &AtomicBool::new(false),
    )
    .unwrap()
    .expect("proof");
    assert!(retry_state_contention(|| client.submit_block(&candidate)).unwrap());
    candidate
}

#[test]
fn five_nodes_sync_mine_relay_and_reorganize_over_authenticated_transport() {
    let scratch = Scratch::new();
    let wallet = Identity::generate(Network::Regtest).unwrap();
    let alien = Identity::generate(Network::Regtest).unwrap();
    let miner = Identity::generate(Network::Regtest).unwrap();
    let recovery = Recovery::generate(Network::Regtest).unwrap();
    let key = recovery.spending_key(0).unwrap();
    let owner = crypto::owner(Network::Regtest, &key.public_key());
    let wallet_path = scratch.0.join("sender.cpw");
    let password = b"disposable integration fixture";
    wallet_file::create(&wallet_path, &recovery, password).unwrap();
    drop(recovery);
    let mut session = WalletSession::unlock(Network::Regtest, &wallet_path, password, 0).unwrap();
    assert_eq!(session.address(), crypto::address(Network::Regtest, &owner));
    let recipient = crypto::owner(
        Network::Regtest,
        &Recovery::generate(Network::Regtest)
            .unwrap()
            .spending_key(0)
            .unwrap()
            .public_key(),
    );
    let epoch = Block::genesis(Network::Regtest).header.time;
    let mut source = Process::start(&scratch.0.join("node-0.redb"), &wallet, None);
    let mut followers: Vec<_> = (1..5)
        .map(|n| {
            Process::start(
                &scratch.0.join(format!("node-{n}.redb")),
                &wallet,
                Some(source.peer),
            )
        })
        .collect();
    let mut source_miner = Client::connect(source.peer, &miner, Service::Peer).unwrap();
    let mut source_wallet = Client::connect(source.peer, &wallet, Service::Wallet).unwrap();
    assert!(Client::connect(source.peer, &alien, Service::Wallet).is_err());
    assert!(source_wallet.template(&owner, 0).is_err());
    drop(source_wallet);
    let mut blocks = Vec::new();
    for step in 0..3 {
        blocks.push(mine_at(
            &mut source_miner,
            &owner,
            epoch + 130 + step * 10,
            step,
        ));
    }
    drop(source_miner);
    let prev = Outpoint {
        txid: blocks[0].transactions()[0].id(),
        index: 0,
    };
    let amount = 499_999_990;
    let fee = 1_000;
    let destination = crypto::address(Network::Regtest, &recipient);
    let outbox = scratch.0.join("payment.tx");
    let existing = scratch.0.join("existing.tx");
    std::fs::write(&existing, b"unchanged").unwrap();
    let mut stale = WalletSession::unlock(Network::Regtest, &wallet_path, password, 0).unwrap();
    let mut source_wallet = Client::connect(source.peer, &wallet, Service::Wallet).unwrap();
    await_result("source wallet balance", || {
        match session.balance(&mut source_wallet) {
            Ok(balance) => {
                assert_eq!(balance.spendable, 5_000_000_000);
                true
            }
            Err(error)
                if error
                    .downcast_ref::<node::Rejection>()
                    .is_some_and(|reason| reason.to_string() == "busy") =>
            {
                false
            }
            Err(error) => panic!("source wallet balance failed: {error}"),
        }
    });
    assert!(
        session
            .review_payment(&mut source_wallet, &destination, amount, 0)
            .is_err()
    );
    assert!(
        session
            .authorize_payment(&mut source_wallet, &outbox)
            .is_err()
    );
    retry_state_contention(|| stale.review_payment(&mut source_wallet, &destination, amount, fee))
        .unwrap();
    retry_state_contention(|| {
        session.review_payment(&mut source_wallet, &destination, amount, fee)
    })
    .unwrap();
    assert!(
        session
            .authorize_payment(&mut source_wallet, &existing)
            .is_err()
    );
    assert_eq!(std::fs::read(&existing).unwrap(), b"unchanged");
    let review = retry_state_contention(|| {
        session.review_payment(&mut source_wallet, &destination, amount, fee)
    })
    .unwrap();
    assert_eq!(review.total, 500_000_990);
    assert_eq!(review.input_count, 1);
    let draft = session
        .authorize_payment(&mut source_wallet, &outbox)
        .unwrap();
    assert!(
        session
            .authorize_payment(&mut source_wallet, &outbox)
            .is_err()
    );
    assert_eq!(draft.body().inputs, vec![prev]);
    assert_eq!(draft.body().outputs[1].amount, 5_000_000_000 - fee - amount);
    let signed = std::fs::read(&outbox).unwrap();
    assert_eq!(signed, draft.encode());
    let signed = Transaction::decode(&signed).unwrap();
    let id = retry_state_contention(|| source_wallet.submit_transaction(&signed)).unwrap();
    assert!(
        stale
            .authorize_payment(&mut source_wallet, &existing)
            .is_err()
    );
    assert_eq!(
        source_wallet.transaction_status(&id).unwrap(),
        TransactionStatus::Pending
    );
    let pending = source_wallet.history(&recipient, None).unwrap();
    assert_eq!(pending.entries.len(), 1);
    assert_eq!(pending.entries[0].id, id);
    assert_eq!(pending.entries[0].height, 0);
    assert_eq!(pending.entries[0].net, 499_999_990);
    let debits = source_wallet.history(&owner, None).unwrap();
    assert_eq!(
        debits.entries.iter().find(|row| row.id == id).unwrap().net,
        -500_000_990
    );
    let competing = Transaction::authorize(
        Body {
            network: Network::Regtest,
            height: 0,
            extra: 0,
            inputs: vec![prev],
            outputs: vec![Output {
                owner,
                amount: 4_999_998_000,
            }],
        },
        &[&key],
    )
    .unwrap();
    let conflict =
        retry_state_contention(|| source_wallet.submit_transaction(&competing)).unwrap_err();
    assert_eq!(
        conflict.downcast_ref::<Rejection>().unwrap().to_string(),
        "mempool-conflict"
    );
    drop(source_wallet);
    for follower in &followers {
        await_result("transaction relay", || {
            Client::connect(follower.peer, &wallet, Service::Wallet)
                .and_then(|mut client| client.balance(&recipient))
                .is_ok_and(|balance| balance.incoming == amount && balance.spendable == 0)
        });
    }
    let mut source_miner = Client::connect(source.peer, &miner, Service::Peer).unwrap();
    let fourth = mine_at(&mut source_miner, &owner, epoch + 160, 3);
    drop(source_miner);
    assert_eq!(fourth.transactions().len(), 2);
    for follower in &followers {
        await_result("four-block convergence", || {
            Client::connect(follower.peer, &wallet, Service::Wallet)
                .and_then(|mut client| client.balance(&recipient))
                .is_ok_and(|balance| {
                    balance.status.tip == fourth.header.id()
                        && balance.spendable == amount
                        && balance.incoming == 0
                })
        });
    }
    let mut source_wallet = Client::connect(source.peer, &wallet, Service::Wallet).unwrap();
    assert_eq!(
        source_wallet.transaction_status(&id).unwrap(),
        TransactionStatus::Confirmed(4)
    );
    let confirmed = source_wallet.history(&recipient, None).unwrap();
    assert_eq!(confirmed.entries.len(), 1);
    assert_eq!(confirmed.entries[0].net, 499_999_990);
    assert_eq!(confirmed.entries[0].height, 4);
    assert_eq!(confirmed.status.tip, fourth.header.id());

    // Mining and syncing the competing branch can outlast a session's idle budget.
    drop(source_wallet);
    let mut rival = Process::start(&scratch.0.join("node-5.redb"), &wallet, None);
    let mut rival_miner = Client::connect(rival.peer, &miner, Service::Peer).unwrap();
    let mut alternate = Vec::new();
    for step in 1..=3 {
        alternate.push(mine_at(
            &mut rival_miner,
            &recipient,
            epoch + step,
            50 + step,
        ));
    }
    let mut source_miner = Client::connect(source.peer, &miner, Service::Peer).unwrap();
    for (position, block) in alternate.iter().enumerate() {
        assert_eq!(
            retry_state_contention(|| source_miner.submit_block(block)).unwrap(),
            position == 2
        );
    }
    drop(source_miner);
    let winning = alternate.last().unwrap().header.id();
    for follower in &followers {
        await_result("shorter greater-work network fork", || {
            Client::connect(follower.peer, &wallet, Service::Wallet)
                .and_then(|mut client| client.balance(&recipient))
                .is_ok_and(|balance| {
                    balance.status.tip == winning
                        && balance.status.height == 3
                        && balance.spendable == 5_000_000_000
                        && balance.immature == 10_000_000_000
                })
        });
    }
    let mut source_wallet = Client::connect(source.peer, &wallet, Service::Wallet).unwrap();
    assert_eq!(
        source_wallet.transaction_status(&id).unwrap(),
        TransactionStatus::Unknown
    );
    let replaced = source_wallet.history(&recipient, None).unwrap();
    assert_eq!(replaced.status.tip, winning);
    assert_eq!(replaced.entries.len(), 3);
    assert!(
        replaced
            .entries
            .iter()
            .all(|row| row.coinbase && row.net == 5_000_000_000)
    );
    assert!(
        source_wallet
            .history(&recipient, Some((confirmed.status.tip, 4, id)))
            .is_err()
    );
    assert!(rival.stop());
    assert!(source.stop());
    let mut survivor = Client::connect(followers[0].peer, &miner, Service::Peer).unwrap();
    let surviving_block = mine_at(&mut survivor, &recipient, epoch + 4, 100);
    let winning = surviving_block.header.id();
    for follower in &followers[1..] {
        await_result("peer discovery survives seed shutdown", || {
            Client::connect(follower.peer, &wallet, Service::Wallet)
                .and_then(|mut client| client.status())
                .is_ok_and(|status| status.tip == winning)
        });
    }
    let (first, remaining) = followers.split_first_mut().unwrap();
    first.crash();
    for follower in remaining {
        assert!(follower.stop());
    }
    let interrupted = scratch.0.join("node-1.redb");
    let recovered = scratch.0.join("recovered.redb");
    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let original = std::fs::read(&interrupted).unwrap();
    assert_eq!(
        Store::recover(Network::Regtest, &interrupted, &recovered, clock).unwrap(),
        winning
    );
    assert_eq!(std::fs::read(interrupted).unwrap(), original);
    let mut restarted = Process::start(&recovered, &wallet, None);
    let mut client = Client::connect(restarted.peer, &wallet, Service::Wallet).unwrap();
    assert_eq!(client.status().unwrap().tip, winning);
    assert_eq!(
        client.balance(&recipient).unwrap().spendable,
        10_000_000_000
    );
    let recovered_history = client.history(&recipient, None).unwrap();
    assert_eq!(
        recovered_history
            .entries
            .iter()
            .map(|row| row.net)
            .sum::<i64>(),
        20_000_000_000
    );
    assert_eq!(recovered_history.status.tip, winning);
    assert!(restarted.stop());
}
