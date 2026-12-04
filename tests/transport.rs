use cairn::Network;
use std::{
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::Duration,
};

use cairn::transport::{Connector, Identity, Listener, MAX_FRAME, Service};

fn socket() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
}

#[test]
fn mutual_post_quantum_proof_on_real_tcp_and_maximum_frame() {
    let server = Identity::generate(Network::Regtest).unwrap();
    let client = Identity::generate(Network::Regtest).unwrap();
    let id = server.id();
    let client_id = client.id();
    let socket = socket();
    let endpoint = socket.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let tls = Listener::new().unwrap();
        let (socket, _) = socket.accept().unwrap();
        let mut channel = tls
            .accept(socket, &server, |service, claimed| {
                service == Service::Peer && claimed == &client_id
            })
            .unwrap();
        assert_eq!(channel.service(), Service::Peer);
        assert_eq!(channel.peer(), &client_id);
        let packet = channel.receive().unwrap();
        assert_eq!(packet.len(), MAX_FRAME);
        assert!(packet.iter().all(|&byte| byte == 17));
        channel.send(b"verified").unwrap();
    });
    let socket = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap();
    let mut channel = Connector::new()
        .unwrap()
        .connect(socket, Service::Peer, &client, id)
        .unwrap();
    assert_eq!(channel.peer(), &id);
    channel.send(&vec![17; MAX_FRAME]).unwrap();
    assert_eq!(channel.receive().unwrap(), b"verified");
    worker.join().unwrap();
}

#[test]
fn wrong_server_pin_and_unauthorized_role_never_open_channels() {
    let server = Arc::new(Identity::generate(Network::Regtest).unwrap());
    for (expected, error) in [
        ([0; 64], "connection-server-pin"),
        (server.id(), "connection-authorization"),
    ] {
        let socket = socket();
        let endpoint = socket.local_addr().unwrap();
        let identity = Arc::clone(&server);
        let worker = thread::spawn(move || {
            let tls = Listener::new().unwrap();
            let (socket, _) = socket.accept().unwrap();
            tls.accept(socket, &identity, |service, _| service == Service::Peer)
                .err()
                .unwrap()
                .to_string()
        });
        let socket = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap();
        let client = Identity::generate(Network::Regtest).unwrap();
        assert!(
            Connector::new()
                .unwrap()
                .connect(socket, Service::Wallet, &client, expected)
                .is_err()
        );
        assert_eq!(worker.join().unwrap(), error);
    }
}

#[test]
fn authentication_rejects_an_identity_from_another_network() {
    let server = Identity::generate(Network::Regtest).unwrap();
    let client = Identity::generate(Network::Testnet).unwrap();
    let expected = server.id();
    let listener = socket();
    let endpoint = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let tls = Listener::new().unwrap();
        let (socket, _) = listener.accept().unwrap();
        tls.accept(socket, &server, |_, _| true)
            .err()
            .unwrap()
            .to_string()
    });
    let socket = TcpStream::connect_timeout(&endpoint, Duration::from_secs(2)).unwrap();
    assert!(
        Connector::new()
            .unwrap()
            .connect(socket, Service::Peer, &client, expected)
            .is_err()
    );
    assert_eq!(worker.join().unwrap(), "connection-network");
}
