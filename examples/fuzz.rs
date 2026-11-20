#![forbid(unsafe_code)]
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use cairn_rust::{
    RunResult,
    codec::{Header, Output, Tx, encode_block, encode_tx},
    consensus::{GENESIS_TIME, Network, asert, block_id, merkle, scan, tx_id},
    ledger::Ledger,
    phone, wire,
};
use ed25519_dalek::SigningKey;
use serde_json::json;

fn next(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 32
}

fn main() -> RunResult<()> {
    let seconds = std::env::args()
        .nth(1)
        .map(|item| item.parse::<u64>())
        .transpose()?
        .unwrap_or(30);
    if !(1..=3600).contains(&seconds) {
        return Err("seconds-limit".into());
    }
    let net = Network::named("regtest")?;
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
        network: 3,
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
    let fixture = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
    let invitation = format!("cairn-wallet:1:{}",URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json!({
        "address":"localhost:39600", "certificate":URL_SAFE_NO_PAD.encode(fixture.cert.der().as_ref()),
        "code":"00".repeat(16), "expires":cairn_rust::now()+300, "network":"regtest"
    }))?));
    phone::inspect(&invitation, net)?;
    let start = Instant::now();
    let budget = Duration::from_secs(seconds);
    let mut seed = 0x8473_75a2_3491_1786u64;
    let mut counters = [0u64; 4];
    while start.elapsed() < budget {
        let which = next(&mut seed) as usize % counters.len();
        let corpus = match which {
            0 => coin.as_slice(),
            1 => block.as_slice(),
            2 => frames[next(&mut seed) as usize % frames.len()],
            _ => invitation.as_bytes(),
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
                }
            }
            1 => {
                let _ = Ledger::new(net)?.add(&bytes, GENESIS_TIME + 1000);
            }
            2 => {
                if let Ok(value) = wire::decode(&bytes)
                    && let Some(ids) = value.get("ids")
                {
                    let _ = wire::hashes(ids, 32);
                }
            }
            _ => {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    let _ = phone::inspect(text, net);
                }
            }
        }
        counters[which] += 1;
    }
    println!(
        "{}",
        json!({"actualMs":start.elapsed().as_millis(),"transactionInputs":counters[0],
        "blockInputs":counters[1],"wireInputs":counters[2],"invitationInputs":counters[3],"campaign":"seeded parser and validation mutation"})
    );
    Ok(())
}
