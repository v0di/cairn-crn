use std::{
    collections::BTreeSet,
    io::{self, BufRead, Read, Write},
    net::{SocketAddr, TcpListener},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use cairn::{
    Digest, Network, crypto,
    node::{self, Admission, Client, Node, Peer, Rejection, TransactionStatus},
    pow,
    store::Store,
    transaction::{MAX_BYTES, Transaction},
    transport::{Identity, Service},
    wallet_file,
    wallet_session::WalletSession,
};

use crate::{Result, clock, new_password, password, read_bounded};

pub(super) fn run(network: Network, args: &[&str]) -> Option<Result<()>> {
    let command = args.first()?;
    if !matches!(
        *command,
        "identity-create"
            | "identity-id"
            | "invitation"
            | "serve"
            | "remote-status"
            | "remote-balance"
            | "remote-tx-status"
            | "remote-submit"
            | "remote-pay"
            | "remote-mine"
    ) {
        return None;
    }
    Some(run_connected(network, args))
}

fn run_connected(network: Network, args: &[&str]) -> Result<()> {
    match args {
        ["identity-create", path] => {
            let password = new_password()?;
            let id = wallet_file::create_identity(network, Path::new(path), password.as_bytes())?;
            println!("identity={}", hex::encode(id));
        }
        ["identity-id", path] => {
            println!("identity={}", hex::encode(identity(network, path)?.id()))
        }
        ["invitation", endpoint, id] => {
            let invite = node::invitation(Peer {
                network,
                endpoint: endpoint.parse()?,
                id: digest(id)?,
            });
            node::parse_invitation(&invite)?;
            println!("{invite}");
        }
        ["serve", db, bind, identity_path, options @ ..] => {
            serve(network, db, bind, identity_path, options)?
        }
        ["remote-status", invitation, identity_path] => {
            let status = wallet(network, invitation, identity_path)?.status()?;
            println!("height={} tip={}", status.height, hex::encode(status.tip));
        }
        ["remote-balance", invitation, identity_path, address] => {
            let owner = crypto::decode_address(network, address)?;
            let balance = wallet(network, invitation, identity_path)?.balance(&owner)?;
            println!(
                "height={} spendable_grains={} immature_grains={} reserved_grains={} pending_incoming_grains={}",
                balance.status.height,
                balance.spendable,
                balance.immature,
                balance.reserved,
                balance.incoming
            );
        }
        ["remote-tx-status", invitation, identity_path, txid] => {
            let status =
                wallet(network, invitation, identity_path)?.transaction_status(&digest(txid)?)?;
            println!("status={status:?}");
        }
        ["remote-submit", invitation, identity_path, tx_path] => {
            let tx = Transaction::decode(&read_bounded(tx_path, MAX_BYTES)?)?;
            broadcast(&mut wallet(network, invitation, identity_path)?, &tx)?;
        }
        [
            "remote-pay",
            invitation,
            identity_path,
            wallet_path,
            destination,
            amount,
            fee,
            output,
        ] => {
            pay(
                parse(network, invitation)?,
                &identity(network, identity_path)?,
                Payment {
                    wallet_path,
                    destination,
                    amount: amount.parse()?,
                    fee: fee.parse()?,
                    output,
                },
            )?;
        }
        ["remote-mine", invitation, identity_path, reward] => {
            let stop = cancellation()?;
            let reward = crypto::decode_address(network, reward)?;
            let peer = parse(network, invitation)?;
            let identity = identity(network, identity_path)?;
            let mut client = Client::connect(peer, &identity, Service::Peer)?;
            let mut extra = [0; 8];
            getrandom::getrandom(&mut extra).map_err(|_| "os-entropy")?;
            let mut block = client.template(&reward, u64::from_be_bytes(extra))?;
            // Use a new authenticated session to submit after work instead of keeping an idle server worker.
            drop(client);
            block.header = pow::mine(&block.header, 4095, 1, pow::MEMORY_KIB, &stop)?
                .ok_or("mining cancelled or nonce range exhausted")?;
            let mut client = Client::connect(peer, &identity, Service::Peer)?;
            if client.status()?.tip != block.header.parent {
                return Err("mining template is stale".into());
            }
            if !client.submit_block(&block)? {
                return Err("block accepted on a competing branch".into());
            }
            println!(
                "height={} block={}",
                block.header.height,
                hex::encode(block.header.id())
            );
        }
        _ => return Err("incorrect connection command arguments. See --help.".into()),
    }
    Ok(())
}

fn identity(network: Network, path: &str) -> Result<Identity> {
    let password = zeroize::Zeroizing::new(rpassword::prompt_password(
        "Connection identity password: ",
    )?);
    Ok(wallet_file::load_identity(
        network,
        Path::new(path),
        password.as_bytes(),
    )?)
}

fn wallet(network: Network, invitation: &str, identity_path: &str) -> Result<Client> {
    let peer = parse(network, invitation)?;
    Client::connect(peer, &identity(network, identity_path)?, Service::Wallet)
}

fn parse(network: Network, invitation: &str) -> Result<Peer> {
    let peer = node::parse_invitation(invitation)?;
    if peer.network != network {
        return Err("invitation belongs to a different network".into());
    }
    Ok(peer)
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

fn serve(
    network: Network,
    db: &str,
    bind: &str,
    identity_path: &str,
    options: &[&str],
) -> Result<()> {
    let mut outgoing = BTreeSet::new();
    let mut admission = Admission::default();
    let mut advertise = None;
    let mut options = options.iter().copied();
    while let Some(option) = options.next() {
        match option {
            "--open-peers" => admission.open_peers = true,
            "--advertise" if advertise.is_none() => {
                advertise = Some(
                    options
                        .next()
                        .ok_or("advertise endpoint required")?
                        .parse::<SocketAddr>()?,
                )
            }
            "--peer" => {
                outgoing.insert(parse(
                    network,
                    options.next().ok_or("peer invitation required")?,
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
    let identity = Arc::new(identity(network, identity_path)?);
    let listener = TcpListener::bind(bind.parse::<SocketAddr>()?)?;
    let local = listener.local_addr()?;
    let public = advertise.unwrap_or(local);
    let invite = node::invitation(Peer {
        network,
        endpoint: public,
        id: identity.id(),
    });
    node::parse_invitation(&invite)?;
    if outgoing.iter().any(|peer| peer.id == identity.id()) {
        return Err("a node cannot follow its own identity".into());
    }
    let node = Arc::new(Node::new(Store::open(network, Path::new(db), clock()?)?)?);
    let stop = cancellation()?;
    println!("listen={local} invitation={invite}");
    io::stdout().flush()?;
    thread::scope(|scope| {
        let follow = Arc::clone(&node);
        let key = Arc::clone(&identity);
        let signal = Arc::clone(&stop);
        let outgoing: Vec<_> = outgoing.into_iter().collect();
        let manager = scope.spawn(move || follow.follow_network(&outgoing, &key, public, &signal));
        let result = node.serve(listener, identity, Arc::new(admission), &stop);
        stop.store(true, Ordering::Relaxed);
        manager
            .join()
            .map_err(|_| "peer manager stopped unexpectedly")??;
        result
    })
}

struct Payment<'a> {
    wallet_path: &'a str,
    destination: &'a str,
    amount: u64,
    fee: u64,
    output: &'a str,
}

fn pay(peer: Peer, identity: &Identity, payment: Payment<'_>) -> Result<()> {
    let Payment {
        wallet_path,
        destination,
        amount,
        fee,
        output,
    } = payment;
    let network = peer.network;
    crypto::decode_address(network, destination)?;
    let password = password()?;
    let mut session =
        WalletSession::unlock(network, Path::new(wallet_path), password.as_bytes(), 0)?;
    drop(password);
    let mut client = Client::connect(peer, identity, Service::Wallet)?;
    let total = session
        .review_payment(&mut client, destination, amount, fee)?
        .total;
    drop(client);
    println!(
        "network={} recipient={destination} amount_grains={amount} fee_grains={fee} total_grains={total}",
        network.name()
    );
    eprint!("Type SEND to authorize this payment: ");
    io::stderr().flush()?;
    let mut confirmation = String::new();
    io::stdin().lock().take(16).read_line(&mut confirmation)?;
    if confirmation.trim_end() != "SEND" {
        return Err("payment cancelled".into());
    }
    let mut client = Client::connect(peer, identity, Service::Wallet)?;
    let tx = session.authorize_payment(&mut client, Path::new(output))?;
    drop(session);
    broadcast(&mut client, &tx)
}

fn broadcast(client: &mut Client, tx: &Transaction) -> Result<()> {
    if tx.body().network != client.network() {
        return Err("payment belongs to a different network".into());
    }
    let id = tx.id();
    println!("txid={}", hex::encode(id));
    if let Err(error) = client.submit_transaction(tx) {
        if error.downcast_ref::<Rejection>().is_some() {
            return Err(error);
        }
        return Err(format!("Submission unconfirmed. Check remote-tx-status for this transaction before retrying. {error}").into());
    }
    match client.transaction_status(&id) {
        Ok(TransactionStatus::Pending) => println!("status=pending"),
        Ok(TransactionStatus::Confirmed(height)) => println!("status=confirmed height={height}"),
        _ => println!("status=submitted"),
    }
    Ok(())
}
