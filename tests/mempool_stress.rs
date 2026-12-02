#![forbid(unsafe_code)]

use std::{fs, path::PathBuf};

use cairn_rust::{
    RunResult,
    codec::{Block, HEADER_BYTES, Header, Id, Input, Outpoint, Output, encode_tx},
    consensus::{GENESIS_TIME, Network, scan, tx_id},
    node::Engine,
    store::{DEFAULT_DISK, Store},
    wallet,
};
use ed25519_dalek::SigningKey;

const REWARD: u64 = 5_000_000_000;
const BASE_FEE: u64 = 2_000;
const LARGE_FEE: u64 = 4_000;
const CHUNK: u64 = 10_000_000;
const LIMIT: usize = 2_048;

struct Profile(PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mine(engine: &Engine, owner: Id, height: u64) -> RunResult<Vec<u8>> {
    let mut block = engine.template(owner, Some(GENESIS_TIME + height * 10))?;
    let mut header = Header::decode(&block[..HEADER_BYTES])?;
    header.nonce = scan(&header, 50_000)?.solution.ok_or("load-test-proof")?.0;
    block[..HEADER_BYTES].copy_from_slice(&header.encode());
    assert!(engine.submit_block(&block)?.selected);
    Ok(block)
}

fn payment(
    net: Network,
    key: &SigningKey,
    point: Outpoint,
    outputs: &[Output],
) -> RunResult<Vec<u8>> {
    let owner = key.verifying_key().to_bytes();
    let raw = encode_tx(
        net.id,
        0,
        0,
        0,
        &[Input {
            point,
            owner,
            signature: [0; 64],
        }],
        outputs,
    )?;
    wallet::sign(&raw, net, key)
}

#[test]
fn fills_default_mempool_then_evicts_and_mines_by_fee() -> RunResult<()> {
    let directory = std::env::temp_dir().join(format!(
        "cairn-mempool-load-{}",
        hex::encode(wallet::random::<12>()?)
    ));
    fs::create_dir(&directory)?;
    let profile = Profile(directory);
    let net = Network::named("regtest")?;
    let source = SigningKey::from_bytes(&[42; 32]);
    let owner = source.verifying_key().to_bytes();
    let recipient = SigningKey::from_bytes(&[43; 32]).verifying_key().to_bytes();
    let engine = Engine::new(Store::open(&profile.0, net, None, DEFAULT_DISK)?);
    let mut rewards = Vec::new();
    for height in 1..=20 {
        let block = mine(&engine, owner, height)?;
        rewards.push(tx_id(Block::decode(&block)?.txs[0].raw));
    }

    let mut coins = Vec::new();
    let tail = REWARD - 1_000 - 127 * CHUNK;
    for id in rewards.into_iter().take(17) {
        let mut outputs = vec![
            Output {
                amount: CHUNK,
                owner
            };
            128
        ];
        outputs[127].amount = tail;
        let split = payment(net, &source, Outpoint { id, index: 0 }, &outputs)?;
        let id = engine.submit_tx(split)?;
        coins.extend(outputs.into_iter().enumerate().map(|(index, output)| {
            (
                Outpoint {
                    id,
                    index: index as u32,
                },
                output.amount,
            )
        }));
    }
    mine(&engine, owner, 21)?;

    let mut pool_bytes = 0usize;
    for &(point, amount) in &coins[..LIMIT] {
        let raw = payment(
            net,
            &source,
            point,
            &[Output {
                owner: recipient,
                amount: amount - BASE_FEE,
            }],
        )?;
        pool_bytes += raw.len();
        engine.submit_tx(raw)?;
    }
    let status = engine.status()?;
    assert_eq!(status["mempool"], LIMIT);
    assert_eq!(status["mempoolBytes"], pool_bytes);

    let (point, amount) = coins[LIMIT];
    let low = payment(
        net,
        &source,
        point,
        &[Output {
            owner: recipient,
            amount: amount - BASE_FEE,
        }],
    )?;
    assert_eq!(
        engine.submit_tx(low).unwrap_err().to_string(),
        "mempool-capacity"
    );
    let high = payment(
        net,
        &source,
        point,
        &[Output {
            owner: recipient,
            amount: amount - LARGE_FEE,
        }],
    )?;
    let high_id = engine.submit_tx(high)?;
    let status = engine.status()?;
    assert_eq!(status["mempool"], LIMIT);
    assert_eq!(status["mempoolBytes"], pool_bytes);

    let block = mine(&engine, owner, 22)?;
    let block = Block::decode(&block)?;
    assert_eq!(block.txs.len(), 1024);
    assert_eq!(tx_id(block.txs[1].raw), high_id);
    assert_eq!(
        block.txs[0].outputs[0].amount,
        REWARD + LARGE_FEE + 1022 * BASE_FEE
    );
    assert_eq!(engine.status()?["mempool"], LIMIT - 1023);
    Ok(())
}
