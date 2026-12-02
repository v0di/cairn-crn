use std::collections::{BTreeMap, BTreeSet};

use num_bigint::BigUint;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    Result,
    codec::{Block, Header, Id, Outpoint, Output, Tx},
    consensus::{
        MAX_MONEY, Network, block_id, canonical_point, check_header, hash, merkle, subsidy, tx_id,
        verify_signature, work,
    },
    require,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coin {
    pub output: Output,
    pub height: u32,
    pub coinbase: bool,
}

#[derive(Default)]
struct State {
    coins: BTreeMap<Outpoint, Coin>,
    ids: BTreeSet<Id>,
}

pub(crate) struct Change {
    pub(crate) point: Outpoint,
    pub(crate) before: Option<Coin>,
    pub(crate) after: Option<Coin>,
}

#[derive(Default)]
pub(crate) struct Delta {
    pub(crate) changes: Vec<Change>,
    pub(crate) ids: BTreeSet<Id>,
    pub(crate) activity: Vec<Activity>,
}

pub(crate) struct Activity {
    pub(crate) owner: Id,
    pub(crate) id: Id,
    pub(crate) position: u16,
    pub(crate) credit: u64,
    pub(crate) debit: u64,
}

pub(crate) trait Snapshot {
    fn coin(&self, point: &Outpoint) -> Result<Option<Coin>>;
    fn contains_tx(&self, id: &Id) -> Result<bool>;
}

impl Snapshot for State {
    fn coin(&self, point: &Outpoint) -> Result<Option<Coin>> {
        Ok(self.coins.get(point).copied())
    }
    fn contains_tx(&self, id: &Id) -> Result<bool> {
        Ok(self.ids.contains(id))
    }
}

impl State {
    fn apply(&mut self, delta: &Delta, forward: bool) {
        for change in &delta.changes {
            if let Some(coin) = if forward { change.after } else { change.before } {
                self.coins.insert(change.point, coin);
            } else {
                self.coins.remove(&change.point);
            }
        }
        for id in &delta.ids {
            if forward {
                self.ids.insert(*id);
            } else {
                self.ids.remove(id);
            }
        }
    }
}

struct View<'a> {
    base: &'a dyn Snapshot,
    coins: BTreeMap<Outpoint, Option<Coin>>,
    ids: BTreeSet<Id>,
}

impl View<'_> {
    fn coin(&self, point: &Outpoint) -> Result<Option<Coin>> {
        match self.coins.get(point) {
            Some(coin) => Ok(*coin),
            None => self.base.coin(point),
        }
    }

    fn delta(self, activity: Vec<Activity>) -> Result<Delta> {
        let mut changes = Vec::new();
        for (point, after) in self.coins {
            let before = self.base.coin(&point)?;
            if before != after {
                changes.push(Change {
                    point,
                    before,
                    after,
                });
            }
        }
        Ok(Delta {
            changes,
            ids: self.ids,
            activity,
        })
    }
}

fn bounded_add(total: u64, amount: u64, reason: &'static str) -> Result<u64> {
    total
        .checked_add(amount)
        .filter(|sum| *sum <= MAX_MONEY)
        .ok_or(reason)
}

