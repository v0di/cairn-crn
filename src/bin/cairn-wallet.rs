#![forbid(unsafe_code)]

use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use cairn::{
    Network, RunResult, address_connection, crypto,
    header_chain::HeaderChain,
    light_wallet::{FilterPolicy, WalletScan},
    node::Client,
    service_discovery::{self, MAX_CONNECTIONS},
    transaction::{self, Transaction},
    transport::Service,
    wallet::Recovery,
    wallet_file,
};
use zeroize::Zeroizing;

const HELP: &str = "Cairn Wallet
  cairn-wallet --network NETWORK create WALLET
  cairn-wallet --network NETWORK restore|backup SOURCE DESTINATION
  cairn-wallet --network NETWORK address WALLET
  cairn-wallet --network NETWORK [--node NODE ...] [--no-discover] balance|history WALLET
  cairn-wallet --network NETWORK [--node NODE ...] [--no-discover] sign WALLET RECIPIENT AMOUNT_GRAINS FEE_GRAINS OUTBOX
  cairn-wallet --network NETWORK [--node NODE ...] sign WALLET RECIPIENT AMOUNT_GRAINS [RECIPIENT AMOUNT_GRAINS ...] FEE_GRAINS OUTBOX
  cairn-wallet --network NETWORK [--node NODE ...] [--no-discover] broadcast OUTBOX
  Use --node IP:PORT and --trust-on-first-use for a new address.
  Use --replace-node-trust IP:PORT to explicitly accept a changed node identity.
  A scan discovers signed nodes and checks filters across two nodes by default.
  Use --trust-configured-node to restrict scanning to one personal node.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cairn Wallet: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> RunResult<()> {
    if matches!(args, [] | ["--help" | "-h"]) {
        println!("{HELP}");
        return Ok(());
    }
    let ["--network", name, tail @ ..] = args else {
        return Err("specify --network before the command".into());
    };
    let network = Network::named(name)?;
    let mut tail = tail;
    let mut nodes = Vec::new();
    let mut discover = None;
    let mut trusted = false;
    let mut first_use = false;
    let mut replace = None;
    loop {
        tail = match tail {
            ["--node", code, rest @ ..] if nodes.len() < MAX_CONNECTIONS => {
                nodes.push(*code);
                rest
            }
            ["--trust-on-first-use", rest @ ..] => {
                first_use = true;
                rest
            }
            ["--replace-node-trust", endpoint, rest @ ..] if replace.is_none() => {
                replace = Some(*endpoint);
                rest
            }
            ["--discover", rest @ ..] => {
                discover = Some(true);
                rest
            }
            ["--no-discover", rest @ ..] => {
                discover = Some(false);
                rest
            }
            ["--trust-configured-node", rest @ ..] => {
                trusted = true;
                rest
            }
            _ => break,
        };
    }
    if trusted && (discover == Some(true) || nodes.len() != 1) {
        return Err(
            "single-node trust requires exactly one configured node and discovery disabled".into(),
        );
    }
    match tail {
        ["create", file] => {
            let password = password("New wallet password: ")?;
            if password.len() < 12 || *password != *self::password("Confirm password: ")? {
                return Err("use matching passwords with at least 12 bytes".into());
            }
            wallet_file::create(
                Path::new(file),
                &Recovery::generate(network)?,
                password.as_bytes(),
            )?;
            return Ok(());
        }
        ["restore" | "backup", source, destination] => {
            wallet_file::copy_verified(
                network,
                Path::new(source),
                Path::new(destination),
                password("Wallet password: ")?.as_bytes(),
            )?;
            return Ok(());
        }
        ["address", file] => {
            let key = wallet_file::load(
                network,
                Path::new(file),
                password("Wallet password: ")?.as_bytes(),
            )?
            .spending_key(0)?;
            println!(
                "{}",
                crypto::address(network, &crypto::owner(network, &key.public_key()))
            );
            return Ok(());
        }
        _ => {}
    }
    let nodes =
        address_connection::cli_targets(network, &nodes, Service::WalletSync, first_use, replace)?;
    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    let mut clients: Vec<Client> = service_discovery::connect(
        network,
        &nodes,
        Service::WalletSync,
        discover.unwrap_or(!trusted),
        &stop,
    )?
    .into_iter()
    .map(|(_, client)| client)
    .collect();
    if let ["broadcast", source] = tail {
        let mut bytes = Vec::new();
        std::fs::File::open(source)?
            .take(transaction::MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        let tx = Transaction::decode(&bytes)?;
        if tx.body().network != network {
            return Err("transaction-network".into());
        }
        let id = hex::encode(tx.id());
        println!("transaction={id}");
        for client in &mut clients {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if client.submit_transaction(&tx).is_ok() {
                println!("submitted={id}");
                return Ok(());
            }
        }
        return Err("submission unconfirmed. Preserve the signed outbox and check local history before sending again".into());
    }
    let (["balance" | "history", wallet] | ["sign", wallet, ..]) = tail else {
        return Err("incorrect arguments. See --help.".into());
    };
    let key = wallet_file::load(
        network,
        Path::new(wallet),
        password("Wallet password: ")?.as_bytes(),
    )?
    .spending_key(0)?;
    let owner = crypto::owner(network, &key.public_key());
    let mut headers = HeaderChain::new(network)?;
    clients.retain_mut(|client| headers.synchronize(client, &stop).is_ok());
    if clients.is_empty() {
        return Err("no node completed header synchronization".into());
    }
    let policy = if trusted {
        FilterPolicy::TrustConfiguredNode
    } else {
        FilterPolicy::RequireTwoNodes
    };
    let mut scan = WalletScan::new(network, [owner]);
    scan.synchronize(&headers, &mut clients, policy, &stop)?;
    match tail {
        ["balance", _] => {
            let balance = scan.balance(&headers)?;
            println!(
                "height={} spendable_confirmed_grains={} immature_grains={}",
                balance.status.height, balance.spendable, balance.immature
            );
        }
        ["history", _] => {
            for row in scan.history(&headers)? {
                println!(
                    "height={} timestamp={} grains={} coinbase={} transaction={}",
                    row.height,
                    row.timestamp,
                    row.grains,
                    row.coinbase,
                    hex::encode(row.id)
                );
            }
        }
        ["sign", _, recipients @ .., fee, output] => {
            if recipients.len() < 2
                || !recipients.len().is_multiple_of(2)
                || recipients.len() > 2 * cairn::transaction::MAX_OUTPUTS
            {
                return Err("Provide an address and amount in grains for each recipient.".into());
            }
            let mut outputs = Vec::new();
            for pair in recipients.as_chunks::<2>().0 {
                outputs.push(cairn::transaction::Output {
                    owner: crypto::decode_address(network, pair[0])?,
                    amount: pair[1].parse()?,
                });
            }
            let draft = if outputs.len() == 1 {
                scan.prepare(
                    &headers,
                    owner,
                    outputs[0].owner,
                    outputs[0].amount,
                    fee.parse()?,
                )?
            } else {
                scan.prepare_many(&headers, owner, outputs, fee.parse()?)?
            };
            let review = draft.review();
            for pair in recipients.as_chunks::<2>().0 {
                println!(
                    "recipient={} amount_grains={}",
                    pair[0],
                    pair[1].parse::<u64>()?
                );
            }
            println!(
                "network={} amount_grains={} fee_grains={} debit_grains={}",
                network.name(),
                review.amount,
                review.fee,
                review.total
            );
            print!("Type SIGN to authorize: ");
            io::stdout().flush()?;
            let mut confirm = String::new();
            io::stdin().lock().take(16).read_line(&mut confirm)?;
            if confirm.trim() != "SIGN" {
                return Err("authorization cancelled".into());
            }
            let mut checked = false;
            for client in &mut clients {
                checked |= headers.synchronize(client, &stop).is_ok();
            }
            if !checked {
                return Err("could not recheck the payment against the latest chain".into());
            }
            let tx = draft.authorize(&headers, &key, Path::new(output))?;
            println!("signed={}", hex::encode(tx.id()));
        }
        _ => return Err("incorrect arguments. See --help.".into()),
    }
    Ok(())
}

fn password(prompt: &str) -> RunResult<Zeroizing<String>> {
    Ok(Zeroizing::new(rpassword::prompt_password(prompt)?))
}
