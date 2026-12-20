use std::{
    collections::BTreeSet,
    io::{self, Write},
    net::{SocketAddr, TcpListener},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use crate::{
    Digest, Network, RunResult as Result,
    node::{self, Admission, Node, Peer, PeerListener, PublicServices},
    store::{PruneLimit, Store},
    transport::Identity,
};

fn identity(network: Network, path: &str) -> Result<Identity> {
    let password = zeroize::Zeroizing::new(rpassword::prompt_password(
        "Connection identity password: ",
    )?);
    Ok(crate::wallet_file::load_identity(
        network,
        Path::new(path),
        password.as_bytes(),
    )?)
}

fn digest(input: &str) -> Result<Digest> {
    if input.len() != 128
        || !input
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("expected a 128-character lowercase hexadecimal ID".into());
    }
    let mut id = [0; 64];
    hex::decode_to_slice(input, &mut id)?;
    Ok(id)
}

fn cancellation() -> Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    Ok(stop)
}

pub fn serve(
    network: Network,
    db: &str,
    bind: &str,
    identity_path: &str,
    options: &[&str],
) -> Result<()> {
    let mut outgoing = BTreeSet::new();
    let mut admission = Admission::default();
    let mut advertise = None;
    let mut replace_peer = None;
    let mut services = PublicServices::default();
    let mut prune = None;
    let mut options = options.iter().copied();
    while let Some(option) = options.next() {
        match option {
            "--open-peers" => admission.open_peers = true,
            "--public-wallet" => services.wallet_sync = true,
            "--public-mining" => services.mining = true,
            "--prune-mib" if prune.is_none() => {
                prune = Some(PruneLimit::from_mib(
                    options
                        .next()
                        .ok_or("prune limit in MiB required")?
                        .parse()?,
                )?);
            }
            "--advertise" if advertise.is_none() => {
                advertise = Some(
                    options
                        .next()
                        .ok_or("advertise endpoint required")?
                        .parse::<SocketAddr>()?,
                )
            }
            "--peer" => {
                outgoing.insert(crate::address_connection::target(
                    network,
                    options.next().ok_or("peer IP and port required")?,
                )?);
            }
            "--replace-peer-trust" if replace_peer.is_none() => {
                replace_peer = Some(crate::address_connection::endpoint(
                    network,
                    options.next().ok_or("replacement IP and port required")?,
                )?);
            }
            "--allow-peer" => {
                admission
                    .peers
                    .insert(digest(options.next().ok_or("peer identity ID required")?)?);
            }
            "--allow-wallet" => {
                admission.wallets.insert(digest(
                    options.next().ok_or("wallet identity ID required")?,
                )?);
            }
            _ => return Err("unknown node option".into()),
        }
    }
    if outgoing.len() > 16 || admission.peers.len() > 256 || admission.wallets.len() > 256 {
        return Err("configured node limits exceeded".into());
    }
    if let Some(endpoint) = replace_peer
        && !outgoing
            .iter()
            .any(|peer| peer.endpoint == endpoint && peer.id == [0; 64])
    {
        return Err("use --peer IP:PORT with --replace-peer-trust IP:PORT".into());
    }
    let identity = Arc::new(identity(network, identity_path)?);
    let listener = TcpListener::bind(bind.parse::<SocketAddr>()?)?;
    let local = listener.local_addr()?;
    let listening = PeerListener {
        bound: local,
        configured: advertise,
    };
    let invite = node::invitation(Peer {
        network,
        endpoint: listening.reported(),
        id: identity.id(),
    });
    node::parse_invitation(&invite)?;
    if outgoing.iter().any(|peer| peer.id == identity.id()) {
        return Err("a node cannot follow its own identity".into());
    }
    let mut store = Store::open(network, Path::new(db), crate::now())?;
    if let Some(limit) = prune {
        store.set_prune_limit(limit)?;
    }
    if let Some(storage) = store.pruned_storage() {
        println!(
            "storage=pruned limit_mib={} retained_bytes={} discarded_blocks={}",
            storage.limit.mib(),
            storage.retained_bytes,
            storage.discarded_blocks
        );
    }
    let node = Arc::new(Node::new(store)?);
    if let Some(endpoint) = replace_peer {
        node.replace_peer_trust(endpoint, &identity)?;
    }
    let stop = cancellation()?;
    println!("listen={local} invitation={invite}");
    io::stdout().flush()?;
    thread::scope(|scope| {
        let follow = Arc::clone(&node);
        let key = Arc::clone(&identity);
        let signal = Arc::clone(&stop);
        let outgoing: Vec<_> = outgoing.into_iter().collect();
        let manager = scope.spawn(move || {
            follow.follow_listener_with_services(&outgoing, &key, listening, services, &signal)
        });
        let result =
            node.serve_with_services(listener, identity, Arc::new(admission), services, &stop);
        stop.store(true, Ordering::Relaxed);
        manager
            .join()
            .map_err(|_| "peer manager stopped unexpectedly")??;
        result
    })
}
