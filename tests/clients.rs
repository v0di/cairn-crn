use base64::{Engine, engine::general_purpose::STANDARD};
use cairn::{
    Network, crypto,
    header_chain::HeaderChain,
    ledger::Block,
    light_wallet::{FilterPolicy, WalletScan},
    node,
    operator::{Launch, RunningNode},
    pow::{self, MEMORY_KIB},
    store::Store,
    wallet::Recovery,
    wallet_client::Workspace,
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let mut name = [0; 16];
        getrandom::getrandom(&mut name).unwrap();
        let path = std::env::temp_dir().join(format!("cairn-client-{}", hex::encode(name)));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "local wallet catch-up measurement"]
fn measure_wallet_catchup() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let mut node = RunningNode::start_with_services(
        Launch {
            network,
            directory: profile.0.join("node"),
            bind: "127.0.0.1:0".parse().unwrap(),
            advertise: None,
            bootstrap: vec![],
            wallet_ids: Default::default(),
            open_peers: true,
            prune: None,
        },
        b"isolated measurement operator",
        true,
        node::PublicServices {
            wallet_sync: true,
            mining: false,
        },
    )
    .unwrap();
    let peer = node.advertised_peer();
    let password = b"isolated measurement wallet";
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet
        .execute(
            json!({"op":"connect-node","name":"Measurement",
        "address":peer.endpoint.to_string(),"fingerprint":hex::encode(peer.id),"mode":"trusted"}),
            &[],
        )
        .unwrap();
    wallet
        .execute(json!({"op":"create-wallet","name":"Measurement"}), password)
        .unwrap();
    let opened = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let owner = crypto::decode_address(network, opened["address"].as_str().unwrap()).unwrap();
    node.mine(owner, 1, 64).unwrap();
    let deadline = Instant::now() + Duration::from_secs(180);
    while node.status().unwrap().height < 48 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    node.stop_mining().unwrap();
    let tip = node.status().unwrap();
    let stop = AtomicBool::new(false);
    let mut clients =
        [node::Client::connect_public(peer, cairn::transport::Service::WalletSync).unwrap()];
    let mut headers = HeaderChain::new(network).unwrap();
    let started = Instant::now();
    headers.synchronize(&mut clients[0], &stop).unwrap();
    let header_ms = started.elapsed().as_millis();
    for address in [owner, [3; 64]] {
        let mut scan = WalletScan::new(network, [address]);
        let started = Instant::now();
        scan.synchronize(
            &headers,
            &mut clients,
            FilterPolicy::TrustConfiguredNode,
            &stop,
        )
        .unwrap();
        let elapsed = started.elapsed().as_millis();
        let balance = scan.balance(&headers).unwrap();
        assert_eq!(balance.status, tip);
        let expected = if address == owner {
            u64::from(tip.height) * 5_000_000_000
        } else {
            0
        };
        assert_eq!(balance.spendable + balance.immature, expected);
        println!(
            "height={} headers_ms={header_ms} rewards={} scan_ms={elapsed}",
            tip.height,
            address == owner
        );
    }
    let follow = json!({"op":"refresh","wallet":true,"follow":true});
    for pass in ["cold", "restart"] {
        let start = Instant::now();
        for round in 1..=20 {
            let view = wallet.execute(follow.clone(), &[]).unwrap();
            let sync = &view["node"]["walletSync"];
            println!(
                "{pass} round={round} verified={} scanned={} elapsed_ms={}",
                sync["verifiedHeight"],
                sync["scannedHeight"],
                start.elapsed().as_millis()
            );
            if sync["complete"] == true {
                assert_eq!(
                    view["view"]["balance"]["confirmed"],
                    (u64::from(tip.height) * 5_000_000_000).to_string()
                );
                break;
            }
            assert!(view["view"].is_null());
            assert!(round < 20);
        }
        drop(wallet);
        wallet = Workspace::open(&profile.0, network.name()).unwrap();
        wallet.execute(json!({"op":"unlock"}), password).unwrap();
    }
    wallet
        .execute(json!({"op":"create-wallet","name":"Empty"}), password)
        .unwrap();
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let start = Instant::now();
    for round in 1..=20 {
        let view = wallet.execute(follow.clone(), &[]).unwrap();
        let sync = &view["node"]["walletSync"];
        if sync["complete"] == true && sync["backgroundSynced"] == 1 {
            assert_eq!(view["view"]["balance"]["confirmed"], "0");
            println!(
                "two wallets: rounds={round} elapsed_ms={}",
                start.elapsed().as_millis()
            );
            break;
        }
        assert!(round < 20);
    }
    drop(wallet);
    drop(clients);
    node.stop().unwrap();
}

#[test]
#[ignore = "bounded multi-node endurance workload"]
fn sustained_authenticated_sync_and_reconnect() {
    let seconds = std::env::var("CAIRN_ENDURANCE_SECONDS").map_or(90, |value| {
        value.parse::<u64>().expect("endurance duration")
    });
    assert!((30..=300).contains(&seconds));
    let profile = Profile::new();
    let network = Network::Regtest;
    let config = |name: &str, bootstrap| Launch {
        network,
        directory: profile.0.join(name),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap,
        wallet_ids: Default::default(),
        open_peers: true,
        prune: None,
    };
    let services = node::PublicServices {
        wallet_sync: true,
        mining: true,
    };
    let password = b"disposable endurance node";
    let mut source =
        RunningNode::start_with_services(config("source", vec![]), password, true, services)
            .unwrap();
    let source_peer = source.advertised_peer();
    let mut follower_config = config("follower", vec![source_peer]);
    let mut follower =
        RunningNode::start_with_services(follower_config.clone(), password, true, services)
            .unwrap();
    follower_config.bind = follower.listen();
    let follower_peer = follower.advertised_peer();
    wait_until(|| {
        source
            .local_status()
            .is_ok_and(|status| status.peer_count == 1)
            && follower
                .local_status()
                .is_ok_and(|status| status.peer_count == 1)
    });

    let owner = [17; 64];
    let stop = AtomicBool::new(false);
    let mut headers = HeaderChain::new(network).unwrap();
    let mut scan = WalletScan::new(network, [owner]);
    let wallet_client =
        |peer| node::Client::connect_public(peer, cairn::transport::Service::WalletSync);
    let mut clients = [wallet_client(follower_peer).unwrap()];
    let started = Instant::now();
    let mut expected = source.status().unwrap();
    let mut samples = 0;
    let mut reconnect_ms = 0;
    let mut sync_ms = Vec::new();
    let mut scans_ms = Vec::new();
    for phase in 0..3 {
        if phase == 1 {
            let before = Instant::now();
            assert_eq!(clients[0].status().unwrap(), expected);
            // Drop the client before stopping its disposable node.
            drop(clients);
            follower.stop().unwrap();
            drop(follower);
            wait_until(|| {
                source
                    .local_status()
                    .is_ok_and(|status| status.peer_count == 0)
            });
            follower = RunningNode::start_with_services(
                follower_config.clone(),
                password,
                false,
                services,
            )
            .unwrap();
            assert_eq!(follower.advertised_peer(), follower_peer);
            wait_until(|| {
                source
                    .local_status()
                    .is_ok_and(|status| status.peer_count == 1)
                    && follower
                        .local_status()
                        .is_ok_and(|status| status.peer_count == 1)
            });
            reconnect_ms = before.elapsed().as_millis();
            clients = [wallet_client(follower_peer).unwrap()];
        }
        let height = expected.height;
        source.mine(owner, 1, 64).unwrap();
        wait_until(|| source.status().is_ok_and(|status| status.height > height));
        source.stop_mining().unwrap();
        expected = source.status().unwrap();
        let before = Instant::now();
        wait_until(|| follower.status().is_ok_and(|status| status == expected));
        sync_ms.push(before.elapsed().as_millis());
        let before = Instant::now();
        headers.synchronize(&mut clients[0], &stop).unwrap();
        scan.synchronize(
            &headers,
            &mut clients,
            FilterPolicy::TrustConfiguredNode,
            &stop,
        )
        .unwrap();
        scans_ms.push(before.elapsed().as_millis());
        let balance = scan.balance(&headers).unwrap();
        assert_eq!(balance.status, expected);
        assert_eq!(
            balance.spendable + balance.immature,
            u64::from(expected.height) * 5_000_000_000
        );
        let deadline = started + Duration::from_secs(seconds * (phase + 1) / 3);
        loop {
            assert_eq!(clients[0].status().unwrap(), expected);
            assert_eq!(
                wallet_client(source_peer).unwrap().status().unwrap(),
                expected
            );
            for node in [&source, &follower] {
                wait_until(|| match node.local_status() {
                    Ok(status) => {
                        assert_eq!(status.peer_count, 1);
                        true
                    }
                    Err(error)
                        if error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                            error.kind() == std::io::ErrorKind::WouldBlock
                        }) =>
                    {
                        false
                    }
                    Err(error) => panic!("cannot sample disposable node status: {error}"),
                });
            }
            samples += 1;
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    }
    drop(clients);
    follower.stop().unwrap();
    source.stop().unwrap();
    drop((follower, source));
    let mut disk_bytes = Vec::new();
    for name in ["source", "follower"] {
        let file = profile.0.join(name).join("chain.redb");
        let archive = Store::open(network, &file, cairn::now()).unwrap();
        archive.verify(cairn::now()).unwrap();
        assert_eq!(archive.tip_id(), expected.tip);
        disk_bytes.push(std::fs::metadata(file).unwrap().len());
    }
    eprintln!(
        "CAIRN_ENDURANCE {}",
        json!({
            "seconds": started.elapsed().as_secs_f64(),
            "sampleCount": samples,
            "blocks": expected.height,
            "relayMs": sync_ms,
            "walletRefreshMs": scans_ms,
            "restartMs": reconnect_ms,
            "archiveBytes": disk_bytes,
        })
    );
}

