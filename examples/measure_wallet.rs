use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    thread,
    time::Instant,
};

use cairn_rust::{
    RunResult,
    codec::{HEADER_BYTES, Header},
    consensus::{GENESIS_TIME, Network, scan},
    node::Engine,
    rpc::{Admin, Endpoint},
    store::{DEFAULT_DISK, Store},
    wallet,
};
use serde_json::json;

fn main() -> RunResult<()> {
    let directory = PathBuf::from(std::env::args_os().nth(1).ok_or("new-directory-required")?);
    std::fs::create_dir(&directory)?;
    let network = Network::named("regtest")?;
    let owner = [42; 32];
    let address = wallet::address(network, owner)?;
    let engine = Arc::new(Engine::new(Store::open(
        &directory,
        network,
        None,
        DEFAULT_DISK,
    )?));
    for height in 1..=64 {
        let mut block = engine.template(owner, Some(GENESIS_TIME + height * 10))?;
        let mut header = Header::decode(&block[..HEADER_BYTES])?;
        header.nonce = scan(&header, 16_000)?.solution.ok_or("benchmark-nonce")?.0;
        block[..HEADER_BYTES].copy_from_slice(&header.encode());
        if !engine.submit_block(&block)?.selected {
            return Err("benchmark-chain".into());
        }
    }
    let admin = Admin::bind(&directory, network, 0)?;
    let worker = engine.clone();
    let server = thread::spawn(move || admin.serve(worker));
    let report = (|| -> RunResult<_> {
        let endpoint = Endpoint::for_profile(&directory, network)?;
        let mut latencies = [Vec::new(), Vec::new()];
        for sample in 0..100 {
            for mode in [sample % 2, 1 - sample % 2] {
                let start = Instant::now();
                let (balance, history) = if mode == 0 {
                    let balance = endpoint.balance(&address)?;
                    let status = endpoint.call("status", json!({}))?;
                    let history = endpoint.history(&address, None, status["tip"].as_str())?;
                    (balance, history)
                } else {
                    let view = endpoint.wallet_view(&address, true)?;
                    (view["balance"].clone(), view["history"].clone())
                };
                latencies[mode].push(start.elapsed().as_micros());
                if balance["spendable"] != "310000000000"
                    || balance["tip"] != history["tip"]
                    || history["entries"].as_array().map(Vec::len) != Some(50)
                {
                    return Err("benchmark-wallet-state".into());
                }
            }
        }
        for values in &mut latencies {
            values.sort_unstable();
        }
        Ok(json!({
            "network":"regtest","coins":64,"historyRows":50,"samplesPerMode":100,
            "threeRequestMedianUs":latencies[0][49],"threeRequestP95Us":latencies[0][94],
            "singleRequestMedianUs":latencies[1][49],"singleRequestP95Us":latencies[1][94],
        }))
    })();
    engine.stop.store(true, Ordering::Release);
    server.join().map_err(|_| "benchmark-worker")??;
    println!("{}", report?);
    Ok(())
}
