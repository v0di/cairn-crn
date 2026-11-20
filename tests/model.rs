use std::{collections::BTreeMap, fs, path::PathBuf};

use cairn_rust::{
    RunResult,
    codec::{Block, Header, Input, Outpoint, Output, Tx, encode_block, encode_tx},
    consensus::{GENESIS_TIME, Network, asert, block_id, merkle, scan, tx_id},
    store::{DEFAULT_DISK, Store},
    wallet,
};
use ed25519_dalek::SigningKey;

struct Profile(PathBuf);
type ModelPayment = (Outpoint, Vec<u8>, [(usize, u64); 2]);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn independent_outpoint_model_matches_each_committed_state() -> RunResult<()> {
    let folder = Profile(std::env::temp_dir().join(format!(
        "cairn-model-{}",
        hex::encode(wallet::random::<16>()?)
    )));
    fs::create_dir(&folder.0)?;
    let net = Network::named("regtest")?;
    let keys = [
        SigningKey::from_bytes(&[91; 32]),
        SigningKey::from_bytes(&[93; 32]),
    ];
    let owners = keys.each_ref().map(|key| key.verifying_key().to_bytes());
    let store = Store::open(&folder.0, net, None, DEFAULT_DISK)?;
    let mut parent = net.genesis();
    const EMISSION: u64 = 5_000_000_000;
    const FEE: u64 = 1000;
    let mut model = BTreeMap::<Outpoint, (usize, u64, Option<u32>)>::new();
    let mut entropy = 616_841u64;
    for height in 1u32..=48 {
        entropy = entropy
            .wrapping_mul(2862933555777941757)
            .wrapping_add(3037000493);
        let reward_owner = (entropy >> 63) as usize;
        let usable = model
            .iter()
            .filter(|&(_, &(_, amount, mint))| {
                amount >= 10_000 && mint.is_none_or(|mint| height >= mint + 3)
            })
            .collect::<Vec<_>>();
        let payment = usable
            .get((entropy as usize) % usable.len().max(1))
            .map(
                |&(&point, &(sender, value, _))| -> RunResult<ModelPayment> {
                    let recipient = 1 - sender;
                    let amount = 1000 + ((entropy >> 8) % (value / 2));
                    let change = value - amount - FEE;
                    let outs = [
                        Output {
                            owner: owners[recipient],
                            amount,
                        },
                        Output {
                            owner: owners[sender],
                            amount: change,
                        },
                    ];
                    let raw = encode_tx(
                        net.id,
                        0,
                        0,
                        0,
                        &[Input {
                            point,
                            owner: owners[sender],
                            signature: [0; 64],
                        }],
                        &outs,
                    )?;
                    let signed = wallet::sign(&raw, net, &keys[sender])?;
                    Ok((point, signed, [(recipient, amount), (sender, change)]))
                },
            )
            .transpose()?;
        let reward = EMISSION + if payment.is_some() { FEE } else { 0 };
        let coinbase = encode_tx(
            net.id,
            1,
            height,
            0,
            &[],
            &[Output {
                owner: owners[reward_owner],
                amount: reward,
            }],
        )?;
        let mut txs = vec![coinbase.as_slice()];
        if let Some((_, signed, _)) = &payment {
            txs.push(signed);
        }
        let mut header = Header {
            version: 1,
            network: net.id,
            height,
            parent: block_id(&parent),
            time: GENESIS_TIME + 10 * u64::from(height),
            merkle: merkle(&txs.iter().map(|raw| tx_id(raw)).collect::<Vec<_>>()),
            target: asert(net, parent.height, parent.time),
            nonce: 0,
        };
        header.nonce = scan(&header, 5000)?.solution.ok_or("model-nonce")?.0;
        let raw = encode_block(&header, &txs)?;
        let decoded = Block::decode(&raw)?;
        assert_eq!(
            encode_block(
                &decoded.header,
                &decoded.txs.iter().map(|tx| tx.raw).collect::<Vec<_>>()
            )?,
            raw
        );
        assert!(store.add(&raw, GENESIS_TIME + 1000)?.selected);
        model.insert(
            Outpoint {
                id: tx_id(&coinbase),
                index: 0,
            },
            (reward_owner, reward, Some(height)),
        );
        if let Some((spent, signed, outputs)) = payment {
            assert!(model.remove(&spent).is_some());
            assert!(store.validate_pending(&Tx::decode(&signed)?).is_err());
            let id = tx_id(&signed);
            for (index, (owner, value)) in outputs.into_iter().enumerate() {
                model.insert(
                    Outpoint {
                        id,
                        index: index as u32,
                    },
                    (owner, value, None),
                );
            }
        }
        assert_eq!(
            model.values().map(|(_, amount, _)| *amount).sum::<u64>(),
            EMISSION * u64::from(height)
        );
        for (index, owner) in owners.iter().enumerate() {
            let expected = model
                .iter()
                .filter(|(_, (owner, _, _))| *owner == index)
                .map(|(point, (_, amount, _))| (*point, *amount))
                .collect::<BTreeMap<_, _>>();
            let observed = store
                .owner_coins(*owner, 0, 256)?
                .into_iter()
                .map(|(point, coin)| (point, coin.output.amount))
                .collect::<BTreeMap<_, _>>();
            assert_eq!(expected, observed, "height {height}, owner {index}");
        }
        parent = header;
    }
    Ok(())
}