#[test]
fn miner_reports_verified_height_and_template_before_hashing() {
    use cairn::miner::{self, Event};
    let profile = Profile::new();
    let network = Network::Regtest;
    let config = Launch {
        network,
        directory: profile.0.join("miner-node"),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap: Vec::new(),
        wallet_ids: Default::default(),
        open_peers: true,
        prune: None,
    };
    let mut server = RunningNode::start_with_services(
        config,
        b"isolated miner fixture",
        true,
        node::PublicServices {
            wallet_sync: false,
            mining: true,
        },
    )
    .unwrap();
    let mut stages = Vec::new();
    let stop = AtomicBool::new(false);
    miner::mine(
        miner::Config {
            network,
            endpoints: &[server.advertised_peer()],
            discover: false,
            reward: [8; 64],
            workers: 1,
            memory_kib: MEMORY_KIB,
        },
        &stop,
        |event| {
            match event {
                Event::Connecting => stages.push("connect"),
                Event::Checking {
                    verified_height: 0,
                    reported_height: Some(0),
                    node: 1,
                    nodes: 1,
                } => stages.push("check"),
                Event::RequestingTemplate { verified_height: 0 } => stages.push("request"),
                Event::Template(_) => stages.push("template"),
                Event::Hashing {
                    height: 1,
                    peers: 1,
                } => {
                    stages.push("hash");
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    return false;
                }
                unexpected => panic!("unexpected mining event: {unexpected:?}"),
            }
            true
        },
    )
    .unwrap();
    assert_eq!(stages, ["connect", "check", "request", "template", "hash"]);
    server.stop().unwrap();
}

#[test]
fn miner_uses_the_provider_on_the_verified_tip_even_when_listed_second() {
    use cairn::miner::{self, Event};

    let profile = Profile::new();
    let network = Network::Regtest;
    let launch = |name: &str| Launch {
        network,
        directory: profile.0.join(name),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap: Vec::new(),
        wallet_ids: Default::default(),
        open_peers: false,
        prune: None,
    };
    let services = node::PublicServices {
        mining: true,
        wallet_sync: false,
    };
    let mut behind =
        RunningNode::start_with_services(launch("behind"), b"behind fixture", true, services)
            .unwrap();
    let mut current =
        RunningNode::start_with_services(launch("current"), b"current fixture", true, services)
            .unwrap();
    current.mine([5; 64], 1, 64).unwrap();
    wait_until(|| current.status().is_ok_and(|status| status.height > 0));
    current.stop_mining().unwrap();
    let expected = current.status().unwrap();
    let endpoints = [behind.advertised_peer(), current.advertised_peer()];
    let mut chosen = None;
    miner::mine(
        miner::Config {
            network,
            endpoints: &endpoints,
            discover: false,
            reward: [6; 64],
            workers: 1,
            memory_kib: MEMORY_KIB,
        },
        &AtomicBool::new(false),
        |event| {
            if let Event::Template(template) = event {
                chosen = Some((template.source, template.header.parent));
                return false;
            }
            true
        },
    )
    .unwrap();
    assert_eq!(chosen, Some((endpoints[1], expected.tip)));
    current.stop().unwrap();
    behind.stop().unwrap();
}

#[test]
fn miner_restarts_at_the_verified_tip_and_recovers_from_reorg_and_cache_damage() {
    use cairn::miner::{self, Event};

    let profile = Profile::new();
    let root = profile.0.join("miner");
    let network = Network::Regtest;
    let mut launch = Launch {
        network,
        directory: profile.0.join("node"),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap: Vec::new(),
        wallet_ids: Default::default(),
        open_peers: true,
        prune: None,
    };
    let services = node::PublicServices {
        wallet_sync: false,
        mining: true,
    };
    let password = b"disposable miner restart node";
    let mut server =
        RunningNode::start_with_services(launch.clone(), password, true, services).unwrap();
    launch.bind = server.advertised_peer().endpoint;
    let pinned = server.advertised_peer();
    server.stop().unwrap();
    drop(server);

    let database = launch.directory.join("chain.redb");
    let genesis = Block::genesis(network).header;
    let append = |store: &mut Store,
                  mut parent: [u8; 64],
                  heights: std::ops::RangeInclusive<u32>,
                  reward| {
        for height in heights {
            let mut block = store
                .chain()
                .template(
                    &parent,
                    genesis.time + u64::from(height),
                    u64::from(height),
                    reward,
                    Vec::new(),
                )
                .unwrap();
            block.header = pow::mine(&block.header, 2048, 1, MEMORY_KIB, &AtomicBool::new(false))
                .unwrap()
                .expect("bounded fixture mining");
            parent = block.header.id();
            store.accept(block, cairn::now()).unwrap();
        }
        parent
    };

    let stable;
    let original;
    {
        let mut store = Store::open(network, &database, cairn::now()).unwrap();
        stable = append(&mut store, genesis.id(), 1..=1, [1; 64]);
        original = append(&mut store, stable, 2..=4, [1; 64]);
        assert_eq!(store.tip_id(), original);
    }
    let run = |initial, height, parent, expect_warning, disconnect_after_verification| {
        let mut first = None;
        let mut template = None;
        let mut warning = false;
        let mut verified = 0;
        let mut disconnected = false;
        let mut retries = 0;
        let stop = AtomicBool::new(false);
        miner::mine_cached(
            miner::Config {
                network,
                endpoints: &[pinned],
                discover: false,
                reward: [4; 64],
                workers: 1,
                memory_kib: MEMORY_KIB,
            },
            &stop,
            |event| {
                match event {
                    Event::Checking {
                        verified_height, ..
                    } => {
                        first.get_or_insert(verified_height);
                        verified = verified_height;
                        if disconnect_after_verification && !disconnected && verified == height {
                            // The real node closes an unused mining session after 30 seconds.
                            disconnected = true;
                            thread::sleep(Duration::from_secs(32));
                        }
                    }
                    Event::CheckpointWarning(_) => warning = true,
                    Event::Template(details) => {
                        template = Some((details.header.height, details.header.parent))
                    }
                    Event::Hashing { .. } => return false,
                    Event::Waiting(error) => {
                        assert_eq!(verified, height, "retry before verifying the expected tip");
                        assert_eq!(error, "no-template-for-verified-tip");
                        retries += 1;
                        assert_eq!(
                            retries, 1,
                            "reconnection did not recover the mining session"
                        );
                    }
                    _ => {}
                }
                true
            },
            &root,
            None,
        )
        .unwrap();
        assert_eq!(first, Some(initial));
        assert_eq!(template, Some((height + 1, parent)));
        assert_eq!(warning, expect_warning);
        if disconnect_after_verification {
            assert_eq!(retries, 1);
        }
        println!(
            "Miner verified {initial} at startup, matched active tip {height}, warning={warning}, retries={retries}"
        );
    };

    let mut server =
        RunningNode::start_with_services(launch.clone(), password, false, services).unwrap();
    assert_eq!(server.advertised_peer(), pinned);
    run(0, 4u32, original, false, false);
    run(4, 4, original, false, false);
    server.stop().unwrap();
    drop(server);

    let fork;
    {
        let mut store = Store::open(network, &database, cairn::now()).unwrap();
        fork = append(&mut store, stable, 2..=5, [2; 64]);
        assert_ne!(original, fork);
        assert_eq!(store.tip_id(), fork);
    }
    let mut server = RunningNode::start_with_services(launch, password, false, services).unwrap();
    run(4, 5, fork, false, true);
    run(5, 5, fork, false, false);

    let directory = root.join("regtest");
    let cache = directory.join("verified-headers.cache");
    let mut bytes = std::fs::read(&cache).unwrap();
    assert_eq!(bytes.len(), 5 * pow::HEADER_BYTES + 28);

    let foreign = root.join("testnet");
    std::fs::create_dir(&foreign).unwrap();
    std::fs::copy(
        directory.join("header-cache.key"),
        foreign.join("header-cache.key"),
    )
    .unwrap();
    std::fs::copy(&cache, foreign.join("verified-headers.cache")).unwrap();
    let mut rejected_foreign = false;
    miner::mine_cached(
        miner::Config {
            network: Network::Testnet,
            endpoints: &[],
            discover: false,
            reward: [4; 64],
            workers: 1,
            memory_kib: MEMORY_KIB,
        },
        &AtomicBool::new(false),
        |event| match event {
            Event::CheckpointWarning(_) => {
                rejected_foreign = true;
                true
            }
            Event::Connecting => false,
            _ => panic!("unexpected foreign checkpoint event: {event:?}"),
        },
        &root,
        None,
    )
    .unwrap();
    assert!(rejected_foreign);

    bytes[12] ^= 1;
    std::fs::write(&cache, &bytes).unwrap();
    run(0, 5, fork, true, false);
    run(5, 5, fork, false, false);
    std::fs::write(&cache, &bytes[..20]).unwrap();
    run(0, 5, fork, true, false);
    run(5, 5, fork, false, false);
    server.stop().unwrap();
}

