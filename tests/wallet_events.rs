use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use cairn_rust::{
    RunResult,
    codec::{HEADER_BYTES, Header, Id},
    consensus::{Network, scan},
    node::Engine,
    rpc::{Admin, Endpoint},
    store::{DEFAULT_DISK, Store},
    wallet,
};
use ed25519_dalek::SigningKey;

struct Local {
    path: PathBuf,
    engine: Arc<Engine>,
    admin: Option<JoinHandle<RunResult<()>>>,
}

impl Local {
    fn start(path: &Path, net: Network) -> RunResult<Self> {
        let engine = Arc::new(Engine::new(Store::open(path, net, None, DEFAULT_DISK)?));
        let admin = Admin::bind(path, net, 0)?;
        let service = engine.clone();
        Ok(Self {
            path: path.to_owned(),
            engine,
            admin: Some(thread::spawn(move || admin.serve(service))),
        })
    }

    fn mine(&self, recipient: Id) -> RunResult<()> {
        let mut raw = self.engine.template(recipient, None)?;
        let mut header = Header::decode(&raw[..HEADER_BYTES])?;
        header.nonce = scan(&header, 10_000)?.solution.ok_or("test-nonce")?.0;
        raw[..HEADER_BYTES].copy_from_slice(&header.encode());
        self.engine.submit_block(&raw)?;
        Ok(())
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.engine.stop.store(true, Ordering::Release);
        if let Some(admin) = self.admin.take() {
            let _ = admin.join();
        }
    }
}

#[test]
fn authenticated_watch_reconciles_pending_confirmed_and_restarted_wallets() -> RunResult<()> {
    let net = Network::named("regtest")?;
    let directory = std::env::temp_dir().join(format!(
        "cairn-wallet-event-{}",
        hex::encode(wallet::random::<12>()?)
    ));
    let local = Local::start(&directory, net)?;
    let signer = SigningKey::from_bytes(&[36; 32]);
    let owner = signer.verifying_key().to_bytes();
    let receiver = SigningKey::from_bytes(&[37; 32]).verifying_key().to_bytes();
    let destination = wallet::address(net, receiver)?;
    for _ in 0..4 {
        local.mine(owner)?;
    }
    let endpoint = Endpoint::for_profile(&local.path, net)?;
    let known = endpoint.watch_wallet(None)?["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let target = Endpoint::for_profile(&local.path, net)?;
    let (started, running) = mpsc::channel();
    let previous = known.clone();
    let watch = thread::spawn(move || -> RunResult<_> {
        started.send(())?;
        let revision = target.watch_wallet(Some(&previous))?;
        let received = Instant::now();
        let balance = target.wallet_view(&destination, true)?;
        Ok((revision, received, Instant::now(), balance))
    });
    running.recv_timeout(Duration::from_secs(2))?;
    let address = wallet::address(net, receiver)?;
    let (unsigned, _) = endpoint.prepare(owner, &address, 10_000_000, 1_000, &BTreeSet::new())?;
    let signed = wallet::sign(&unsigned, net, &signer)?;
    let start = Instant::now();
    local.engine.submit_tx(signed.clone())?;
    let (event, delivered, calculated, pending) = watch.join().map_err(|_| "watch-thread")??;
    assert_ne!(event["revision"], known);
    assert!(delivered.duration_since(start) < Duration::from_secs(2));
    assert_eq!(pending["balance"]["confirmed"], "0");
    assert_eq!(pending["balance"]["unconfirmed"], "10000000");
    assert_eq!(pending["balance"]["spendable"], "0");
    assert_eq!(pending["history"]["entries"][0]["status"], "pending");
    local.engine.submit_tx(signed)?;
    assert_eq!(endpoint.watch_wallet(None)?, event);
    let accepted = Instant::now();
    local.mine(owner)?;
    let later = endpoint.watch_wallet(event["revision"].as_str())?;
    let confirmed = endpoint.wallet_view(&address, false)?;
    assert_ne!(event, later);
    assert_eq!(confirmed["balance"]["confirmed"], "10000000");
    assert_eq!(confirmed["balance"]["unconfirmed"], "0");
    assert_eq!(confirmed["balance"]["spendable"], "10000000");
    eprintln!(
        "wallet-event baseline: accepted-to-event={:?} subsequent-wallet-view={:?} mine-and-reconcile={:?}",
        delivered.duration_since(start),
        calculated.duration_since(delivered),
        accepted.elapsed()
    );
    drop(local);
    let restarted = Local::start(&directory, net)?;
    let endpoint = Endpoint::for_profile(&restarted.path, net)?;
    assert_ne!(later, endpoint.watch_wallet(later["revision"].as_str())?);
    assert_eq!(
        endpoint.wallet_view(&address, false)?["balance"],
        confirmed["balance"]
    );
    drop(restarted);
    fs::remove_dir_all(directory)?;
    Ok(())
}
