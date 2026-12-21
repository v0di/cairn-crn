#![forbid(unsafe_code)]

use std::{
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use cairn::{
    Network, RunResult, address_connection, crypto, miner, pow,
    service_discovery::{DEFAULT_DISCOVERY, MAX_CONNECTIONS},
    transport::Service,
};

const HELP: &str = "Cairn Miner
  cairn-miner --network NETWORK --reward ADDRESS --node IP:PORT [--node IP:PORT ...]
              [--trust-on-first-use] [--no-discover] [--workers N] [--memory-mib N] [--once]
  Signed discovery is enabled by default on the selected network.
  Use --replace-node-trust IP:PORT to explicitly accept a changed node identity.
  Verified headers are cached per network. Use --state-dir DIR for an isolated cache.
  Available networks are mainnet, testnet and regtest. Use Ctrl+C to stop.
  The miner builds subsidy-only blocks with the consensus CPU algorithm.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cairn Miner: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> RunResult<()> {
    if matches!(args, [] | ["--help" | "-h"]) {
        println!("{HELP}");
        return Ok(());
    }
    let mut network = None;
    let mut reward = None;
    let mut endpoints = Vec::new();
    let mut workers = 1;
    let mut memory = None;
    let mut discover = DEFAULT_DISCOVERY;
    let mut once = false;
    let mut first_use = false;
    let mut replace = None;
    let mut state_dir = None;
    let mut args = args.iter().copied();
    while let Some(flag) = args.next() {
        match flag {
            "--network" if network.is_none() => {
                network = Some(Network::named(args.next().ok_or("network required")?)?)
            }
            "--reward" if reward.is_none() => {
                reward = Some(args.next().ok_or("reward address required")?)
            }
            "--node" if endpoints.len() < MAX_CONNECTIONS => {
                endpoints.push(args.next().ok_or("node IP and port required")?)
            }
            "--trust-on-first-use" => first_use = true,
            "--state-dir" if state_dir.is_none() => {
                state_dir = Some(PathBuf::from(
                    args.next().ok_or("state directory required")?,
                ))
            }
            "--replace-node-trust" if replace.is_none() => {
                replace = Some(args.next().ok_or("replacement IP and port required")?)
            }
            "--workers" => workers = args.next().ok_or("worker count required")?.parse::<u16>()?,
            "--memory-mib" => {
                memory = Some(
                    args.next()
                        .ok_or("memory budget required")?
                        .parse::<u32>()?
                        .checked_mul(1024)
                        .ok_or("memory budget too large")?,
                )
            }
            "--discover" => discover = true,
            "--no-discover" => discover = false,
            "--once" => once = true,
            _ => return Err("unknown or repeated argument. See --help.".into()),
        }
    }
    let network = network.ok_or("network required")?;
    let reward = crypto::decode_address(network, reward.ok_or("reward address required")?)?;
    if endpoints.is_empty() {
        return Err("configure at least one node on the selected network".into());
    }
    let endpoints =
        address_connection::cli_targets(network, &endpoints, Service::Mining, first_use, replace)?;
    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    let root = state_dir.map_or_else(miner::user_state_root, Ok)?;
    miner::mine_cached(
        miner::Config {
            network,
            endpoints: &endpoints,
            discover,
            reward,
            workers,
            memory_kib: memory.unwrap_or(u32::from(workers) * pow::MEMORY_KIB),
        },
        &stop,
        |event| {
            match event {
                miner::Event::Accepted { height, id } => {
                    println!("accepted height={height} block={}", hex::encode(id));
                    return !once;
                }
                miner::Event::Waiting(error) => eprintln!("Mining paused. {error}"),
                miner::Event::CheckpointWarning(reason) => eprintln!("{reason}"),
                _ => {}
            }
            true
        },
        &root,
        None,
    )
}