#[test]
fn miner_profiles_reopen_offline_and_preserve_other_networks_and_pins() {
    use cairn::miner_profiles::Profiles;
    let profile = Profile::new();
    let connection = |network, id| node::Peer {
        network,
        endpoint: "127.0.0.1:39702".parse().unwrap(),
        id: [id; 64],
    };
    let main = connection(Network::Mainnet, 12);
    let test = connection(Network::Testnet, 13);
    let saved = Profiles::new(&profile.0);
    assert_eq!(saved.load().unwrap(), (Network::Regtest, Vec::new()));
    let path = profile.0.join("connections.json");
    std::fs::write(&path, br#"{"network":"regtest","nodes":[]}"#).unwrap();
    assert!(saved.settings().unwrap().2);
    saved.set_discovery(false).unwrap();
    saved.select_network(Network::Testnet).unwrap();
    saved.add(test).unwrap();
    saved.add(main).unwrap();
    let reopened = Profiles::new(&profile.0);
    assert!(!reopened.settings().unwrap().2);
    assert_eq!(
        reopened.load().unwrap(),
        (Network::Testnet, vec![test, main])
    );
    assert!(reopened.add(connection(Network::Testnet, 14)).is_err());
    assert!(reopened.add(connection(Network::Regtest, 0)).is_err());
    assert_eq!(reopened.remove(test).unwrap(), [main]);
    assert_eq!(saved.load().unwrap(), (Network::Testnet, vec![main]));
    std::fs::write(&path, b"{").unwrap();
    assert!(reopened.load().is_err());
    assert!(reopened.add(test).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"{");
}

#[test]
fn trusted_wallet_uses_saved_fallback_and_keeps_the_preferred_node() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let password = b"disposable wallet failover fixture";
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet
        .execute(json!({"op":"create-wallet","name":"Failover"}), password)
        .unwrap();
    let unlocked = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let owner = crypto::decode_address(network, unlocked["address"].as_str().unwrap()).unwrap();
    let configs: Vec<_> = ["preferred", "backup", "public"]
        .into_iter()
        .map(|name| Launch {
            network,
            directory: profile.0.join(name),
            bind: "127.0.0.1:0".parse().unwrap(),
            advertise: None,
            bootstrap: Vec::new(),
            wallet_ids: Default::default(),
            open_peers: true,
            prune: None,
        })
        .collect();
    let mut block = None;
    for config in &configs {
        std::fs::create_dir(&config.directory).unwrap();
        let mut store = Store::create(network, &config.directory.join("chain.redb")).unwrap();
        let block = block.get_or_insert_with(|| {
            let mut next = store
                .chain()
                .template(
                    &store.tip_id(),
                    store.chain().tip().time + 1,
                    1,
                    owner,
                    Vec::new(),
                )
                .unwrap();
            next.header = pow::mine(&next.header, 2048, 1, MEMORY_KIB, &AtomicBool::new(false))
                .unwrap()
                .expect("bounded fixture mining");
            next
        });
        store.accept(block.clone(), cairn::now()).unwrap();
    }
    let mut nodes: Vec<_> = configs
        .iter()
        .cloned()
        .map(|config| {
            RunningNode::start_with_services(
                config,
                b"disposable node failover fixture",
                true,
                node::PublicServices {
                    wallet_sync: true,
                    mining: false,
                },
            )
            .unwrap()
        })
        .collect();
    let peers: Vec<_> = nodes.iter().map(RunningNode::advertised_peer).collect();
    for (index, peer) in peers.iter().enumerate() {
        let mode = if index == 2 { "public" } else { "trusted" };
        let request = json!({"op":"connect-node","name":format!("Fixture node {index}"),
            "address":peer.endpoint.to_string(),"fingerprint":hex::encode(peer.id),"mode":mode});
        wallet.execute(request, &[]).unwrap();
    }
    let preferred = peers[0].endpoint.to_string();
    let backup = peers[1].endpoint.to_string();
    let id = hex::encode(peers[0].id);
    wallet
        .execute(json!({"op":"use-node","id":id}), &[])
        .unwrap();
    let refresh = json!({"op":"refresh","wallet":true,"expectedNode":id});
    wait_until(|| {
        let result = wallet.execute(refresh.clone(), &[]).unwrap();
        result["node"]["endpoint"] == preferred
            && result["view"]["balance"]["immature"] == "5000000000"
    });
    nodes[0].stop().unwrap();
    wait_until(|| {
        let result = wallet.execute(refresh.clone(), &[]).unwrap();
        result["node"]["endpoint"] == backup
            && result["node"]["usingFallback"] == true
            && result["view"]["balance"]["immature"] == "5000000000"
    });
    let metadata = wallet.execute(json!({"op":"workspace"}), &[]).unwrap();
    assert_eq!(metadata["endpoint"], preferred);
    nodes[1].stop().unwrap();
    wait_until(|| {
        let result = wallet.execute(refresh.clone(), &[]).unwrap();
        result["node"]["state"] == "disconnected" && result["view"].is_null()
    });
    assert!(node::Client::connect_public(peers[2], cairn::transport::Service::WalletSync).is_ok());
    nodes[2].stop().unwrap();
    drop(nodes);

    // Recreate the preferred node in the same folder and on the same address.
    let mut replacement_config = configs[0].clone();
    replacement_config.bind = peers[0].endpoint;
    for name in ["chain.redb", "node.idn"] {
        std::fs::remove_file(replacement_config.directory.join(name)).unwrap();
    }
    let mut replacement = RunningNode::start_with_services(
        replacement_config,
        b"disposable node failover fixture",
        true,
        node::PublicServices {
            wallet_sync: true,
            mining: false,
        },
    )
    .unwrap();
    assert_ne!(replacement.advertised_peer().id, peers[0].id);
    let pinned = wallet.execute(refresh, &[]).unwrap();
    assert_eq!(pinned["node"]["state"], "disconnected");
    assert!(pinned["view"].is_null());

    let mut confirm = json!({"op":"connect-node","name":"Replacement",
        "address":preferred,"mode":"trusted"});
    assert_eq!(
        wallet
            .execute(confirm.clone(), &[])
            .unwrap_err()
            .to_string(),
        "node-trust-confirmation"
    );
    confirm["op"] = json!("replace-node-trust");
    wallet.execute(confirm, &[]).unwrap();
    let update = wallet
        .execute(json!({"op":"refresh","wallet":true}), &[])
        .unwrap();
    assert_eq!(update["node"]["chain"]["height"], 0);
    assert_eq!(update["node"]["walletSync"]["verifiedHeight"], 0);
    assert_eq!(update["node"]["walletSync"]["scannedHeight"], 0);
    assert_eq!(update["node"]["walletSync"]["previousVerifiedHeight"], 1);
    assert_eq!(
        update["node"]["walletSync"]["problem"],
        "wallet-node-behind"
    );
    assert_eq!(update["node"]["walletSync"]["complete"], false);
    assert!(update["view"].is_null());
    assert!(
        wallet
            .execute(
                json!({"op":"prepare","address":unlocked["address"],
        "amount":"1","fee":"1000"}),
                &[]
            )
            .is_err()
    );
    replacement.stop().unwrap();
}

