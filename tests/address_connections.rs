use cairn::{
    Network,
    address_connection::{TrustBook, endpoint, target},
};

#[test]
fn addresses_are_canonical_and_keep_network_boundaries() {
    let network = Network::Regtest;
    assert_eq!(
        endpoint(network, "[::ffff:127.0.0.1]:12000")
            .unwrap()
            .to_string(),
        "127.0.0.1:12000"
    );
    assert_eq!(
        endpoint(network, "[0:0:0:0:0:0:0:1]:12000")
            .unwrap()
            .to_string(),
        "[::1]:12000"
    );
    for input in [
        "127.0.0.1",
        "::1:12000",
        "[::1]:0",
        "0.0.0.0:1",
        "192.168.1.5:9",
    ] {
        assert!(endpoint(network, input).is_err(), "{input}");
    }
    assert!(endpoint(Network::Testnet, "192.168.1.5:9").is_ok());
    assert!(endpoint(Network::Mainnet, "[fd12::1]:4567").is_ok());
}

#[test]
fn reopening_a_trust_book_keeps_pins_and_rejects_stale_replacements() {
    let mut nonce = [0; 12];
    getrandom::getrandom(&mut nonce).unwrap();
    let directory = std::env::temp_dir().join(format!("cairn-trust-{}", hex::encode(nonce)));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("trust.json");
    let book = TrustBook::new(path.clone());
    let mut peer = target(Network::Regtest, "[::1]:12000").unwrap();
    peer.id = [1; 64];
    book.remember(peer, None).unwrap();
    let book = TrustBook::new(path.clone());
    assert_eq!(
        book.pin(peer.network, peer.endpoint).unwrap(),
        Some(peer.id)
    );
    assert_eq!(book.pin(Network::Testnet, peer.endpoint).unwrap(), None);
    let changed = cairn::node::Peer {
        id: [2; 64],
        ..peer
    };
    assert!(book.remember(changed, None).is_err());
    assert_eq!(
        book.pin(peer.network, peer.endpoint).unwrap(),
        Some(peer.id)
    );
    book.remember(changed, Some(peer.id)).unwrap();
    assert_eq!(
        book.pin(peer.network, peer.endpoint).unwrap(),
        Some(changed.id)
    );
    std::fs::remove_file(path.with_extension("lock")).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn public_bootstrap_persists_the_identity_at_an_address() {
    use cairn::{
        node::{Admission, Node},
        store::Store,
        transport::Identity,
    };
    use std::{
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    let mut nonce = [0; 12];
    getrandom::getrandom(&mut nonce).unwrap();
    let root = std::env::temp_dir().join(format!("cairn-bootstrap-{}", hex::encode(nonce)));
    std::fs::create_dir(&root).unwrap();
    let network = Network::Regtest;
    let source =
        Arc::new(Node::new(Store::create(network, &root.join("source.redb")).unwrap()).unwrap());
    let destination =
        Node::new(Store::create(network, &root.join("destination.redb")).unwrap()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let source_key = Arc::new(Identity::generate(network).unwrap());
    let expected = source_key.id();
    let destination_key = Identity::generate(network).unwrap();
    let stop = AtomicBool::new(false);
    let captured = thread::scope(|scope| {
        let flag = &stop;
        let server = scope.spawn(move || {
            source.serve(
                listener,
                source_key,
                Arc::new(Admission {
                    open_peers: true,
                    ..Default::default()
                }),
                flag,
            )
        });
        let worker = scope.spawn(|| {
            destination.follow_network(
                &[target(network, &address.to_string()).unwrap()],
                &destination_key,
                address,
                &stop,
            )
        });
        let book = TrustBook::new(root.join("destination.peer-trust-v1.json"));
        let deadline = Instant::now() + Duration::from_secs(12);
        let pin = loop {
            let pin = book.pin(network, address);
            if !matches!(pin, Ok(None)) || Instant::now() >= deadline {
                break pin;
            }
            thread::sleep(Duration::from_millis(40));
        };
        stop.store(true, Ordering::Relaxed);
        worker.join().unwrap().unwrap();
        server.join().unwrap().unwrap();
        pin.unwrap()
    });
    assert_eq!(captured, Some(expected));
    drop(destination);
    for name in [
        "source.redb",
        "destination.redb",
        "destination.peer-trust-v1.json",
        "destination.peer-trust-v1.lock",
    ] {
        std::fs::remove_file(root.join(name)).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}