fn check_tx(
    view: &View<'_>,
    net: Network,
    tx: &Tx<'_>,
    height: u32,
    coinbase: bool,
    mut spent: impl FnMut(Coin),
) -> Result<u64> {
    require(
        tx.network == net.id && tx.kind == u8::from(coinbase),
        "tx-identity",
    )?;
    require(!tx.outputs.is_empty(), "outputs")?;
    let mut output_amount = 0;
    for output in &tx.outputs {
        require(
            (output.amount > 0 || coinbase)
                && output.amount <= MAX_MONEY
                && canonical_point(&output.owner),
            "output",
        )?;
        output_amount = bounded_add(output_amount, output.amount, "output-overflow")?;
    }
    if coinbase {
        require(
            tx.height == height && tx.inputs.is_empty() && tx.outputs.len() == 1,
            "coinbase",
        )?;
        return Ok(0);
    }
    require(
        tx.height == 0 && tx.extra == 0 && !tx.inputs.is_empty(),
        "inputs",
    )?;
    let unsigned = tx.unsigned();
    let mut seen = BTreeSet::new();
    let mut input_amount = 0;
    for (index, input) in tx.inputs.iter().enumerate() {
        require(seen.insert(input.point), "duplicate-input")?;
        let coin = view.coin(&input.point)?.ok_or("missing-input")?;
        require(
            !coin.coinbase
                || height
                    .checked_sub(coin.height)
                    .is_some_and(|age| age >= net.maturity),
            "immature",
        )?;
        let message = hash(b"signature", &[&unsigned, &(index as u32).to_be_bytes()]);
        require(
            input.owner == coin.output.owner
                && verify_signature(&input.owner, &message, &input.signature),
            "signature",
        )?;
        input_amount = bounded_add(input_amount, coin.output.amount, "input-overflow")?;
        spent(coin);
    }
    input_amount.checked_sub(output_amount).ok_or("overspend")
}

pub(crate) fn validate_transaction(
    net: Network,
    tx: &Tx<'_>,
    height: u32,
    state: &dyn Snapshot,
    spent: impl FnMut(Coin),
) -> Result<u64> {
    require(!state.contains_tx(&tx_id(tx.raw))?, "duplicate-tx")?;
    check_tx(
        &View {
            base: state,
            coins: BTreeMap::new(),
            ids: BTreeSet::new(),
        },
        net,
        tx,
        height,
        false,
        spent,
    )
}

pub(crate) fn validate_body(
    net: Network,
    block: &Block<'_>,
    state: &dyn Snapshot,
) -> Result<Delta> {
    let ids: Vec<_> = block.txs.iter().map(|tx| tx_id(tx.raw)).collect();
    require(
        !ids.is_empty() && merkle(&ids) == block.header.merkle,
        "merkle-count",
    )?;
    let height = block.header.height;
    let mut view = View {
        base: state,
        coins: BTreeMap::new(),
        ids: BTreeSet::new(),
    };
    let mut fees = 0;
    let mut activity = Vec::new();
    for (i, (tx, id)) in block.txs.iter().zip(ids).enumerate() {
        require(
            !view.base.contains_tx(&id)? && view.ids.insert(id),
            "duplicate-tx",
        )?;
        let mut amounts = BTreeMap::<Id, (u64, u64)>::new();
        let fee = check_tx(&view, net, tx, height, i == 0, |coin| {
            amounts.entry(coin.output.owner).or_default().1 += coin.output.amount;
        })?;
        fees = bounded_add(fees, fee, "fees-overflow")?;
        for input in &tx.inputs {
            view.coins.insert(input.point, None);
        }
        for (index, output) in tx.outputs.iter().enumerate() {
            if output.amount > 0 {
                amounts.entry(output.owner).or_default().0 += output.amount;
                view.coins.insert(
                    Outpoint {
                        id,
                        index: index as u32,
                    },
                    Some(Coin {
                        output: *output,
                        height,
                        coinbase: i == 0,
                    }),
                );
            }
        }
        activity.extend(
            amounts
                .into_iter()
                .map(|(owner, (credit, debit))| Activity {
                    owner,
                    id,
                    position: i as u16,
                    credit,
                    debit,
                }),
        );
    }
    require(
        block.txs[0].outputs[0].amount <= subsidy(height) + fees,
        "reward",
    )?;
    view.delta(activity)
}

struct Entry {
    header: Header,
    work: BigUint,
    delta: Delta,
}

pub struct Ledger {
    net: Network,
    entries: BTreeMap<Id, Entry>,
    tip: Id,
    state_at: Id,
    state: State,
    encoded_bytes: usize,
}

impl Ledger {
    pub fn new(net: Network) -> Result<Self> {
        let header = net.genesis();
        let tip = block_id(&header);
        let cumulative = work(&header.target)?;
        let genesis = Entry {
            header,
            work: cumulative,
            delta: Delta::default(),
        };
        Ok(Self {
            net,
            entries: BTreeMap::from([(tip, genesis)]),
            tip,
            state_at: tip,
            state: State::default(),
            encoded_bytes: 124,
        })
    }