#[test]
fn authorized_wallet_waits_for_its_behind_backup_then_switches_automatically() {
    use cairn::transport::{Identity, Service};
    let profile = Profile::new();
    let network = Network::Regtest;
    let password = b"disposable authorized failover";
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let identity = wallet
        .execute(json!({"op":"connection-identity"}), password)
        .unwrap();
    let wallet_id = hex::decode(identity["connectionIdentity"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    wallet
        .execute(
            json!({"op":"create-wallet","name":"Authorized test"}),
            password,
        )
        .unwrap();
    let addr = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let owner = crypto::decode_address(network, addr["address"].as_str().unwrap()).unwrap();
    let launch = |name: &str| Launch {
        network,
        directory: profile.0.join(name),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap: Vec::new(),
        wallet_ids: [wallet_id].into(),
        open_peers: true,
        prune: None,
    };
    let mut preferred = RunningNode::start(launch("primary"), password).unwrap();
    let mut backup = RunningNode::start(launch("backup"), password).unwrap();
    for (name, peer) in [
        ("Primary", preferred.advertised_peer()),
        ("Backup", backup.advertised_peer()),
    ] {
        wallet
            .execute(
                json!({"op":"connect-node","name":name,"address":peer.endpoint.to_string(),
            "fingerprint":hex::encode(peer.id)}),
                &[],
            )
            .unwrap();
    }
    let id = hex::encode(preferred.advertised_peer().id);
    wallet
        .execute(json!({"op":"use-node","id":id}), &[])
        .unwrap();
    let miner = Identity::generate(network).unwrap();
    let mut peer =
        node::Client::connect(preferred.advertised_peer(), &miner, Service::Peer).unwrap();
    let mut block = peer.template(&owner, 77).unwrap();
    block.header = pow::mine(&block.header, 2048, 1, MEMORY_KIB, &AtomicBool::new(false))
        .unwrap()
        .expect("bounded fixture mining");
    assert!(peer.submit_block(&block).unwrap());
    drop(peer);
    let refresh = json!({"op":"refresh","wallet":true,"expectedNode":id});
    let live = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(live["view"]["balance"]["immature"], "5000000000");
    preferred.stop().unwrap();
    let behind = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(behind["node"]["problem"], "wallet-fallback-behind");
    assert!(behind["view"].is_null());

    let backup_peer = backup.advertised_peer();
    let mut peer = node::Client::connect(backup_peer, &miner, Service::Peer).unwrap();
    assert!(peer.submit_block(&block).unwrap());
    drop(peer);
    let recovered = wallet.execute(refresh, &[]).unwrap();
    assert_eq!(recovered["node"]["usingFallback"], true);
    assert_eq!(
        recovered["node"]["endpoint"],
        backup_peer.endpoint.to_string()
    );
    assert_eq!(recovered["view"]["balance"], live["view"]["balance"]);
    backup.stop().unwrap();
}

#[test]
fn address_only_wallet_trust_is_explicit_persistent_and_bound_to_the_review() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let mut cfg = Launch {
        network,
        directory: profile.0.join("first"),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap: Vec::new(),
        wallet_ids: Default::default(),
        open_peers: true,
        prune: None,
    };
    let services = node::PublicServices {
        wallet_sync: true,
        mining: false,
    };
    let password = b"disposable operator fixture";
    let mut server =
        RunningNode::start_with_services(cfg.clone(), password, true, services).unwrap();
    let first = server.advertised_peer();
    cfg.bind = first.endpoint;
    let connect =
        json!({"op":"connect-node","name":"Local","address":first.endpoint,"mode":"public"});
    let mut approve = connect.clone();
    approve["op"] = json!("replace-node-trust");
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    assert_eq!(
        wallet
            .execute(connect.clone(), &[])
            .unwrap_err()
            .to_string(),
        "node-trust-confirmation"
    );
    assert!(
        wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["nodes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let mut different = approve.clone();
    different["mode"] = json!("trusted");
    assert!(wallet.execute(different, &[]).is_err());
    assert!(wallet.execute(approve.clone(), &[]).is_err());
    assert!(wallet.execute(connect.clone(), &[]).is_err());
    wallet.execute(approve.clone(), &[]).unwrap();
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet.execute(connect.clone(), &[]).unwrap();
    let settings = profile.0.join("wallet-workspace-v2/regtest/settings.json");
    let pinned = std::fs::read(&settings).unwrap();
    let store: Value = serde_json::from_slice(&pinned).unwrap();
    assert!(store["nodes"][hex::encode(first.id)]["code"].is_null());
    assert_eq!(
        store["nodes"][hex::encode(first.id)]["fingerprint"],
        hex::encode(first.id)
    );
    assert!(
        node::Client::probe_public(network, first.endpoint, cairn::transport::Service::Mining)
            .is_err()
    );
    server.stop().unwrap();
    cfg.directory = profile.0.join("second");
    let mut second = RunningNode::start_with_services(cfg, password, true, services).unwrap();
    let next = second.advertised_peer();
    assert_ne!(next.id, first.id);
    assert_eq!(
        wallet.execute(connect, &[]).unwrap_err().to_string(),
        "node-trust-confirmation"
    );
    assert_eq!(std::fs::read(&settings).unwrap(), pinned);
    wallet.execute(approve, &[]).unwrap();
    let changed: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(
        changed["nodes"][hex::encode(next.id)]["fingerprint"],
        hex::encode(next.id)
    );
    second.stop().unwrap();
}

#[test]
fn password_policy_applies_to_new_secrets_but_preserves_legacy_recovery() {
    let profile = Profile::new();
    let mut wallet = Workspace::open(&profile.0, "regtest").unwrap();
    let create = json!({"op":"create-wallet","name":"New"});
    for length in [0, 1, 8, 11, 1025] {
        let password = vec![b'x'; length];
        assert!(wallet.execute(create.clone(), &password).is_err());
        assert!(
            wallet
                .execute(json!({"op":"connection-identity"}), &password)
                .is_err()
        );
    }
    assert_eq!(
        wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["wallets"],
        json!([])
    );
    assert!(cairn::wallet_file::check_new_password(&[b'x'; 1024]).is_ok());
    let created = wallet.execute(create, "éééééé".as_bytes()).unwrap();
    assert_eq!(created["hasWallet"], true);
    let legacy = Recovery::generate(Network::Regtest)
        .unwrap()
        .seal(b"old")
        .unwrap();
    wallet
        .execute(
            json!({"op":"restore-wallet","name":"Older","envelope":STANDARD.encode(legacy)}),
            b"old",
        )
        .unwrap();
    assert!(wallet.execute(json!({"op":"unlock"}), b"old").is_ok());
}

#[test]
fn directory_limit_is_visible_and_does_not_hide_the_selected_wallet() {
    let profile = Profile::new();
    let mut wallet = Workspace::open(&profile.0, "regtest").unwrap();
    let created = wallet
        .execute(
            json!({"op":"create-wallet","name":"Selected"}),
            b"isolated fixture",
        )
        .unwrap();
    let folder = PathBuf::from(created["walletDirectory"].as_str().unwrap());
    for index in 0..1024 {
        std::fs::write(folder.join(format!("{index}.txt")), b"").unwrap();
    }
    let view = wallet.execute(json!({"op":"workspace"}), &[]).unwrap();
    assert_eq!(view["walletDirectoryIssue"], "wallet-list-limit");
    assert_eq!(view["walletId"], created["walletId"]);
}

#[test]
fn recipients_are_network_scoped_and_survive_restart_without_changing_the_address() {
    let profile = Profile::new();
    let password = b"recipient fixture password";
    let mut wallet = Workspace::open(&profile.0, "regtest").unwrap();
    wallet
        .execute(json!({"op":"create-wallet","name":"Test"}), password)
        .unwrap();
    let address = crypto::address(Network::Regtest, &[4; 64]);
    let save = json!({"op":"save-recipient","address":address,"name":"Alice"});
    assert!(wallet.execute(save.clone(), &[]).is_err());
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    for invalid in [
        crypto::address(Network::Testnet, &[4; 64]),
        "invalid".into(),
    ] {
        assert!(
            wallet
                .execute(
                    json!({"op":"save-recipient","address":invalid,"name":"Bob"}),
                    &[]
                )
                .is_err()
        );
    }
    wallet.execute(save.clone(), &[]).unwrap();
    assert!(wallet.execute(save, &[]).is_err());
    for invalid in [" ", "bad\u{202e}label"] {
        assert!(
            wallet
                .execute(
                    json!({"op":"rename-recipient","address":address,"name":invalid}),
                    &[]
                )
                .is_err()
        );
    }
    wallet
        .execute(
            json!({"op":"rename-recipient","address":address,"name":"New name"}),
            &[],
        )
        .unwrap();
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, "regtest").unwrap();
    assert!(wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["recipients"].is_null());
    let state = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    assert_eq!(
        state["recipients"],
        json!([{"address":address,"name":"New name"}])
    );
    let removed = wallet
        .execute(json!({"op":"remove-recipient","address":address}), &[])
        .unwrap();
    assert_eq!(removed["recipients"], json!([]));
    assert_eq!(
        wallet
            .execute(json!({"op":"switch-network","network":"testnet"}), &[])
            .unwrap()["recipients"],
        Value::Null
    );
}

#[test]
fn sync_all_wallets_preserves_selection_and_promotes_only_the_matching_scan() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let mut node = RunningNode::start_with_services(
        Launch {
            network,
            directory: profile.0.join("node"),
            bind: "127.0.0.1:0".parse().unwrap(),
            advertise: None,
            bootstrap: vec![],
            wallet_ids: Default::default(),
            open_peers: true,
            prune: None,
        },
        b"operator fixture",
        true,
        node::PublicServices {
            wallet_sync: true,
            mining: false,
        },
    )
    .unwrap();
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let peer = node.advertised_peer();
    let password = b"wallet fixture password";
    let state = wallet.execute(json!({"op":"workspace"}), &[]).unwrap();
    assert_eq!(state["syncAllWallets"], true);
    wallet
        .execute(
            json!({"op":"connect-node","name":"Local",
        "address":peer.endpoint.to_string(),"fingerprint":hex::encode(peer.id),"mode":"trusted"}),
            &[],
        )
        .unwrap();
    let mut ids = Vec::new();
    for name in ["Rewards", "Reserve", "Active"] {
        let created = wallet
            .execute(json!({"op":"create-wallet","name":name}), password)
            .unwrap();
        ids.push(created["walletId"].clone());
    }
    let opened = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let owner = crypto::decode_address(
        network,
        opened["wallets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == ids[0])
            .unwrap()["address"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    node.mine(owner, 1, 64).unwrap();
    wait_until(|| node.status().is_ok_and(|s| s.height >= 9));
    node.stop_mining().unwrap();
    let tip = node.status().unwrap();
    let follow = json!({"op":"refresh","wallet":true,"follow":true});
    let mut rounds = 0;
    wait_until(|| {
        let result = wallet.execute(follow.clone(), &[]).unwrap();
        rounds += 1;
        if rounds <= 6 {
            eprintln!("round {rounds} status {}", result["node"]["walletSync"]);
        }
        if result["view"].is_object() {
            assert_eq!(result["view"]["balance"]["confirmed"], "0");
            assert_eq!(result["view"]["address"], opened["address"]);
        }
        result["node"]["walletSync"]["backgroundSynced"] == 2
    });
    let state = wallet.execute(json!({"op":"workspace"}), &[]).unwrap();
    assert_eq!(state["walletId"], ids[2]);
    assert_eq!(state["locked"], false);
    let root = profile.0.join("wallet-workspace-v2/regtest");
    assert!(
        !root
            .join(format!("{}.scan.cache", ids[0].as_str().unwrap()))
            .exists()
    );
    let select = json!({"op":"select-wallet","id":ids[0]});
    let selected = wallet.execute(select, &[]).unwrap();
    assert_eq!(selected["locked"], true);
    let locked = wallet.execute(follow.clone(), &[]).unwrap();
    assert!(locked["view"].is_null());
    assert_eq!(locked["node"]["walletSync"]["scannedHeight"], tip.height);
    assert!(
        wallet
            .execute(json!({"op":"unlock"}), b"incorrect password")
            .is_err()
    );
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let result = wallet.execute(follow.clone(), &[]).unwrap();
    assert_eq!(
        result["view"]["balance"]["confirmed"],
        (u64::from(tip.height) * 5_000_000_000).to_string()
    );
    assert_ne!(result["view"]["address"], opened["address"]);
    let toggle = |enabled| json!({"op":"set-sync-all-wallets","enabled":enabled});
    assert!(wallet.execute(toggle(json!("off")), &[]).is_err());
    wallet.execute(toggle(json!(false)), &[]).unwrap();
    let result = wallet.execute(follow.clone(), &[]).unwrap();
    assert_eq!(result["node"]["walletSync"]["backgroundTotal"], 0);
    assert_eq!(result["node"]["walletSync"]["complete"], true);
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    assert_eq!(
        wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["syncAllWallets"],
        false
    );
    wallet.execute(toggle(json!(true)), &[]).unwrap();
    let path = root.join("wallets").join(ids[1].as_str().unwrap());
    std::fs::rename(&path, profile.0.join("removed.wallet")).unwrap();
    wait_until(|| {
        let result = wallet.execute(follow.clone(), &[]).unwrap();
        assert!(result["view"].is_null());
        result["node"]["walletSync"]["backgroundSynced"] == 1
    });
    assert_eq!(
        wallet.execute(follow, &[]).unwrap()["node"]["walletSync"]["backgroundTotal"],
        1
    );
    drop(wallet);
    node.stop().unwrap();
}

#[test]
fn legacy_wallet_settings_keep_the_pin_when_written_as_an_address_record() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let peer = node::Peer {
        network,
        endpoint: "127.0.0.1:39491".parse().unwrap(),
        id: [7; 64],
    };
    let id = hex::encode(peer.id);
    let path = profile.0.join("wallet-workspace-v2/regtest/settings.json");
    let legacy = serde_json::to_vec(&json!({
        "node":id,"nodes":{id.clone():{"name":"Old node","code":node::invitation(peer),"mode":"public"}}
    })).unwrap();
    std::fs::write(&path, &legacy).unwrap();
    assert_eq!(
        wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["syncAllWallets"],
        true
    );
    let abandoned = path.with_file_name(format!(".cairn-{}.tmp", "3a".repeat(16)));
    std::fs::write(&abandoned, b"{\"partial\":").unwrap();
    let editing = std::fs::File::create(path.with_extension("lock")).unwrap();
    editing.try_lock().unwrap();
    let rename = json!({"op":"rename-node","id":id,"name":"My node"});
    assert!(wallet.execute(rename.clone(), &[]).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), legacy);
    drop(editing);
    drop(wallet);
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    reopened.execute(rename, &[]).unwrap();
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(saved["nodes"][&id]["code"].is_null());
    assert_eq!(saved["nodes"][&id]["endpoint"], peer.endpoint.to_string());
    assert_eq!(saved["nodes"][&id]["fingerprint"], id);
}

#[test]
fn shared_client_connects_mines_and_sends_with_an_independent_identity() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let password = b"isolated wallet client fixture";
    let connection_password = b"isolated connection fixture";
    let identity = wallet
        .execute(json!({"op":"connection-identity"}), connection_password)
        .unwrap();
    let wallet_id = hex::decode(identity["connectionIdentity"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let mut operator = RunningNode::start(
        Launch {
            network,
            bind: "127.0.0.1:0".parse().unwrap(),
            advertise: None,
            bootstrap: Vec::new(),
            wallet_ids: [wallet_id].into(),
            open_peers: false,
            prune: None,
            directory: profile.0.join("node"),
        },
        b"isolated operator fixture",
    )
    .unwrap();
    let point = node::parse_invitation(&operator.invitation()).unwrap();
    let settings = json!({"op":"connect-node","name":"Regtest node","address":point.endpoint.to_string(),"fingerprint":hex::encode(point.id)});
    let mut incorrect = settings.clone();
    incorrect["fingerprint"] = Value::String("1".repeat(128));
    assert!(wallet.execute(incorrect.clone(), &[]).is_err());
    wallet.execute(settings, &[]).unwrap();
    assert!(wallet.execute(incorrect, &[]).is_err());
    assert_eq!(
        wallet.execute(json!({"op":"node-status"}), &[]).unwrap()["state"],
        "connected"
    );
    wallet
        .execute(json!({"op":"create-wallet","name":"Sender"}), password)
        .unwrap();
    let unlocked = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let owner = crypto::decode_address(network, unlocked["address"].as_str().unwrap()).unwrap();
    let background = json!({"op":"background-sync","notify":true});
    assert_eq!(
        wallet.execute(background.clone(), &[]).unwrap(),
        json!({"eligible":false})
    );
    operator.mine(owner, 1, 64).unwrap();
    let start = Instant::now();
    loop {
        let state = wallet.execute(json!({"op":"node-status"}), &[]).unwrap();
        if state["chain"]["height"]
            .as_u64()
            .is_some_and(|height| height >= 4)
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Regtest mining did not reach maturity"
        );
        thread::sleep(Duration::from_millis(250));
    }
    operator.stop_mining().unwrap();
    let first = wallet
        .execute(json!({"op":"refresh","wallet":true,"notify":true}), &[])
        .unwrap();
    assert_eq!(first["transactionNotice"], false);
    assert_eq!(first["node"]["state"], "connected");
    assert_eq!(first["view"]["tip"], first["node"]["chain"]["tip"]);
    let known = json!({"op":"refresh","wallet":true,"known":first["revision"]});
    let cached = wallet.execute(known.clone(), &[]).unwrap();
    assert_eq!(cached["unchanged"], true);
    assert!(cached["view"].is_null());
    let snapshot = wallet.execute(json!({"op":"wallet-view"}), &[]).unwrap();
    let height = snapshot["height"].as_u64().unwrap();
    let spendable = snapshot["balance"]["spendable"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert_eq!(spendable, (height - 2) * 5_000_000_000);
    let recipient = Recovery::generate(network)
        .unwrap()
        .spending_key(0)
        .unwrap();
    let destination = crypto::address(network, &crypto::owner(network, &recipient.public_key()));
    let review = wallet
        .execute(
            json!({"op":"prepare","address":destination,"amount":"1.25","fee":"1000"}),
            &[],
        )
        .unwrap();
    assert_eq!(review["total"], "125001000");
    let authorize = json!({"op":"send","approval":review["approval"]});
    let receipt = wallet.execute(authorize.clone(), password).unwrap();
    assert_eq!(receipt["state"], "mempool");
    let updated = wallet.execute(known, &[]).unwrap();
    assert_eq!(updated["unchanged"], false);
    assert_eq!(updated["view"]["tip"], first["view"]["tip"]);
    assert_ne!(updated["revision"], first["revision"]);
    assert_eq!(updated["view"]["balance"]["reserved"], "5000000000");
    assert!(wallet.execute(authorize, password).is_err());
    let payment = wallet
        .execute(json!({"op":"payment-status","txid":receipt["txid"]}), &[])
        .unwrap();
    assert_eq!(payment["state"], "mempool");
    let sender = wallet
        .execute(
            json!({"op":"transaction-sender","txid":receipt["txid"],"height":0}),
            &[],
        )
        .unwrap();
    assert_eq!(sender["sender"], first["view"]["address"]);
    let draft = wallet
        .execute(
            json!({"op":"prepare","address":destination,"amount":"0.75","fee":"500"}),
            &[],
        )
        .unwrap();
    let second = wallet
        .execute(json!({"op":"send","approval":draft["approval"]}), password)
        .unwrap();
    assert_eq!(second["state"], "mempool");
    assert_ne!(receipt["txid"], second["txid"]);
    let snapshot = wallet.execute(json!({"op":"wallet-view"}), &[]).unwrap();
    let entries = snapshot["history"]["entries"].as_array().unwrap();
    assert_eq!(snapshot["balance"]["reserved"], "10000000000");
    let reward = entries.iter().find(|row| row["coinbase"] == true).unwrap();
    let details = wallet
        .execute(
            json!({"op":"transaction-sender","txid":reward["txid"],"height":reward["height"]}),
            &[],
        )
        .unwrap();
    assert_eq!(details["sender"], "Mining reward");
    assert!(entries.iter().any(|row| row["txid"] == second["txid"]
        && row["net"] == "-75000500"
        && row["local"] == true
        && row["time"].as_u64().unwrap() > 0));
    assert!(entries.iter().any(|row| row["txid"] == receipt["txid"]
        && row["net"] == "-125001000"
        && row["time"].as_u64().unwrap() > 0
        && row["status"] == "pending"));
    operator.stop().unwrap();
    wallet.execute(json!({"op":"lock"}), &[]).unwrap();
    assert!(
        wallet
            .execute(json!({"op":"refresh","wallet":true}), &[])
            .unwrap()["view"]
            .is_null()
    );
    drop(wallet);
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    assert!(reopened.execute(json!({"op":"workspace"}), &[]).unwrap()["cachedView"].is_null());
    assert!(
        reopened
            .execute(json!({"op":"unlock"}), b"wrong fixture password")
            .is_err()
    );
    let unlocked = reopened.execute(json!({"op":"unlock"}), password).unwrap();
    let saved = &unlocked["cachedView"];
    assert_eq!(saved["height"], snapshot["height"]);
    assert_eq!(
        saved["balance"]["confirmed"],
        snapshot["balance"]["confirmed"]
    );
    assert_eq!(saved["balance"]["reserved"], "10000000000");
    assert!(saved["balance"]["unconfirmed"].is_null());
    assert!(saved["cachedAt"].is_u64());
    assert!(reopened.execute(json!({"op":"wallet-view"}), &[]).is_err());
    let cache = profile.0.join("wallet-workspace-v2/regtest").join(format!(
        "{}.balance.cache",
        unlocked["walletId"].as_str().unwrap()
    ));
    std::fs::write(cache, b"truncated cache").unwrap();
    drop(reopened);
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    assert!(reopened.execute(json!({"op":"unlock"}), password).unwrap()["cachedView"].is_null());
}

#[test]
fn unlocking_against_a_rebuilt_node_keeps_live_progress_and_previous_work_separate() {
    let profile = Profile::new();
    let network = Network::Regtest;
    let mut launch = Launch {
        network,
        directory: profile.0.join("node"),
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap: vec![],
        wallet_ids: Default::default(),
        open_peers: true,
        prune: None,
    };
    let services = node::PublicServices {
        wallet_sync: true,
        mining: false,
    };
    let password = b"disposable rebuilt node";
    let wallet_password = b"disposable rebuilt node wallet";
    let mut server =
        RunningNode::start_with_services(launch.clone(), password, true, services).unwrap();
    let peer = server.advertised_peer();
    launch.bind = peer.endpoint;
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet
        .execute(
            json!({
                "op":"connect-node", "mode":"trusted", "name":"Rebuilt node",
                "address":peer.endpoint.to_string(), "fingerprint":hex::encode(peer.id)
            }),
            &[],
        )
        .unwrap();
    wallet
        .execute(
            json!({"op":"create-wallet","name":"Fixture"}),
            wallet_password,
        )
        .unwrap();
    let opened = wallet
        .execute(json!({"op":"unlock"}), wallet_password)
        .unwrap();
    let address = opened["address"].as_str().unwrap();
    let owner = crypto::decode_address(network, address).unwrap();
    server.mine(owner, 1, 64).unwrap();
    wait_until(|| server.status().is_ok_and(|status| status.height >= 6));
    server.stop_mining().unwrap();
    let first_tip = server.status().unwrap();
    let refresh = json!({"op":"refresh","wallet":true,"follow":true});
    wait_until(|| {
        wallet.execute(refresh.clone(), &[]).unwrap()["node"]["walletSync"]["complete"] == true
    });
    // A clean exit between periodic checkpoints must preserve the newest verified tip.
    server.mine(owner, 1, 64).unwrap();
    wait_until(|| {
        server
            .status()
            .is_ok_and(|status| status.height > first_tip.height)
    });
    server.stop_mining().unwrap();
    let old = server.status().unwrap();
    wait_until(|| {
        let view = wallet.execute(refresh.clone(), &[]).unwrap();
        view["node"]["walletSync"]["complete"] == true && view["view"]["height"] == old.height
    });
    assert_eq!(server.local_status().unwrap().peer_count, 0);
    drop(wallet);
    let id = opened["walletId"].as_str().unwrap();
    let headers = profile
        .0
        .join("wallet-workspace-v2/regtest")
        .join(format!("{id}.headers.cache"));
    assert_eq!(
        std::fs::metadata(headers).unwrap().len(),
        u64::from(old.height) * pow::HEADER_BYTES as u64 + 28,
    );
    server.stop().unwrap();
    drop(server);

    let database = launch.directory.join("chain.redb");
    let previous = profile.0.join("previous-chain.redb");
    std::fs::rename(&database, &previous).unwrap();
    let mut rebuilt =
        RunningNode::start_with_services(launch.clone(), password, true, services).unwrap();
    assert_eq!(rebuilt.advertised_peer(), peer);
    assert_eq!(rebuilt.status().unwrap().height, 0);

    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let locked = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(locked["node"]["walletSync"]["verifiedHeight"], 0);
    assert!(locked["view"].is_null());
    let opened = wallet
        .execute(json!({"op":"unlock"}), wallet_password)
        .unwrap();
    assert_eq!(opened["cachedView"]["height"], old.height);
    let empty = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(empty["node"]["walletSync"]["verifiedHeight"], 0);
    assert_eq!(empty["node"]["walletSync"]["scannedHeight"], 0);
    assert_eq!(
        empty["node"]["walletSync"]["previousVerifiedHeight"],
        old.height
    );
    assert_eq!(empty["node"]["walletSync"]["problem"], "wallet-node-behind");
    assert!(empty["view"].is_null());
    assert!(
        wallet
            .execute(
                json!({"op":"prepare","address":address,"amount":"1","fee":"1000"}),
                &[]
            )
            .is_err()
    );

    // The replacement has a different first block and remains below the saved work.
    rebuilt.mine([7; 64], 1, 64).unwrap();
    wait_until(|| rebuilt.status().is_ok_and(|status| status.height >= 2));
    rebuilt.stop_mining().unwrap();
    let lower = rebuilt.status().unwrap().height;
    assert!(lower < old.height);
    wait_until(|| {
        let view = wallet.execute(refresh.clone(), &[]).unwrap();
        assert!(view["view"].is_null());
        view["node"]["walletSync"]["scannedHeight"] == lower
    });
    drop(wallet);
    rebuilt.stop().unwrap();
    drop(rebuilt);
    std::fs::rename(&database, profile.0.join("replacement-chain.redb")).unwrap();
    std::fs::rename(&previous, &database).unwrap();

    let mut original = RunningNode::start_with_services(launch, password, true, services).unwrap();
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet
        .execute(json!({"op":"unlock"}), wallet_password)
        .unwrap();
    let resumed = wallet.execute(refresh, &[]).unwrap();
    assert_eq!(resumed["node"]["walletSync"]["verifiedHeight"], old.height);
    assert_eq!(resumed["node"]["walletSync"]["scannedHeight"], old.height);
    assert_eq!(resumed["node"]["walletSync"]["complete"], true);
    assert_eq!(
        resumed["view"]["balance"]["confirmed"],
        (5_000_000_000u64 * u64::from(old.height)).to_string()
    );
    original.stop().unwrap();
}

#[test]
fn public_wallet_verifies_and_reserves_payments_without_an_authorized_identity() {
    use cairn::miner::{self, Event};
    let profile = Profile::new();
    let network = Network::Regtest;
    let launch = |name: &str, bootstrap| Launch {
        network,
        bind: "127.0.0.1:0".parse().unwrap(),
        advertise: None,
        bootstrap,
        wallet_ids: Default::default(),
        open_peers: true,
        prune: None,
        directory: profile.0.join(name),
    };
    let service = node::PublicServices {
        wallet_sync: true,
        mining: true,
    };
    let mut first = RunningNode::start_with_services(
        launch("first", vec![]),
        b"isolated operator fixture",
        true,
        service,
    )
    .unwrap();
    let peer = node::parse_invitation(&first.invitation()).unwrap();
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let password = b"isolated wallet fixture password";
    let connect = |peer: node::Peer, mode| {
        json!({"op":"connect-node","name":"Public Regtest node",
        "address":peer.endpoint.to_string(),"fingerprint":hex::encode(peer.id),"mode":mode})
    };
    wallet.execute(connect(peer, "public"), &[]).unwrap();
    wallet
        .execute(json!({"op":"create-wallet","name":"Wallet only"}), password)
        .unwrap();
    let unlocked = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    assert!(unlocked["connectionIdentity"].is_null());
    let owner = crypto::decode_address(network, unlocked["address"].as_str().unwrap()).unwrap();
    let refresh = json!({"op":"refresh","wallet":true});
    let follow = json!({"op":"refresh","wallet":true,"follow":true});
    let one = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(
        one["node"]["walletSync"]["problem"],
        "wallet-filter-quorum-unavailable"
    );
    assert!(one["view"].is_null());

    first.mine(owner, 1, 64).unwrap();
    wait_until(|| first.status().is_ok_and(|s| s.height >= 20));
    first.stop_mining().unwrap();
    let tip = first.status().unwrap();
    wallet.execute(json!({"op":"lock"}), &[]).unwrap();
    let one = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(one["node"]["walletSync"]["verifiedHeight"], 16);
    assert_eq!(one["node"]["walletSync"]["scannedHeight"], 0);
    assert_eq!(
        one["node"]["walletSync"]["problem"],
        "wallet-filter-quorum-unavailable"
    );
    assert!(one["view"].is_null());
    assert!(one["revision"].is_null());

    let mut second = RunningNode::start_with_services(
        launch("second", vec![peer]),
        b"isolated second operator",
        true,
        service,
    )
    .unwrap();
    let other = node::parse_invitation(&second.invitation()).unwrap();
    wallet.execute(connect(other, "public"), &[]).unwrap();
    let mut wrong = connect(other, "public");
    wrong["fingerprint"] = json!("5a".repeat(64));
    assert!(wallet.execute(wrong, &[]).is_err());
    assert_eq!(
        wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["endpoint"],
        other.endpoint.to_string()
    );
    wait_until(|| second.status().is_ok_and(|s| s == tip));

    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let mut view = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(view["catchingUp"], true);
    assert_eq!(view["node"]["walletSync"]["scannedHeight"], 8);
    assert_eq!(view["node"]["walletSync"]["complete"], false);
    assert!(view["view"].is_null());
    wait_until(|| {
        let locked = wallet.execute(refresh.clone(), &[]).unwrap();
        assert!(locked["view"].is_null());
        assert!(locked["revision"].is_null());
        locked["node"]["walletSync"]["complete"] == true
    });
    assert_eq!(
        wallet
            .execute(json!({"op":"wallet-view"}), &[])
            .unwrap_err()
            .to_string(),
        "wallet-locked"
    );
    assert_eq!(
        wallet
            .execute(
                json!({"op":"history","cursor":"0:","tip":hex::encode(tip.tip)}),
                &[]
            )
            .unwrap_err()
            .to_string(),
        "wallet-locked"
    );
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    wait_until(|| {
        view = wallet.execute(refresh.clone(), &[]).unwrap();
        view["node"]["walletSync"]["complete"] == true
            && view["node"]["traffic"]["downRate"].is_number()
    });
    let spendable = (u64::from(tip.height) - 2) * 5_000_000_000;
    assert_eq!(view["view"]["balance"]["spendable"], spendable.to_string());
    let traffic = &view["node"]["traffic"];
    assert_eq!(traffic["measurement"], "encrypted-tcp");
    let endpoints = traffic["endpoints"].as_array().unwrap();
    assert_eq!(endpoints.len(), 2);
    for direction in ["downloaded", "uploaded"] {
        let total = traffic[direction].as_u64().unwrap();
        assert!(total > 0);
        assert_eq!(
            total,
            endpoints
                .iter()
                .map(|row| row[direction].as_u64().unwrap())
                .sum::<u64>()
        );
    }
    assert_eq!(view["view"]["balance"]["unconfirmed"], "0");
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let public_restart = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(
        public_restart["node"]["walletSync"]["scannedHeight"],
        tip.height
    );
    assert_eq!(public_restart["view"]["balance"], view["view"]["balance"]);
    let mut receiver = Workspace::open(&profile.0.join("receiver"), network.name()).unwrap();
    receiver.execute(connect(other, "trusted"), &[]).unwrap();
    receiver
        .execute(
            json!({"op":"create-wallet","name":"Receiving wallet"}),
            password,
        )
        .unwrap();
    let unlocked = receiver.execute(json!({"op":"unlock"}), password).unwrap();
    let destination = unlocked["address"].as_str().unwrap();
    let partial = receiver.execute(follow.clone(), &[]).unwrap();
    assert_eq!(partial["node"]["walletSync"]["verifiedHeight"], 16);
    assert_eq!(partial["node"]["walletSync"]["scannedHeight"], 8);
    assert_eq!(partial["node"]["walletSync"]["complete"], false);
    assert!(partial["view"].is_null());
    wait_until(|| {
        receiver.execute(follow.clone(), &[]).unwrap()["view"]["balance"]["confirmed"] == "0"
    });
    let extra_address = crypto::address(network, &[93; 64]);
    let mut batch = json!({"op":"prepare","address":destination,"amount":"1.25","fee":"1000",
        "additional":[{"address":extra_address,"amount":"0.50"}]});
    let prepared = wallet.execute(batch.clone(), &[]).unwrap();
    assert_eq!(prepared["total"], "175001000");
    assert_eq!(prepared["recipients"][1]["address"], extra_address);
    assert_eq!(prepared["recipients"][1]["amount"], "50000000");
    batch["amount"] = json!("maximum");
    assert!(wallet.execute(batch.clone(), &[]).is_err());
    assert!(
        wallet
            .execute(
                json!({"op":"send","approval":prepared["approval"]}),
                password
            )
            .is_err()
    );
    batch["amount"] = json!("1.25");
    batch["additional"][0]["address"] = json!(destination);
    assert!(wallet.execute(batch, &[]).is_err());
    let prepare = json!({"op":"prepare","address":destination,"amount":"1.25","fee":"1000"});
    let approval = wallet.execute(prepare.clone(), &[]).unwrap();
    assert_eq!(approval["total"], "125001000");
    let send = json!({"op":"send","approval":approval["approval"]});
    let pending_started = Instant::now();
    let receipt = wallet.execute(send.clone(), password).unwrap();
    assert_eq!(receipt["state"], "mempool");
    assert!(wallet.execute(send, password).is_err());
    let draft = wallet
        .execute(
            json!({"op":"prepare","address":destination,"amount":"0.50","fee":"500","additional":[{"address":extra_address,"amount":"0.25"}]}),
            &[],
        )
        .unwrap();
    let second_receipt = wallet
        .execute(json!({"op":"send","approval":draft["approval"]}), password)
        .unwrap();
    assert_eq!(second_receipt["state"], "mempool");
    assert_ne!(receipt["txid"], second_receipt["txid"]);
    let preview = wallet
        .execute(
            json!({"op":"fee-preview","address":"","amount":"maximum","feeRate":"10"}),
            &[],
        )
        .unwrap();
    for priority in ["economy", "standard", "priority", "custom"] {
        let quote = &preview["options"][priority];
        let review = wallet.execute(json!({"op":"prepare","address":destination,"amount":"maximum","feePriority":priority,"feeRate":"10"}), &[]).unwrap();
        assert_eq!(review["maximum"], true);
        assert_eq!(quote["example"], false);
        assert_eq!(quote["amount"], review["amount"]);
        assert_eq!(quote["fee"], review["fee"]);
        assert_eq!(quote["total"], review["total"]);
        assert_eq!(quote["inputs"], review["inputs"]);
        let grains = |field: &str| review[field].as_str().unwrap().parse::<u64>().unwrap();
        assert_eq!(grains("amount") + grains("fee"), spendable - 10_000_000_000);
    }
    let crn = wallet
        .execute(
            json!({"op":"fee-preview","address":"","amount":"maximum","feeRateCrn":"0.00000010"}),
            &[],
        )
        .unwrap();
    assert_eq!(crn["options"]["custom"], preview["options"]["custom"]);
    let quoted = wallet.execute(
        json!({"op":"prepare","address":destination,"amount":"maximum","feePriority":"custom","feeRateCrn":"0.00000010"}),
        &[],
    ).unwrap();
    assert_eq!(quoted["total"], crn["options"]["custom"]["total"]);
    assert_eq!(quoted["fee"], crn["options"]["custom"]["fee"]);
    let example = wallet
        .execute(json!({"op":"fee-preview","address":"","amount":""}), &[])
        .unwrap();
    assert_eq!(example["options"]["standard"]["example"], true);
    assert!(example["options"]["standard"]["total"].is_null());
    assert!(example["options"]["standard"]["inputs"].is_null());
    assert!(
        wallet
            .execute(
                json!({"op":"prepare","address":destination,"amount":"max","fee":"1000"}),
                &[]
            )
            .is_ok()
    );
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    let reopened = wallet.execute(json!({"op":"unlock"}), password).unwrap();
    assert_eq!(reopened["pendingPayments"].as_array().unwrap().len(), 2);
    let retried = wallet
        .execute(json!({"op":"rebroadcast","txid":receipt["txid"]}), password)
        .unwrap();
    assert_eq!(retried["txid"], receipt["txid"]);
    assert_eq!(retried["state"], "mempool");
    wait_until(|| {
        wallet.execute(follow.clone(), &[]).unwrap()["view"]["balance"]["reserved"] == "10000000000"
    });
    let pending = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(pending["view"]["balance"]["reserved"], "10000000000");
    assert_eq!(
        pending["view"]["balance"]["spendable"],
        (spendable - 10_000_000_000).to_string()
    );
    let outgoing = pending["view"]["history"]["entries"].as_array().unwrap();
    for (tx, debit) in [(&receipt, "-125001000"), (&second_receipt, "-75000500")] {
        let row = outgoing
            .iter()
            .find(|row| row["txid"] == tx["txid"])
            .unwrap();
        assert_eq!(row["net"], debit);
        assert!(row["time"].as_u64().unwrap() > 0);
    }

    let mut received = Value::Null;
    wait_until(|| {
        received = receiver.execute(follow.clone(), &[]).unwrap();
        received["view"]["balance"]["unconfirmed"] == "175000000"
    });
    assert_eq!(received["view"]["balance"]["spendable"], "0");
    let incoming = received["view"]["history"]["entries"].as_array().unwrap();
    for tx in [&receipt, &second_receipt] {
        let row = incoming
            .iter()
            .find(|row| row["txid"] == tx["txid"])
            .unwrap();
        assert!(row["time"].as_u64().unwrap() > 0);
    }
    assert_eq!(
        received["view"]["history"]["entries"][0]["status"],
        "pending"
    );
    eprintln!(
        "trusted receiving wallet showed pending after {:?}",
        pending_started.elapsed()
    );
    let sender = receiver
        .execute(
            json!({"op":"transaction-sender","txid":receipt["txid"],"height":0}),
            &[],
        )
        .unwrap();
    assert_eq!(sender["sender"], public_restart["view"]["address"]);
    let unchanged =
        json!({"op":"refresh","wallet":true,"follow":true,"known":received["revision"]});
    assert_eq!(receiver.execute(unchanged, &[]).unwrap()["unchanged"], true);

    // Wait for relay from the selected endpoint to the mining node.
    wait_until(|| first.local_status().is_ok_and(|status| status.pending == 2));
    receiver.execute(connect(peer, "public"), &[]).unwrap();
    assert!(receiver.execute(follow.clone(), &[]).unwrap()["view"].is_null());
    receiver.execute(connect(other, "public"), &[]).unwrap();
    let two_node_started = Instant::now();
    let observe = json!({"op":"refresh","wallet":true,"follow":true,"notify":true});
    let background = json!({"op":"background-sync","notify":true});
    wait_until(|| {
        received = receiver.execute(observe.clone(), &[]).unwrap();
        received["view"]["balance"]["unconfirmed"] == "175000000"
    });
    assert_eq!(received["transactionNotice"], false);
    assert_eq!(
        receiver.execute(background.clone(), &[]).unwrap(),
        json!({"eligible":false})
    );
    receiver.execute(json!({"op":"lock"}), &[]).unwrap();
    let before = receiver.execute(background.clone(), &[]).unwrap();
    assert_eq!(before["eligible"], true);
    assert_eq!(before["transactionNotice"], false);
    assert!(before.get("view").is_none());
    assert_eq!(received["view"]["balance"]["spendable"], "0");
    eprintln!(
        "two-source receiving wallet caught up and showed pending after {:?}",
        two_node_started.elapsed()
    );
    // Exercise the standalone miner, including template retrieval and submission.
    // A local operator's embedded miner takes a different path.
    let mut accepted = None;
    let mut mined_details = None;
    let mut offered = None;
    let mut failure = None;
    miner::mine(
        miner::Config {
            network,
            endpoints: &[peer],
            discover: false,
            reward: owner,
            workers: 1,
            memory_kib: MEMORY_KIB,
        },
        &AtomicBool::new(false),
        |event| {
            match event {
                Event::Template(details) => {
                    offered = Some((details.offered_transactions, details.offered_fees))
                }
                Event::Accepted { id, details, .. } => {
                    mined_details = Some(details);
                    accepted = Some(id);
                    return false;
                }
                Event::Waiting(error) => {
                    failure = Some(error);
                    return false;
                }
                _ => {}
            }
            true
        },
    )
    .unwrap();
    assert!(failure.is_none(), "{failure:?}");
    assert_eq!(offered, Some((2, 1500)));
    let tip = first.status().unwrap();
    assert_eq!(accepted, Some(tip.tip));
    let block = first
        .inspect_block(node::BlockQuery::Id(tip.tip))
        .unwrap()
        .block;
    assert_eq!(
        block.transactions().len(),
        3,
        "the standalone miner dropped the offered payment"
    );
    let details = mined_details.unwrap();
    assert_eq!(details.transactions, 3);
    assert_eq!(details.reward, 5_000_001_500);
    assert_eq!(details.fees, 1_500);
    assert_eq!(details.nonce, block.header.nonce);
    assert_eq!(details.timestamp, block.header.time);
    assert_eq!(details.bytes, block.encode().len());
    assert_eq!(hex::encode(block.transactions()[1].id()), receipt["txid"]);
    assert_eq!(
        hex::encode(block.transactions()[2].id()),
        second_receipt["txid"]
    );
    assert_eq!(
        block.transactions()[0].body().total_output().unwrap(),
        5_000_001_500
    );
    assert_eq!(first.local_status().unwrap().pending, 0);
    wait_until(|| second.status().is_ok_and(|s| s == tip));
    wait_until(|| {
        view = wallet.execute(refresh.clone(), &[]).unwrap();
        view["node"]["walletSync"]["complete"] == true
    });
    assert_eq!(view["view"]["balance"]["reserved"], "0");
    let mut alerts = 0;
    wait_until(|| {
        let update = receiver.execute(background.clone(), &[]).unwrap();
        assert!(update.get("view").is_none());
        assert!(update.get("address").is_none());
        if update["transactionNotice"] == true {
            alerts += 1;
        }
        alerts > 0 && update["more"] == false
    });
    assert_eq!(alerts, 1);
    assert_eq!(
        receiver.execute(background, &[]).unwrap()["transactionNotice"],
        false
    );
    assert_eq!(
        receiver.execute(json!({"op":"workspace"}), &[]).unwrap()["locked"],
        true
    );
    receiver.execute(json!({"op":"unlock"}), password).unwrap();
    wait_until(|| {
        received = receiver.execute(observe.clone(), &[]).unwrap();
        received["view"]["balance"]["confirmed"] == "175000000"
    });
    assert_eq!(received["transactionNotice"], false);
    assert_eq!(received["view"]["balance"]["unconfirmed"], "0");
    assert_eq!(
        received["view"]["history"]["entries"][0]["status"],
        "confirmed"
    );
    let sender = receiver
        .execute(
            json!({"op":"transaction-sender","txid":receipt["txid"],"height":tip.height}),
            &[],
        )
        .unwrap();
    assert_eq!(sender["sender"], public_restart["view"]["address"]);
    assert!(
        receiver
            .execute(
                json!({"op":"transaction-sender","txid":receipt["txid"],"height":tip.height-1}),
                &[]
            )
            .is_err()
    );
    let payment = wallet
        .execute(json!({"op":"payment-status","txid":receipt["txid"]}), &[])
        .unwrap();
    assert_eq!(payment["state"], "confirmed");
    assert_eq!(
        wallet
            .execute(
                json!({"op":"payment-status","txid":second_receipt["txid"]}),
                &[]
            )
            .unwrap()["state"],
        "confirmed"
    );
    assert_eq!(
        wallet.execute(json!({"op":"workspace"}), &[]).unwrap()["pendingPayments"],
        json!([])
    );
    let fork_height = payment["height"].as_u64().unwrap() as u32 - 1;
    drop(receiver);
    second.stop().unwrap();
    drop(second);
    wallet.execute(connect(peer, "trusted"), &[]).unwrap();
    let changed_policy = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(changed_policy["node"]["walletSync"]["scannedHeight"], 8);
    assert!(changed_policy["view"].is_null());
    drop(wallet);
    let mut wallet = Workspace::open(&profile.0, network.name()).unwrap();
    wallet.execute(json!({"op":"unlock"}), password).unwrap();
    let resumed_partial = wallet.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(resumed_partial["node"]["walletSync"]["scannedHeight"], 16);
    assert!(resumed_partial["view"].is_null());
    wait_until(|| {
        view = wallet.execute(refresh.clone(), &[]).unwrap();
        view["node"]["walletSync"]["complete"] == true
    });
    drop(wallet);
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    let cold = reopened
        .execute(
            json!({"op":"refresh","wallet":true,"lockedScan":true,"follow":true}),
            &[],
        )
        .unwrap();
    assert_eq!(
        cold["node"]["walletSync"]["problem"],
        "wallet-checkpoint-locked"
    );
    assert!(cold["node"]["walletSync"]["verifiedHeight"].is_null());
    assert!(cold["view"].is_null());
    assert!(
        reopened
            .execute(
                json!({"op":"transaction-sender","txid":receipt["txid"],"height":tip.height}),
                &[]
            )
            .is_err()
    );
    let resumed = reopened.execute(json!({"op":"unlock"}), password).unwrap();
    let id = resumed["walletId"].as_str().unwrap();
    let cache_root = profile.0.join("wallet-workspace-v2/regtest");
    let header_cache = cache_root.join(format!("{id}.headers.cache"));
    let scan_cache = cache_root.join(format!("{id}.scan.cache"));
    assert_eq!(
        resumed["cachedView"]["balance"]["confirmed"],
        view["view"]["balance"]["confirmed"]
    );
    let resumed = reopened.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(resumed["node"]["walletSync"]["verifiedHeight"], tip.height);
    assert_eq!(resumed["node"]["walletSync"]["scannedHeight"], tip.height);
    let mut live = resumed;
    wait_until(|| {
        if live["node"]["walletSync"]["complete"] == true {
            return true;
        }
        live = reopened.execute(refresh.clone(), &[]).unwrap();
        live["node"]["walletSync"]["complete"] == true
    });
    assert_eq!(live["view"]["balance"], view["view"]["balance"]);
    assert_eq!(live["view"]["history"], view["view"]["history"]);
    reopened.execute(json!({"op":"lock"}), &[]).unwrap();
    assert!(reopened.execute(refresh.clone(), &[]).unwrap()["view"].is_null());
    reopened.execute(json!({"op":"unlock"}), password).unwrap();
    assert_eq!(
        reopened.execute(refresh.clone(), &[]).unwrap()["node"]["walletSync"]["scannedHeight"],
        tip.height
    );
    drop(reopened);

    let mut ciphertext = std::fs::read(&scan_cache).unwrap();
    ciphertext[12] ^= 1;
    std::fs::write(&scan_cache, ciphertext).unwrap();
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    reopened.execute(json!({"op":"unlock"}), password).unwrap();
    let cold = reopened.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(cold["node"]["walletSync"]["verifiedHeight"], tip.height);
    assert_eq!(cold["node"]["walletSync"]["scannedHeight"], 8);
    assert!(cold["view"].is_null());
    wait_until(|| {
        reopened.execute(refresh.clone(), &[]).unwrap()["view"]["balance"]
            == view["view"]["balance"]
    });
    drop(reopened);

    let mut ciphertext = std::fs::read(&header_cache).unwrap();
    assert!(ciphertext.len() >= 20 * cairn::pow::HEADER_BYTES);
    ciphertext[12] ^= 1;
    std::fs::write(&header_cache, ciphertext).unwrap();
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    assert!(reopened.execute(json!({"op":"unlock"}), password).unwrap()["cachedView"].is_object());
    let cold = reopened.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(cold["node"]["walletSync"]["verifiedHeight"], 16);
    assert_eq!(cold["node"]["walletSync"]["scannedHeight"], 8);
    assert!(cold["node"]["walletSync"]["previousVerifiedHeight"].is_null());
    assert!(cold["view"].is_null());
    wait_until(|| {
        reopened.execute(refresh.clone(), &[]).unwrap()["view"]["balance"]
            == view["view"]["balance"]
    });
    reopened.execute(json!({"op":"lock"}), &[]).unwrap();
    let locked_checkpoint = std::fs::read(&scan_cache).unwrap();
    // Keep the advertised identity and replace the payment while the wallet is locked.
    first.stop().unwrap();
    drop(first);
    let mut config = launch("first", vec![]);
    config.bind = peer.endpoint;
    let archive = config.directory.join("chain.redb");
    let mut store = Store::open(network, &archive, cairn::now()).unwrap();
    let original_times: Vec<_> = (fork_height + 1..=tip.height)
        .map(|height| {
            let id = store.chain().active_id(height).unwrap().unwrap();
            Block::decode(&store.block_bytes(&id).unwrap().unwrap())
                .unwrap()
                .header
                .time
        })
        .collect();
    let extra_time = original_times.last().unwrap() + 1;
    let mut parent = store.chain().active_id(fork_height).unwrap().unwrap();
    for (index, time) in original_times.into_iter().chain([extra_time]).enumerate() {
        let mut block = store
            .chain()
            .template(&parent, time, index as u64, [37; 64], vec![])
            .unwrap();
        block.header = pow::mine(&block.header, 2048, 1, MEMORY_KIB, &AtomicBool::new(false))
            .unwrap()
            .expect("bounded test mining");
        parent = block.header.id();
        store.accept(block, cairn::now()).unwrap();
    }
    assert_eq!(store.tip_id(), parent);
    let (spendable, immature) = store.chain().balance(&owner).unwrap();
    assert_eq!(spendable + immature, u64::from(fork_height) * 5_000_000_000);
    drop(store);
    let mut first =
        RunningNode::start_with_services(config, b"isolated operator fixture", false, service)
            .unwrap();
    wait_until(|| {
        let locked = reopened.execute(refresh.clone(), &[]).unwrap();
        assert!(locked["view"].is_null());
        locked["node"]["walletSync"]["complete"] == true
            && locked["node"]["walletSync"]["scannedHeight"] == tip.height + 1
    });
    assert_eq!(std::fs::read(&scan_cache).unwrap(), locked_checkpoint);
    reopened.execute(json!({"op":"unlock"}), password).unwrap();
    let next = reopened.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(next["node"]["walletSync"]["scannedHeight"], tip.height + 1);
    assert_eq!(
        next["view"]["balance"]["confirmed"],
        (spendable + immature).to_string()
    );
    assert_eq!(next["view"]["balance"]["spendable"], spendable.to_string());
    assert!(
        next["view"]["history"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["txid"] != receipt["txid"])
    );
    drop(reopened);
    let mut reopened = Workspace::open(&profile.0, network.name()).unwrap();
    reopened.execute(json!({"op":"unlock"}), password).unwrap();
    let resumed = reopened.execute(refresh.clone(), &[]).unwrap();
    assert_eq!(
        resumed["node"]["walletSync"]["scannedHeight"],
        tip.height + 1
    );
    wait_until(|| reopened.execute(refresh.clone(), &[]).unwrap()["view"] == next["view"]);
    first.stop().unwrap();
}

#[track_caller]
fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(
            Instant::now() < deadline,
            "isolated wallet fixture timed out"
        );
        thread::sleep(Duration::from_millis(100));
    }
}
