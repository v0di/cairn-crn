#![forbid(unsafe_code)]
use std::{
    fs,
    io::Cursor,
    path::Path,
    time::{Duration, Instant},
};

use cairn_rust::{
    RunResult,
    codec::{Block, HEADER_BYTES, Header, Input, Outpoint, Output, Tx, encode_block, encode_tx},
    consensus::{GENESIS_TIME, Network, asert, block_id, merkle, scan, tx_id},
    ledger::Ledger,
    node::Engine,
    phone,
    store::{DEFAULT_DISK, Store},
    wallet, wire,
};
use ed25519_dalek::SigningKey;
use serde_json::json;

fn next(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 32
}

fn funded_spend(net: Network, directory: &Path) -> RunResult<(Engine, Vec<u8>)> {
    const OUTPUT_AMOUNT: u64 = 4_999_999_000;
    fs::create_dir(directory)?;
    let key = SigningKey::from_bytes(&[39; 32]);
    let owner = key.verifying_key().to_bytes();
    let engine = Engine::new(Store::open(directory, net, None, DEFAULT_DISK)?);
    let mut first_reward = None;
    for height in 1u64..=3 {
        let mut template = engine.template(owner, Some(GENESIS_TIME + 10 * height))?;
        let mut header = Header::decode(&template[..HEADER_BYTES])?;
        header.nonce = scan(&header, 5_000)?.solution.ok_or("fuzz-seed-proof")?.0;
        template[..HEADER_BYTES].copy_from_slice(&header.encode());
        if height == 1 {
            first_reward = Some(tx_id(Block::decode(&template)?.txs[0].raw));
        }
        if !engine.submit_block(&template)?.selected {
            return Err("fuzz-seed-chain".into());
        }
    }
    let unsigned = encode_tx(
        net.id,
        0,
        0,
        0,
        &[Input {
            point: Outpoint {
                id: first_reward.ok_or("fuzz-seed-outpoint")?,
                index: 0,
            },
            owner,
            signature: [0; 64],
        }],
        &[Output {
            owner,
            amount: OUTPUT_AMOUNT,
        }],
    )?;
    let signed = wallet::sign(&unsigned, net, &key)?;
    assert_eq!(engine.store.validate_pending(&Tx::decode(&signed)?)?, 1_000);
    Ok((engine, signed))
}

fn main() -> RunResult<()> {
    let mut args = std::env::args().skip(1);
    let seconds = args
        .next()
        .map(|item| item.parse::<u64>())
        .transpose()?
        .unwrap_or(30);
    if !(1..=3600).contains(&seconds) {
        return Err("seconds-limit".into());
    }
    let net = Network::named("regtest")?;
    let spend = args
        .next()
        .map(|path| funded_spend(net, Path::new(&path)))
        .transpose()?;
    if args.next().is_some() {
        return Err("fuzz SECONDS [NEW-DIRECTORY]".into());
    }
    let public = SigningKey::from_bytes(&[29; 32]).verifying_key().to_bytes();
    let coin = encode_tx(
        net.id,
        1,
        1,
        0,
        &[],
        &[Output {
            owner: public,
            amount: 5_000_000_000,
        }],
    )?;
    let mut header = Header {
        version: 1,
        network: net.id,
        height: 1,
        parent: block_id(&net.genesis()),
        merkle: merkle(&[tx_id(&coin)]),
        time: GENESIS_TIME + 10,
        target: asert(net, 0, GENESIS_TIME),
        nonce: 0,
    };
    header.nonce = scan(&header, 1000)?.solution.ok_or("fuzz-seed-proof")?.0;
    let block = encode_block(&header, &[&coin])?;
    let frames = [
        br#"{"ids":[],"kind":"b","t":"inv"}"#.as_slice(),
        br#"{"ids":[],"ids":[],"kind":"b","t":"inv"}"#,
        br#"{"addresses":["127.0.0.1:39371"],"t":"addr"}"#,
    ];
    let mut framed = Vec::new();
    let magic = wire::PEER_MAGIC;
    wire::write(&mut framed, magic, &wire::decode(frames[0])?)?;
    let endpoint = "localhost:39600";
    phone::validate_address(endpoint, &"00".repeat(32))?;
    let connection = phone::ConnectionDetails::new(endpoint, net, &"9a".repeat(32))?.encode()?;
    let start = Instant::now();
    let budget = Duration::from_secs(seconds);
    let mut seed = 0x8473_75a2_3491_1786u64;
    let mut counters = [0u64; 5];
    while start.elapsed() < budget {
        let which = next(&mut seed) as usize % counters.len();
        let corpus = match which {
            0 => spend.as_ref().map_or(coin.as_slice(), |(_, raw)| raw),
            1 => block.as_slice(),
            2 if spend.is_some() => framed.as_slice(),
            2 => frames[next(&mut seed) as usize % frames.len()],
            3 => endpoint.as_bytes(),
            _ => connection.as_bytes(),
        };
        let mut bytes = corpus.to_vec();
        let edits = next(&mut seed) % 5;
        for _ in 0..edits {
            let pos = next(&mut seed) as usize % bytes.len();
            bytes[pos] ^= next(&mut seed) as u8;
        }
        if next(&mut seed).is_multiple_of(5) {
            bytes.truncate(next(&mut seed) as usize % bytes.len());
        }
        match which {
            0 => {
                if let Ok(tx) = Tx::decode(&bytes) {
                    let _ = tx.unsigned();
                    if let Some((engine, original)) = &spend {
                        let result = engine.store.validate_pending(&tx);
                        match result {
                            Ok(fee) => {
                                assert_eq!(fee, 1_000);
                                assert_eq!(&bytes, original);
                            }
                            Err(_) => assert_ne!(&bytes, original),
                        }
                    }
                }
            }
            1 => {
                let _ = Ledger::new(net)?.add(&bytes, GENESIS_TIME + 1000);
            }
            2 => {
                let decoded = if spend.is_some() {
                    let mut input = Cursor::new(&bytes);
                    let result = wire::read(&mut input, magic, 512, &mut wire::Budget::default());
                    if let Ok(Some(value)) = result {
                        let mut canonical = Vec::new();
                        wire::write(&mut canonical, magic, &value)?;
                        assert_eq!(canonical, bytes[..input.position() as usize]);
                        Some(value)
                    } else {
                        None
                    }
                } else {
                    wire::decode(&bytes).ok()
                };
                if let Some(ids) = decoded.as_ref().and_then(|value| value.get("ids")) {
                    let _ = wire::hashes(ids, 32);
                }
            }
            3 => {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    let _ = phone::validate_address(text, &"00".repeat(32));
                }
            }
            _ => {
                if let Ok(text) = std::str::from_utf8(&bytes)
                    && let Ok(details) = phone::ConnectionDetails::decode(text)
                {
                    assert_eq!(details.encode()?, text);
                }
            }
        }
        counters[which] += 1;
    }
    println!(
        "{}",
        json!({"actualMs":start.elapsed().as_millis(),"transactionInputs":counters[0],
        "blockInputs":counters[1],"wireInputs":counters[2],"endpointInputs":counters[3],
        "connectionCodeInputs":counters[4],
        "statefulSpendAndFraming":spend.is_some(),"campaign":"seeded parser and validation mutation"})
    );
    Ok(())
}