    fn move_to(&mut self, target: Id) {
        let mut from = self.state_at;
        let mut to = target;
        let mut connect = Vec::new();
        while from != to {
            let left = &self.entries[&from];
            let right = &self.entries[&to];
            if left.header.height >= right.header.height {
                self.state.apply(&left.delta, false);
                from = left.header.parent;
            } else {
                connect.push(to);
                to = right.header.parent;
            }
        }
        for id in connect.into_iter().rev() {
            self.state.apply(&self.entries[&id].delta, true);
        }
        self.state_at = target;
    }

    pub fn add(&mut self, raw: &[u8], clock: u64) -> Result<(Id, bool)> {
        let block = Block::decode(raw)?;
        let id = block_id(&block.header);
        if block.header.height == 0 {
            require(
                block.header == self.net.genesis() && block.txs.is_empty(),
                "genesis-corrupt",
            )?;
            return Ok((id, false));
        }
        if self.entries.contains_key(&id) {
            return Ok((id, false));
        }
        require(block.header.network == self.net.id, "block-identity")?;
        let parent = block.header.parent;
        let mut ancestors = Vec::with_capacity(11);
        let mut next = parent;
        while ancestors.len() < 11 {
            let found = self.entries.get(&next).ok_or("orphan")?;
            ancestors.push(&found.header);
            if found.header.height == 0 {
                break;
            }
            next = found.header.parent;
        }
        ancestors.reverse();
        check_header(self.net, &block.header, &ancestors, clock)?;
        let cumulative = &self.entries[&parent].work + work(&block.header.target)?;
        let selected = cumulative > self.entries[&self.tip].work;
        self.move_to(parent);
        let checked = validate_body(self.net, &block, &self.state).and_then(|delta| {
            require(
                self.entries.len() < 10_000 && self.encoded_bytes + raw.len() <= 256 * 1024 * 1024,
                "local-capacity",
            )?;
            let mut count = self.state.coins.len();
            for change in &delta.changes {
                count += usize::from(change.after.is_some());
                count -= usize::from(change.before.is_some());
            }
            require(
                count <= 100_000 && self.state.ids.len() + delta.ids.len() <= 200_000,
                "local-state-capacity",
            )?;
            Ok(delta)
        });
        match checked {
            Ok(delta) => {
                if selected {
                    self.state.apply(&delta, true);
                    self.tip = id;
                    self.state_at = id;
                } else {
                    self.move_to(self.tip);
                }
                self.entries.insert(
                    id,
                    Entry {
                        header: block.header,
                        work: cumulative,
                        delta,
                    },
                );
                self.encoded_bytes += raw.len();
                Ok((id, selected))
            }
            Err(error) => {
                self.move_to(self.tip);
                Err(error)
            }
        }
    }

    pub fn report(&self) -> Value {
        let entry = &self.entries[&self.tip];
        let mut supply = 0u128;
        let mut rows = Vec::with_capacity(self.state.coins.len());
        for (point, coin) in &self.state.coins {
            supply += u128::from(coin.output.amount);
            rows.push(format!(
                "{}:{}|{}|{}|{}|{}\n",
                hex::encode(point.id),
                point.index,
                hex::encode(coin.output.owner),
                coin.output.amount,
                coin.height,
                u8::from(coin.coinbase)
            ));
        }
        rows.sort_unstable();
        let mut fingerprint = Sha256::new();
        for row in rows {
            fingerprint.update(row.as_bytes());
        }
        json!({
            "network": self.net.id,
            "height": entry.header.height,
            "tip": hex::encode(self.tip),
            "work": entry.work.to_string(),
            "blocks": self.entries.len(),
            "transactions": self.state.ids.len(),
            "utxos": self.state.coins.len(),
            "supply": supply.to_string(),
            "utxoDigest": hex::encode(fingerprint.finalize())
        })
    }

