use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use num_bigint::BigUint;
use redb::{Database, ReadableDatabase, WriteTransaction, backends::InMemoryBackend};

use crate::{
    Digest, MAX_MONEY, Network, Reader, Result,
    chain_index::{self, ACTIVE, CONFIRMED, Changes, HEADERS, Movement, UNDO, View},
    pow::{self, HEADER_BYTES, Header, VerifiedHeader, Verifier},
    require,
    transaction::{Body, MAX_BYTES, Outpoint, Output, Transaction, add_amount, witness_root},
};

const MAX_TRANSACTIONS: usize = 1_024;
const MAX_SIGNATURES: usize = crate::transaction::MAX_ITEMS;

#[derive(Clone)]
pub struct Block {
    pub header: Header,
    transactions: Vec<Transaction>,
}

impl Block {
    pub fn genesis(network: Network) -> Self {
        Self {
            header: Header {
                network,
                height: 0,
                parent: [0; 64],
                witness_root: witness_root(&[]),
                time: network.genesis_time(),
                target: target_for(network, 0, network.genesis_time()),
                nonce: network.genesis_nonce(),
            },
            transactions: Vec::new(),
        }
    }

    pub fn transactions(&self) -> &[Transaction] {
        &self.transactions
    }

    pub fn verify_commitment(&self) -> Result<()> {
        require(
            self.header.witness_root == witness_root(&self.transactions),
            "witness-root",
        )
    }

    pub fn assemble(mut header: Header, transactions: Vec<Transaction>) -> Result<Self> {
        check_limits(&transactions)?;
        header.witness_root = witness_root(&transactions);
        Ok(Self {
            header,
            transactions,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.encoded_len());
        bytes.extend_from_slice(&self.header.encode());
        bytes.extend_from_slice(&(self.transactions.len() as u32).to_be_bytes());
        for tx in &self.transactions {
            bytes.extend_from_slice(&(tx.encoded_len() as u32).to_be_bytes());
            bytes.extend_from_slice(&tx.encode());
        }
        bytes
    }

    pub(crate) fn encoded_len(&self) -> usize {
        HEADER_BYTES
            + 4
            + self
                .transactions
                .iter()
                .map(|tx| 4 + tx.encoded_len())
                .sum::<usize>()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= MAX_BYTES, "block-size")?;
        let mut bytes = Reader(bytes);
        let header = Header::decode(bytes.take(HEADER_BYTES)?)?;
        let count = u32::from_be_bytes(bytes.fixed()?) as usize;
        require(count <= MAX_TRANSACTIONS, "block-transaction-count")?;
        let mut transactions = Vec::with_capacity(count);
        let mut signatures = 0;
        for _ in 0..count {
            let length = u32::from_be_bytes(bytes.fixed()?) as usize;
            let tx = Transaction::decode(bytes.take(length)?)?;
            signatures += tx.body().inputs.len();
            require(signatures <= MAX_SIGNATURES, "block-signature-count")?;
            transactions.push(tx);
        }
        bytes.end()?;
        Ok(Self {
            header,
            transactions,
        })
    }
}

fn check_limits(transactions: &[Transaction]) -> Result<()> {
    require(
        transactions.len() <= MAX_TRANSACTIONS,
        "block-transaction-count",
    )?;
    let size = HEADER_BYTES
        + 4
        + transactions
            .iter()
            .map(|tx| 4 + tx.encoded_len())
            .sum::<usize>();
    require(size <= MAX_BYTES, "block-size")?;
    require(
        transactions
            .iter()
            .map(|tx| tx.body().inputs.len())
            .sum::<usize>()
            <= MAX_SIGNATURES,
        "block-signature-count",
    )
}

pub fn subsidy(height: u32) -> u64 {
    const EPOCH: u32 = 370_000;
    let Some(index) = height.checked_sub(1) else {
        return 0;
    };
    let epoch = index / EPOCH;
    if epoch >= 33 {
        return u64::from(u64::from(index - EPOCH * 33) < MAX_MONEY >> 33);
    }
    let remaining = MAX_MONEY >> epoch;
    let budget = remaining - (remaining >> 1);
    let interval = u64::from(EPOCH);
    budget / interval + u64::from(u64::from(index % EPOCH) < budget % interval)
}

pub(crate) fn check_header_time(time: u64, ancestry: &mut [u64], clock: u64) -> Result<()> {
    ancestry.sort_unstable();
    require(
        time > ancestry[ancestry.len() / 2] && time <= i64::MAX as u64,
        "timestamp",
    )?;
    require(time <= clock.saturating_add(120), "future-block")
}

