#![forbid(unsafe_code)]
use std::{fs, path::PathBuf, time::Instant};

use cairn_rust::{
    RunResult,
    codec::{Header, Output, encode_block, encode_tx},
    consensus::{GENESIS_TIME, Network, asert, block_id, merkle, scan, tx_id},
    store::{DEFAULT_DISK, Store},
};
use ed25519_dalek::SigningKey;
use serde_json::json;

fn main() -> RunResult<()> {
    let [directory, count] = std::env::args()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "measure NEW-DIRECTORY BLOCKS")?;
    let directory = PathBuf::from(directory);
    let count = count.parse::<u32>()?;
    if count == 0 || count > 100_000 {
        return Err("benchmark-limit".into());
    }
    fs::create_dir(&directory)?;
    let net = Network::named("regtest")?;
    let start = Instant::now();
    let store = Store::open(&directory, net, None, DEFAULT_DISK)?;
    let mut parent = net.genesis();
    let public = SigningKey::from_bytes(&[42; 32]).verifying_key().to_bytes();
    let mut body_bytes = 124;
    for height in 1..=count {
        let coinbase = encode_tx(
            net.id,
            1,
            height,
            0,
            &[],
            &[Output {
                amount: 5_000_000_000,
                owner: public,
            }],
        )?;
        let mut header = Header {
            version: 1,
            network: net.id,
            height,
            parent: block_id(&parent),
            merkle: merkle(&[tx_id(&coinbase)]),
            time: GENESIS_TIME + 10 * u64::from(height),
            target: asert(net, parent.height, parent.time),
            nonce: 0,
        };
        header.nonce = scan(&header, 1_000_000)?
            .solution
            .ok_or("benchmark-nonce")?
            .0;
        let raw = encode_block(&header, &[&coinbase])?;
        body_bytes += raw.len();
        store.add(&raw, GENESIS_TIME + 10 * u64::from(count) + 120)?;
        parent = header;
    }
    let elapsed = start.elapsed();
    let status = store.status()?;
    let digest = store.integrity_digest()?;
    drop(store);
    let reopen = Instant::now();
    let reopened = Store::open(&directory, net, None, DEFAULT_DISK)?;
    let open_ms = reopen.elapsed().as_secs_f64() * 1000.0;
    if reopened.integrity_digest()? != digest {
        return Err("benchmark-reopen-mismatch".into());
    }
    println!(
        "{}",
        json!({"blocks":count,"elapsedMs":elapsed.as_secs_f64()*1000.0,"blocksPerSecond":f64::from(count)/elapsed.as_secs_f64(),
        "reopenMs":open_ms,"rawBytes":body_bytes,"databaseBytes":status["bytes"],"utxos":status["utxos"],
        "scope":"single store, serial empty Regtest block construction and PoW, validation and durable commit"})
    );
    Ok(())
}