    pub fn use_incumbent(&mut self, id: Id) -> Result<()> {
        let entry = self.entries.get(&id).ok_or("incumbent-missing")?;
        require(entry.work == self.entries[&self.tip].work, "incumbent-work")?;
        self.move_to(id);
        self.tip = id;
        Ok(())
    }

    pub fn height(&self) -> u32 {
        self.entries[&self.tip].header.height
    }

    pub fn contains(&self, id: &Id) -> bool {
        self.entries.contains_key(id)
    }

    pub fn locator(&self, cursor: Option<Id>) -> Vec<Id> {
        let mut locator = Vec::with_capacity(64);
        if let Some(id) = cursor.filter(|id| *id != self.tip) {
            locator.push(id);
        }
        let mut id = self.tip;
        let mut step = 1;
        while locator.len() < 63 && self.entries[&id].header.height > 0 {
            locator.push(id);
            for _ in 0..step {
                let header = &self.entries[&id].header;
                if header.height == 0 {
                    break;
                }
                id = header.parent;
            }
            if locator.len() > 10 {
                step *= 2;
            }
        }
        let genesis = block_id(&self.net.genesis());
        if !locator.contains(&genesis) {
            locator.push(genesis);
        }
        locator
    }
}

#[cfg(test)]
mod issuance_tests {
    use super::*;
    use crate::{
        codec::{Input, encode_block, encode_tx},
        wallet,
    };
    use ed25519_dalek::SigningKey;

    #[test]
    fn the_last_subsidy_and_fees_are_bounded_and_reversible() {
        let net = Network::named("regtest").unwrap();
        let key = SigningKey::from_bytes(&[3; 32]);
        let owner = key.verifying_key().to_bytes();
        let funding = Outpoint {
            id: [4; 32],
            index: 0,
        };
        let coin = Coin {
            output: Output {
                amount: 12_000,
                owner,
            },
            height: 1,
            coinbase: false,
        };
        let unsigned = encode_tx(
            net.id,
            0,
            0,
            0,
            &[Input {
                point: funding,
                owner,
                signature: [0; 64],
            }],
            &[Output {
                amount: 10_000,
                owner,
            }],
        )
        .unwrap();
        let payment = wallet::sign(&unsigned, net, &key).unwrap();

        // Exercise the production body validator at the two boundary heights
        // without synthesizing millions of ancestors for a unit test.
        for (height, authorized) in [(12_640_736, 1), (12_640_737, 0)] {
            let mut state = State {
                coins: BTreeMap::from([(funding, coin)]),
                ids: BTreeSet::new(),
            };
            let body = |reward| {
                let coinbase = encode_tx(
                    net.id,
                    1,
                    height,
                    0,
                    &[],
                    &[Output {
                        amount: reward,
                        owner,
                    }],
                )
                .unwrap();
                let mut header = net.genesis();
                header.height = height;
                header.merkle = merkle(&[tx_id(&coinbase), tx_id(&payment)]);
                encode_block(&header, &[&coinbase, &payment]).unwrap()
            };
            let fees = coin.output.amount - 10_000;
            let invalid = body(authorized + fees + 1);
            assert!(matches!(
                validate_body(net, &Block::decode(&invalid).unwrap(), &state),
                Err("reward")
            ));
            for taken in [authorized + fees, authorized + fees - 1] {
                let valid = body(taken);
                let delta = validate_body(net, &Block::decode(&valid).unwrap(), &state).unwrap();
                state.apply(&delta, true);
                let total = state
                    .coins
                    .values()
                    .map(|coin| coin.output.amount)
                    .sum::<u64>();
                assert_eq!(total, 10_000 + taken);
                assert!(total <= coin.output.amount + authorized);
                state.apply(&delta, false);
                assert_eq!(state.coins, BTreeMap::from([(funding, coin)]));
                assert!(state.ids.is_empty());
            }
        }
        assert_eq!(bounded_add(MAX_MONEY - 1, 1, "overflow"), Ok(MAX_MONEY));
        assert_eq!(bounded_add(MAX_MONEY, 1, "overflow"), Err("overflow"));
        assert_eq!(bounded_add(u64::MAX, 1, "overflow"), Err("overflow"));
    }
}
