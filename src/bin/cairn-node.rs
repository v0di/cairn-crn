#![forbid(unsafe_code)]

use std::{path::Path, process::ExitCode};

use cairn::{Network, RunResult, node_cli, store::Store, wallet_file};
use zeroize::Zeroizing;

const HELP: &str = "Cairn Node
  cairn-node --network mainnet|testnet|regtest init DB
  cairn-node --network NETWORK verify DB
  cairn-node --network NETWORK recover SOURCE_DB NEW_DB
  cairn-node --network NETWORK create-identity FILE
  cairn-node --network NETWORK serve DB BIND IDENTITY [--advertise SOCKET]
             [--peer IP:PORT] [--replace-peer-trust IP:PORT]
             [--allow-peer ID] [--allow-wallet ID] [--open-peers]
             [--public-wallet] [--public-mining]";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cairn Node: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> RunResult<()> {
    let [flag, network, args @ ..] = args else {
        if matches!(args, [] | ["--help" | "-h"]) {
            println!("{HELP}");
            return Ok(());
        }
        return Err("specify --network before the command".into());
    };
    if *flag != "--network" {
        return Err("specify --network before the command".into());
    }
    let network = Network::named(network)?;
    match args {
        ["init", path] => {
            let store = Store::create(network, Path::new(path))?;
            println!("genesis={}", hex::encode(store.tip_id()));
        }
        ["verify", path] => {
            let clock = cairn::now();
            let store = Store::open(network, Path::new(path), clock)?;
            store.verify(clock)?;
            println!(
                "height={} tip={}",
                store.chain().tip().height,
                hex::encode(store.tip_id())
            );
        }
        ["recover", source, target] => {
            let id = Store::recover(network, Path::new(source), Path::new(target), cairn::now())?;
            println!("tip={}", hex::encode(id));
        }
        ["create-identity", file] => {
            let password =
                Zeroizing::new(rpassword::prompt_password("New node identity password: ")?);
            let confirm = Zeroizing::new(rpassword::prompt_password("Confirm password: ")?);
            if *confirm != *password || password.len() < 12 {
                return Err("use at least 12 bytes and enter the same password twice".into());
            }
            let id = wallet_file::create_identity(network, Path::new(file), password.as_bytes())?;
            println!("identity={}", hex::encode(id));
        }
        ["serve", db, bind, identity, options @ ..] => {
            node_cli::serve(network, db, bind, identity, options)?
        }
        _ => return Err("incorrect arguments. See --help.".into()),
    }
    Ok(())
}