pub fn target_for(network: Network, parent_height: u32, parent_time: u64) -> Digest {
    let offset = i128::from(parent_time)
        - i128::from(network.genesis_time())
        - i128::from(network.block_seconds()) * i128::from(parent_height);
    let exponent = offset * 65_536 / i128::from(network.half_life());
    let shift = exponent >> 16;
    let initial = (BigUint::from(1u8) << network.initial_bits()) - 1u8;
    let limit = (BigUint::from(1u8) << network.limit_bits()) - 1u8;
    let value = if shift > 512 {
        limit.clone()
    } else if shift < -512 {
        BigUint::from(1u8)
    } else {
        let fraction = exponent - (shift << 16);
        let factor = 65_536
            + ((195_766_423_245_049 * fraction
                + 971_821_376 * fraction * fraction
                + 5_127 * fraction * fraction * fraction
                + (1 << 47))
                >> 48);
        let scaled = initial * factor as u32;
        let scaled = if shift < 0 {
            scaled >> (-shift as usize)
        } else {
            scaled << (shift as usize)
        };
        (scaled >> 16usize).max(BigUint::from(1u8)).min(limit)
    };
    let bytes = value.to_bytes_be();
    let mut target = [0; 64];
    target[64 - bytes.len()..].copy_from_slice(&bytes);
    target
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coin {
    pub output: Output,
    pub height: u32,
    pub coinbase: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activity {
    pub id: Digest,
    pub net: i64,
    pub height: u32,
    pub timestamp: u64,
    pub coinbase: bool,
}

struct Entry {
    header: Header,
    work: BigUint,
    changes: Changes,
    transactions: Vec<Digest>,
    movements: Vec<Movement>,
}

pub(crate) struct PreparedBlock {
    entry: Entry,
    id: Digest,
    selection: Option<Selection>,
}

struct Selection {
    coins: Changes,
    detach: Vec<(u32, Digest)>,
    attach: Vec<(u32, Digest)>,
}

impl PreparedBlock {
    pub(crate) fn next_tip(&self, previous_tip: Digest) -> Digest {
        if self.selection.is_some() {
            self.id
        } else {
            previous_tip
        }
    }
}

pub struct Chain {
    network: Network,
    db: Arc<Database>,
    tip: Header,
    work: BigUint,
    verifier: Option<Verifier>,
}

impl Chain {
    pub fn new(network: Network) -> Result<Self> {
        let db = Database::builder()
            .set_cache_size(8 * 1024 * 1024)
            .create_with_backend(InMemoryBackend::new())
            .map_err(|_| "index-create")?;
        let db = Arc::new(db);
        let write = db.begin_write().map_err(|_| "index-write")?;
        let chain = Self::initialise(network, Arc::clone(&db), &write)?;
        write.commit().map_err(|_| "index-commit")?;
        Ok(chain)
    }

    pub(crate) fn initialise(
        network: Network,
        db: Arc<Database>,
        write: &WriteTransaction,
    ) -> Result<Self> {
        let genesis = Block::genesis(network);
        let mut verifier = Verifier::new()?;
        verifier.verify(&genesis.header)?;
        let work = pow::work(&genesis.header.target)?;
        chain_index::initialise(write, &genesis.header, &work)?;
        Ok(Self {
            network,
            db,
            tip: genesis.header,
            work,
            verifier: Some(verifier),
        })
    }

    pub(crate) fn open(network: Network, db: Arc<Database>, tip_id: Digest) -> Result<Self> {
        let view = View::open(&db.begin_read().map_err(|_| "index-read")?)?;
        let genesis = Block::genesis(network);
        let genesis_id = genesis.header.id();
        let (tip, work) = view.header(&tip_id)?.ok_or("index-tip-missing")?;
        require(
            tip.network == network && view.active_id(tip.height)? == Some(tip_id),
            "index-tip",
        )?;
        require(
            view.active_id(0)? == Some(genesis_id) && view.header(&genesis_id)?.is_some(),
            "index-genesis",
        )?;
        Ok(Self {
            network,
            db,
            tip,
            work,
            verifier: Some(Verifier::new()?),
        })
    }

    fn view(&self) -> Result<View> {
        View::open(&self.db.begin_read().map_err(|_| "index-read")?)
    }

    pub fn tip(&self) -> &Header {
        &self.tip
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn knows(&self, id: &Digest) -> Result<bool> {
        Ok(self.view()?.header(id)?.is_some())
    }

    pub fn confirmed_height(&self, transaction: &Digest) -> Result<Option<u32>> {
        self.view()?.confirmed(transaction)
    }

    pub fn active_id(&self, height: u32) -> Result<Option<Digest>> {
        self.view()?.active_id(height)
    }

    pub(crate) fn active_headers(&self, after: &[Digest], count: u32) -> Result<Vec<Header>> {
        let view = self.view()?;
        let mut common = None;
        for id in after {
            if let Some((header, _)) = view.header(id)?
                && view.active_id(header.height)? == Some(*id)
            {
                common = Some(header.height);
                break;
            }
        }
        let common = common.ok_or("sync-genesis-mismatch")?;
        let mut headers = Vec::new();
        for height in (1..=count).filter_map(|offset| common.checked_add(offset)) {
            if height > self.tip.height {
                break;
            }
            let id = view.active_id(height)?.ok_or("active-height-missing")?;
            headers.push(view.header(&id)?.ok_or("index-header-missing")?.0);
        }
        Ok(headers)
    }

    pub(crate) fn wallet_history(
        &self,
        owner: &Digest,
        cursor: Option<(u32, Digest)>,
        limit: usize,
    ) -> Result<Vec<Activity>> {
        self.view()?.history(owner, cursor, limit)
    }

    pub(crate) fn pending_movements(&self, transaction: &Transaction) -> Result<Vec<Movement>> {
        movements(
            &self.view()?,
            &Changes::new(),
            std::slice::from_ref(transaction),
        )
    }

    pub(crate) fn active_position(&self, id: &Digest) -> Result<Option<u32>> {
        let view = self.view()?;
        let Some((header, _)) = view.header(id)? else {
            return Ok(None);
        };
        Ok((view.active_id(header.height)? == Some(*id)).then_some(header.height))
    }

    pub(crate) fn detached_blocks(&self, mut old_tip: Digest) -> Result<Vec<Digest>> {
        let view = self.view()?;
        let mut blocks = Vec::new();
        loop {
            let (header, _) = view.header(&old_tip)?.ok_or("index-header-missing")?;
            if view.active_id(header.height)? == Some(old_tip) {
                break;
            }
            require(header.height > 0, "index-genesis")?;
            blocks.push(old_tip);
            old_tip = header.parent;
        }
        blocks.reverse();
        Ok(blocks)
    }

    pub fn validate_pending(&self, tx: &Transaction) -> Result<u64> {
        let height = self.tip().height.checked_add(1).ok_or("height-range")?;
        evaluate_transactions(
            self.network,
            std::slice::from_ref(tx),
            height,
            &self.view()?,
            &Changes::new(),
            &mut Changes::new(),
        )
    }

    pub(crate) fn pending_inputs_available(&self, tx: &Transaction) -> Result<bool> {
        let height = self.tip.height.checked_add(1).ok_or("height-range")?;
        if tx.body().network != self.network {
            return Ok(false);
        }
        let view = self.view()?;
        for point in &tx.body().inputs {
            if !view
                .coin(point)?
                .is_some_and(|coin| mature(self.network, coin, height))
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn chainwork(&self) -> &BigUint {
        &self.work
    }

    pub fn unspent(&self, point: &Outpoint) -> Result<Option<Coin>> {
        self.view()?.coin(point)
    }

    pub fn balance(&self, owner: &Digest) -> Result<(u64, u64)> {
        let next = self.tip().height.checked_add(1).ok_or("height-range")?;
        let (mut spendable, mut immature) = (0, 0);
        self.view()?.visit_owner(owner, |_, coin| {
            let target = if mature(self.network, coin, next) {
                &mut spendable
            } else {
                &mut immature
            };
            *target = add_amount(*target, coin.output.amount)?;
            Ok(())
        })?;
        Ok((spendable, immature))
    }

    pub fn spendable(&self, owner: &Digest) -> Result<std::vec::IntoIter<(Outpoint, Coin)>> {
        Ok(self.select_coins(owner, |_| true)?.into_iter())
    }

    pub(crate) fn select_coins(
        &self,
        owner: &Digest,
        mut available: impl FnMut(&Outpoint) -> bool,
    ) -> Result<Vec<(Outpoint, Coin)>> {
        let next = self.tip().height.checked_add(1).ok_or("height-range")?;
        chain_index::largest(
            &self.view()?,
            owner,
            crate::transaction::MAX_ITEMS,
            |point, coin| mature(self.network, coin, next) && available(&point),
        )
    }

    pub fn template(
        &self,
        parent: &Digest,
        time: u64,
        extra: u64,
        owner: Digest,
        transactions: Vec<Transaction>,
    ) -> Result<Block> {
        let view = self.view()?;
        let (previous, _) = view.header(parent)?.ok_or("unknown-parent")?;
        let height = previous.height.checked_add(1).ok_or("height-range")?;
        require(
            transactions.len() < MAX_TRANSACTIONS,
            "block-transaction-count",
        )?;
        check_limits(&transactions)?;
        let parent_state = self.overlay(&view, *parent)?.coins;
        let mut temporary = Changes::new();
        let fees = evaluate_transactions(
            self.network,
            &transactions,
            height,
            &view,
            &parent_state,
            &mut temporary,
        )?;
        let coinbase = Transaction::authorize(
            Body {
                network: self.network,
                height,
                extra,
                inputs: Vec::new(),
                outputs: vec![Output {
                    amount: add_amount(subsidy(height), fees)?,
                    owner,
                }],
            },
            &[],
        )?;
        let mut body = Vec::with_capacity(1 + transactions.len());
        body.push(coinbase);
        body.extend(transactions);
        Block::assemble(
            Header {
                network: self.network,
                height,
                parent: *parent,
                witness_root: [0; 64],
                time,
                target: target_for(self.network, previous.height, previous.time),
                nonce: 0,
            },
            body,
        )
    }

    pub fn accept(&mut self, block: Block, clock: u64) -> Result<bool> {
        let prepared = self.prepare(block, clock)?;
        let write = self.db.begin_write().map_err(|_| "index-write")?;
        self.write_prepared(&write, &prepared)?;
        write.commit().map_err(|_| "index-commit")?;
        Ok(self.update_tip(prepared))
    }

    pub(crate) fn take_verifier(&mut self) -> Result<Verifier> {
        self.verifier.take().ok_or("verifier-unavailable")
    }

    pub(crate) fn check_candidate(&self, block: &Block, clock: u64) -> Result<()> {
        require(block.header.network == self.network, "block-network")?;
        let id = block.header.id();
        let view = self.view()?;
        require(view.header(&id)?.is_none(), "known-block")?;
        check_limits(&block.transactions)?;
        let (previous, _) = view.header(&block.header.parent)?.ok_or("unknown-parent")?;
        let height = block.header.height;
        require(
            previous.height.checked_add(1) == Some(height),
            "block-height",
        )?;
        require(
            block.header.target == target_for(self.network, previous.height, previous.time),
            "difficulty",
        )?;
        self.check_time(&view, &block.header, clock)?;
        let Some(coinbase) = block.transactions.first() else {
            return Err("missing-coinbase");
        };
        require(
            coinbase.body().is_coinbase()
                && coinbase.body().height == height
                && coinbase.body().network == self.network,
            "coinbase-shape",
        )?;
        block.verify_commitment()
    }

    pub(crate) fn prepare(&mut self, block: Block, clock: u64) -> Result<PreparedBlock> {
        self.check_candidate(&block, clock)?;
        self.verifier
            .as_mut()
            .ok_or("verifier-unavailable")?
            .verify(&block.header)?;
        self.prepare_transaction_state(block)
    }

    pub(crate) fn prepare_proven(
        &self,
        block: Block,
        clock: u64,
        proof: VerifiedHeader,
    ) -> Result<PreparedBlock> {
        require(proof.matches(&block.header), "proof-header-mismatch")?;
        self.check_candidate(&block, clock)?;
        self.prepare_transaction_state(block)
    }

    fn prepare_transaction_state(&self, block: Block) -> Result<PreparedBlock> {
        let id = block.header.id();
        let height = block.header.height;
        let (coinbase, transactions) =
            block.transactions.split_first().ok_or("missing-coinbase")?;
        let view = self.view()?;
        let (_, previous_work) = view.header(&block.header.parent)?.ok_or("unknown-parent")?;
        let mut parent_state = self.overlay(&view, block.header.parent)?;
        let mut changes = Changes::new();
        let fees = evaluate_transactions(
            self.network,
            transactions,
            height,
            &view,
            &parent_state.coins,
            &mut changes,
        )?;
        require(
            coinbase.body().total_output()? <= add_amount(subsidy(height), fees)?,
            "coinbase-reward",
        )?;
        add_outputs(coinbase, height, &view, &parent_state.coins, &mut changes)?;
        let movements = movements(&view, &parent_state.coins, &block.transactions)?;
        let work = previous_work + pow::work(&block.header.target)?;
        let selection = if work > self.work {
            merge(&view, &mut parent_state.coins, &changes, false)?;
            Some(parent_state)
        } else {
            None
        };
        Ok(PreparedBlock {
            entry: Entry {
                header: block.header,
                work,
                changes,
                transactions: block.transactions.iter().map(Transaction::id).collect(),
                movements,
            },
            id,
            selection,
        })
    }

    pub(crate) fn write_prepared(
        &self,
        write: &WriteTransaction,
        prepared: &PreparedBlock,
    ) -> Result<()> {
        let entry = &prepared.entry;
        write
            .open_table(HEADERS)
            .map_err(|_| "index-write")?
            .insert(
                prepared.id,
                chain_index::header_bytes(&entry.header, &entry.work)?,
            )
            .map_err(|_| "index-write")?;
        let undo = chain_index::encode_undo(&entry.changes, &entry.transactions, &entry.movements);
        write
            .open_table(UNDO)
            .map_err(|_| "index-write")?
            .insert(prepared.id, undo.as_slice())
            .map_err(|_| "index-write")?;
        let Some(selection) = &prepared.selection else {
            return Ok(());
        };
        chain_index::update_coins(write, &selection.coins)?;
        let view = self.view()?;
        let mut active = write.open_table(ACTIVE).map_err(|_| "index-write")?;
        let mut confirmed = write.open_table(CONFIRMED).map_err(|_| "index-write")?;
        for (height, id) in &selection.detach {
            active.remove(height).map_err(|_| "index-write")?;
            let undo = view.undo(id)?;
            for tx in undo.transactions {
                confirmed.remove(tx).map_err(|_| "index-write")?;
            }
            chain_index::update_history(write, *height, 0, &undo.movements, true)?;
        }
        for (height, id) in &selection.attach {
            active.insert(height, id).map_err(|_| "index-write")?;
            let undo = view.undo(id)?;
            for tx in undo.transactions {
                confirmed.insert(tx, height).map_err(|_| "index-write")?;
            }
            let (header, _) = view.header(id)?.ok_or("index-header-missing")?;
            chain_index::update_history(write, *height, header.time, &undo.movements, false)?;
        }
        active
            .insert(entry.header.height, prepared.id)
            .map_err(|_| "index-write")?;
        for tx in &entry.transactions {
            confirmed
                .insert(tx, entry.header.height)
                .map_err(|_| "index-write")?;
        }
        chain_index::update_history(
            write,
            entry.header.height,
            entry.header.time,
            &entry.movements,
            false,
        )?;
        Ok(())
    }

    pub(crate) fn update_tip(&mut self, prepared: PreparedBlock) -> bool {
        if prepared.selection.is_none() {
            return false;
        }
        self.tip = prepared.entry.header;
        self.work = prepared.entry.work;
        true
    }

    fn check_time(&self, view: &View, header: &Header, clock: u64) -> Result<()> {
        let mut times = Vec::with_capacity(11);
        let mut parent = header.parent;
        for _ in 0..11 {
            let (previous, _) = view.header(&parent)?.ok_or("index-header-missing")?;
            times.push(previous.time);
            if previous.height == 0 {
                break;
            }
            parent = previous.parent;
        }
        check_header_time(header.time, &mut times, clock)
    }

    fn overlay(&self, view: &View, parent: Digest) -> Result<Selection> {
        let mut selection = Selection {
            coins: Changes::new(),
            detach: Vec::new(),
            attach: Vec::new(),
        };
        let mut undo = self.tip.id();
        let mut apply = parent;
        while undo != apply {
            let (a, _) = view.header(&undo)?.ok_or("index-header-missing")?;
            let (b, _) = view.header(&apply)?.ok_or("index-header-missing")?;
            if a.height >= b.height {
                require(a.height > 0, "index-genesis")?;
                selection.detach.push((a.height, undo));
                merge(view, &mut selection.coins, &view.undo(&undo)?.changes, true)?;
                undo = a.parent;
            } else {
                selection.attach.push((b.height, apply));
                apply = b.parent;
            }
        }
        selection.attach.reverse();
        for (_, id) in &selection.attach {
            merge(view, &mut selection.coins, &view.undo(id)?.changes, false)?;
        }
        Ok(selection)
    }
}

fn movements(view: &View, parent: &Changes, transactions: &[Transaction]) -> Result<Vec<Movement>> {
    let mut produced: BTreeMap<Outpoint, Output> = BTreeMap::new();
    let mut result = Vec::new();
    for transaction in transactions {
        let id = transaction.id();
        let body = transaction.body();
        let mut deltas: BTreeMap<Digest, i64> = BTreeMap::new();
        for point in &body.inputs {
            let output = match produced.get(point) {
                Some(output) => *output,
                None => {
                    lookup(view, parent, &Changes::new(), point)?
                        .ok_or("index-movement-input")?
                        .output
                }
            };
            *deltas.entry(output.owner).or_default() -= output.amount as i64;
        }
        for (index, output) in body
            .outputs
            .iter()
            .enumerate()
            .filter(|(_, output)| output.amount > 0)
        {
            *deltas.entry(output.owner).or_default() += output.amount as i64;
            produced.insert(
                Outpoint {
                    txid: id,
                    index: index as u32,
                },
                *output,
            );
        }
        result.extend(
            deltas
                .into_iter()
                .filter(|(_, delta)| *delta != 0)
                .map(|(owner, net)| (owner, id, net, body.is_coinbase())),
        );
    }
    Ok(result)
}

fn merge(coins: &View, overlay: &mut Changes, delta: &Changes, reverse: bool) -> Result<()> {
    for (point, (before, after)) in delta {
        let (before, after) = if reverse {
            (after, before)
        } else {
            (before, after)
        };
        let original = coins.coin(point)?;
        let entry = overlay.entry(*point).or_insert((original, original));
        require(entry.1 == *before, "inconsistent-undo")?;
        entry.1 = *after;
        if entry.0 == entry.1 {
            overlay.remove(point);
        }
    }
    Ok(())
}

fn lookup(
    coins: &View,
    parent: &Changes,
    changes: &Changes,
    point: &Outpoint,
) -> Result<Option<Coin>> {
    match changes.get(point).or_else(|| parent.get(point)) {
        Some(change) => Ok(change.1),
        None => coins.coin(point),
    }
}

fn mature(network: Network, coin: Coin, spending_height: u32) -> bool {
    !coin.coinbase
        || spending_height
            .checked_sub(coin.height)
            .is_some_and(|age| age >= network.maturity())
}

fn evaluate_transactions(
    network: Network,
    transactions: &[Transaction],
    height: u32,
    coins: &View,
    parent: &Changes,
    changes: &mut Changes,
) -> Result<u64> {
    let mut fees = 0;
    let mut seen = BTreeSet::new();
    for tx in transactions {
        let body = tx.body();
        require(body.network == network, "transaction-network")?;
        require(!body.is_coinbase(), "unexpected-coinbase")?;
        require(seen.insert(tx.id()), "duplicate-transaction")?;
        let mut owners = Vec::with_capacity(body.inputs.len());
        let mut total = 0;
        for point in &body.inputs {
            let coin = lookup(coins, parent, changes, point)?.ok_or("missing-input")?;
            require(mature(network, coin, height), "immature-coinbase")?;
            total = add_amount(total, coin.output.amount)?;
            owners.push(coin.output.owner);
            changes.entry(*point).or_insert((Some(coin), Some(coin))).1 = None;
        }
        let fee = total.checked_sub(body.total_output()?).ok_or("overspend")?;
        fees = add_amount(fees, fee)?;
        tx.verify(&owners)?;
        add_outputs(tx, height, coins, parent, changes)?;
    }
    Ok(fees)
}

fn add_outputs(
    tx: &Transaction,
    height: u32,
    coins: &View,
    parent: &Changes,
    changes: &mut Changes,
) -> Result<()> {
    let txid = tx.id();
    for (index, output) in tx.body().outputs.iter().enumerate() {
        if output.amount == 0 {
            continue;
        }
        let point = Outpoint {
            txid,
            index: index as u32,
        };
        require(
            !changes.contains_key(&point) && lookup(coins, parent, changes, &point)?.is_none(),
            "duplicate-outpoint",
        )?;
        changes.insert(
            point,
            (
                None,
                Some(Coin {
                    output: *output,
                    height,
                    coinbase: tx.body().is_coinbase(),
                }),
            ),
        );
    }
    Ok(())
}
