use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    RunResult,
    codec::{
        HEADER_BYTES, Header, Id, MAX_BLOCK, MAX_TX, Outpoint, Output, Tx, encode_block, encode_tx,
    },
    consensus::{Network, asert, block_id, merkle, subsidy, tx_id},
    fees::{self, FeeRate},
    hex_array, now,
    store::{Admission, BLOCKS_PER_LOCATOR, Store},
    traffic::{Metered, Traffic},
    wallet::{DUST, random},
    wire::{self, Budget, PEER_MAGIC},
};

const MAX_POOL_BYTES: usize = 8 * 1024 * 1024;
const MAX_POOL: usize = 2048;
const MAX_PEERS: usize = 16;
const MAX_OUTBOUND: usize = 8;
const INBOUND_RETRY: Duration = Duration::from_secs(6);
const SYNC_INTERVAL: Duration = Duration::from_secs(3);
const BLOCK_PROGRESS_TIMEOUT: Duration = Duration::from_secs(25);
const STALL_COOLDOWN: Duration = Duration::from_secs(9);
const RESPONSE_QUEUE: usize = 64;

fn record_timing(stage: &str, started: Instant) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ENABLED.get_or_init(|| std::env::var_os("CAIRN_LOG_TIMINGS").is_some()) {
        eprintln!(
            "{}",
            json!({"event":"node-timing","stage":stage,"durationUs":started.elapsed().as_micros()})
        );
    }
}

#[derive(Clone, Copy)]
pub struct PoolPolicy {
    pub max_bytes: usize,
    pub max_transactions: usize,
    pub minimum_rate: FeeRate,
    pub lifetime: Duration,
    pub replace_by_fee: bool,
}

impl Default for PoolPolicy {
    fn default() -> Self {
        Self {
            max_bytes: MAX_POOL_BYTES,
            max_transactions: MAX_POOL,
            minimum_rate: FeeRate::new(0).expect("zero relay rate"),
            lifetime: Duration::from_secs(14 * 24 * 60 * 60),
            replace_by_fee: false,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Score {
    fee: u64,
    bytes: usize,
    id: Id,
}

impl Score {
    fn rate_cmp(&self, other: &Self) -> std::cmp::Ordering {
        (u128::from(self.fee) * other.bytes as u128)
            .cmp(&(u128::from(other.fee) * self.bytes as u128))
    }
}

impl Ord for Score {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.rate_cmp(other)
            .then_with(|| other.id.cmp(&self.id))
            .then_with(|| self.fee.cmp(&other.fee))
            .then_with(|| self.bytes.cmp(&other.bytes))
    }
}

impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct PoolEntry {
    raw: Vec<u8>,
    score: Score,
    added: Instant,
    inputs: Vec<Outpoint>,
    outputs: Vec<Output>,
    spending: BTreeMap<Id, u64>,
}

struct ReplacedEntry {
    by: Id,
    score: Score,
    added: Instant,
    spending: BTreeMap<Id, u64>,
    outputs: Vec<Output>,
}

#[derive(Default)]
struct Pool {
    entries: BTreeMap<Id, PoolEntry>,
    ranked: BTreeSet<Score>,
    expiry: BTreeSet<(Instant, Id)>,
    spent: BTreeMap<Outpoint, Id>,
    incoming: BTreeMap<Id, u64>,
    replacements: BTreeMap<Id, ReplacedEntry>,
    bytes: usize,
    admitted: u64,
}

impl Pool {
    fn unconfirmed(&self, owner: Id) -> u64 {
        self.incoming.get(&owner).copied().unwrap_or_default()
    }

    fn remove(&mut self, id: Id) {
        let Some(entry) = self.entries.remove(&id) else {
            return;
        };
        self.ranked.remove(&entry.score);
        self.expiry.remove(&(entry.added, id));
        self.bytes -= entry.raw.len();
        for point in entry.inputs {
            self.spent.remove(&point);
        }
        for output in entry.outputs {
            if let std::collections::btree_map::Entry::Occupied(mut amount) =
                self.incoming.entry(output.owner)
            {
                *amount.get_mut() -= output.amount;
                if *amount.get() == 0 {
                    amount.remove();
                }
            }
        }
    }

    fn expire(&mut self, policy: PoolPolicy) {
        let clock = Instant::now();
        while let Some(&(added, id)) = self.expiry.first() {
            if clock.saturating_duration_since(added) < policy.lifetime {
                break;
            }
            self.remove(id);
        }
    }

    fn add(
        &mut self,
        store: &Store,
        policy: PoolPolicy,
        raw: Vec<u8>,
        added: Instant,
    ) -> RunResult<Id> {
        let id = tx_id(&raw);
        if self.entries.contains_key(&id) {
            return Ok(id);
        }
        if raw.len() > policy.max_bytes {
            return Err("mempool-capacity".into());
        }
        let tx = Tx::decode(&raw)?;
        let conflict = tx
            .inputs
            .iter()
            .find_map(|input| self.spent.get(&input.point).copied());
        let previous = if let Some(conflict) = conflict {
            let existing = &self.entries[&conflict];
            // Require exactly the original confirmed inputs. This policy does
            // not introduce multi-conflict replacements or unconfirmed chains.
            if !policy.replace_by_fee
                || tx.inputs.len() != existing.inputs.len()
                || tx
                    .inputs
                    .iter()
                    .any(|input| self.spent.get(&input.point) != Some(&conflict))
            {
                return Err("mempool-conflict".into());
            }
            Some(existing.score)
        } else {
            None
        };
        if tx.outputs.iter().any(|out| out.amount < DUST) {
            return Err("mempool-dust".into());
        }
        let (fee, spending) = store.pending_accounting(&tx)?;
        if fee < policy.minimum_rate.payment_fee(raw.len())? {
            return Err("mempool-fee".into());
        }
        let score = Score {
            fee,
            bytes: raw.len(),
            id,
        };
        if let Some(old) = previous {
            let increment = FeeRate::new(1000)?.fee(score.bytes)?.max(1);
            if old
                .fee
                .checked_add(increment)
                .is_none_or(|minimum| fee < minimum)
                || !score.rate_cmp(&old).is_gt()
            {
                return Err("mempool-replacement-fee".into());
            }
            if self.bytes - old.bytes + score.bytes > policy.max_bytes {
                return Err("mempool-capacity".into());
            }
        }
        let mut count = self.entries.len() + 1;
        let mut bytes = self.bytes + raw.len();
        if let Some(old) = previous {
            count -= 1;
            bytes -= old.bytes;
        }
        let mut evicted = Vec::new();
        for other in &self.ranked {
            if count <= policy.max_transactions && bytes <= policy.max_bytes {
                break;
            }
            if !score.rate_cmp(other).is_gt() || evicted.len() == 64 {
                return Err("mempool-capacity".into());
            }
            evicted.push(other.id);
            count -= 1;
            bytes -= other.bytes;
        }

        let inputs = tx
            .inputs
            .into_iter()
            .map(|input| input.point)
            .collect::<Vec<_>>();
        let outputs = tx.outputs;
        if let Some(old) = previous {
            let original = &self.entries[&old.id];
            let removed = ReplacedEntry {
                by: id,
                score: old,
                added: original.added,
                spending: original.spending.clone(),
                outputs: original.outputs.clone(),
            };
            self.remove(old.id);
            if self.replacements.len() >= 256 {
                self.replacements.pop_first();
            }
            self.replacements.insert(old.id, removed);
        }
        for old in evicted {
            self.remove(old);
        }
        // Confirmed inputs are disjoint across the pool. Together they cannot
        // spend or credit more than the chain's total monetary supply.
        for output in &outputs {
            *self.incoming.entry(output.owner).or_default() += output.amount;
        }
        self.spent.extend(inputs.iter().map(|point| (*point, id)));
        self.bytes += raw.len();
        self.ranked.insert(score);
        self.expiry.insert((added, id));
        self.entries.insert(
            id,
            PoolEntry {
                raw,
                score,
                added,
                inputs,
                outputs,
                spending,
            },
        );
        self.admitted = self.admitted.wrapping_add(1);
        Ok(id)
    }

    fn replacement_for(&self, store: &Store, id: Id) -> RunResult<Option<Id>> {
        let mut current = id;
        for _ in 0..32 {
            let Some(entry) = self.replacements.get(&current) else {
                break;
            };
            current = entry.by;
            if self.entries.contains_key(&current) || store.confirmed(&current)?.is_some() {
                return Ok(Some(current));
            }
        }
        Ok(None)
    }

    fn add_pending_activity(&self, store: &Store, history: &mut Value, owner: Id) -> RunResult<()> {
        let mut pending = self
            .entries
            .values()
            .filter_map(|entry| {
                let debit = entry.spending.get(&owner).copied().unwrap_or_default();
                let credit: u64 = entry
                    .outputs
                    .iter()
                    .filter(|output| output.owner == owner)
                    .map(|output| output.amount)
                    .sum();
                (debit != 0 || credit != 0).then_some((entry, debit, credit))
            })
            .collect::<Vec<_>>();
        pending.sort_unstable_by(|a, b| {
            b.0.added
                .cmp(&a.0.added)
                .then_with(|| a.0.score.id.cmp(&b.0.score.id))
        });
        if let Some(entries) = history["entries"].as_array_mut() {
            let clock = now();
            let rows = pending.into_iter().take(50).map(|(entry, debit, credit)| json!({
                "txid":hex::encode(entry.score.id), "time":clock.saturating_sub(entry.added.elapsed().as_secs()),
                "confirmations":0, "coinbase":false, "status":"pending",
                "received":credit.to_string(), "spent":debit.to_string(),
                "net":(i128::from(credit)-i128::from(debit)).to_string(),
                "fee":entry.score.fee.to_string(), "bytes":entry.score.bytes,
                "feeRate":fees::effective_rate(entry.score.fee, entry.score.bytes).to_string(),
            }));
            let mut open = rows.collect::<Vec<_>>();
            for (id, entry) in &self.replacements {
                if open.len() >= 50 {
                    break;
                }
                let debit = entry.spending.get(&owner).copied().unwrap_or_default();
                let credit: u64 = entry
                    .outputs
                    .iter()
                    .filter(|output| output.owner == owner)
                    .map(|output| output.amount)
                    .sum();
                if (debit == 0 && credit == 0)
                    || self.entries.contains_key(id)
                    || store.confirmed(id)?.is_some()
                {
                    continue;
                }
                if let Some(replacement) = self.replacement_for(store, *id)? {
                    open.push(json!({
                        "txid":hex::encode(id), "time":clock.saturating_sub(entry.added.elapsed().as_secs()),
                        "confirmations":0, "status":"replaced", "replacedBy":hex::encode(replacement),
                        "net":(i128::from(credit)-i128::from(debit)).to_string(),
                        "fee":entry.score.fee.to_string(), "bytes":entry.score.bytes,
                    }));
                }
            }
            entries.splice(..0, open);
        }
        history["pendingSupported"] = json!(true);
        Ok(())
    }
}

pub struct Engine {
    pub store: Store,
    pub phone_info: Option<Value>,
    pub(crate) peer_traffic: Traffic,
    pool: Mutex<Pool>,
    policy: PoolPolicy,
    fee_history: Mutex<Option<(Id, Vec<u64>)>>,
    connected: Mutex<BTreeMap<SocketAddr, PeerSession>>,
    peer_sequence: std::sync::atomic::AtomicU64,
    last_sync_progress: AtomicU64,
    updates: crate::wallet_updates::Updates,
    discovery: Mutex<()>,
    pub stop: AtomicBool,
}

impl Engine {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            phone_info: None,
            peer_traffic: Traffic::default(),
            pool: Mutex::default(),
            policy: PoolPolicy::default(),
            fee_history: Mutex::default(),
            connected: Mutex::default(),
            peer_sequence: std::sync::atomic::AtomicU64::new(0),
            last_sync_progress: AtomicU64::new(0),
            updates: Default::default(),
            discovery: Mutex::default(),
            stop: AtomicBool::new(false),
        }
    }

    pub fn with_pool_policy(mut self, policy: PoolPolicy) -> RunResult<Self> {
        if !(MAX_TX..=64 * 1024 * 1024).contains(&policy.max_bytes)
            || !(1..=8192).contains(&policy.max_transactions)
            || policy.lifetime.is_zero()
        {
            return Err("mempool-policy-range".into());
        }
        self.policy = policy;
        Ok(self)
    }

    fn pool(&self) -> RunResult<std::sync::MutexGuard<'_, Pool>> {
        let mut pool = self.pool.lock().map_err(|_| "node-state")?;
        let before = pool.entries.len();
        pool.expire(self.policy);
        if pool.entries.len() != before {
            self.updates.publish(None);
        }
        Ok(pool)
    }

    pub fn running(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }

    pub fn submit_tx(&self, raw: Vec<u8>) -> RunResult<Id> {
        let started = Instant::now();
        let mut pool = self.pool()?;
        let before = pool.admitted;
        let id = pool.add(&self.store, self.policy, raw, Instant::now())?;
        if pool.admitted != before {
            self.updates.publish(Some(id));
            record_timing("transaction-accepted", started);
        }
        Ok(id)
    }

    pub(crate) fn wallet_change(&self, known: Option<&str>) -> RunResult<String> {
        drop(self.pool()?);
        self.updates.watch(known)
    }

    pub fn submit_block(&self, raw: &[u8]) -> RunResult<Admission> {
        let started = Instant::now();
        let mut pool = self.pool()?;
        let accepted = self.store.add(raw, now())?;
        if accepted.selected {
            let previous = std::mem::take(&mut *pool);
            pool.replacements = previous.replacements;
            for entry in previous.entries.into_values() {
                let _ = pool.add(&self.store, self.policy, entry.raw, entry.added);
            }
            for id in accepted.disconnected.iter().rev().take(256) {
                if let Ok(Some(old)) = self.store.body(id)
                    && let Ok(block) = crate::codec::Block::decode(&old)
                {
                    for tx in block.txs.into_iter().skip(1) {
                        let _ = pool.add(&self.store, self.policy, tx.raw.to_vec(), Instant::now());
                    }
                }
            }
            self.updates.publish(None);
        }
        record_timing("block-processed", started);
        Ok(accepted)
    }

    pub fn template(&self, recipient: Id, time: Option<u64>) -> RunResult<Vec<u8>> {
        let pool = self.pool()?;
        let ancestors = self.store.recent_headers()?;
        let parent = ancestors.last().ok_or("missing-tip")?;
        let mut times = ancestors
            .iter()
            .map(|header| header.time)
            .collect::<Vec<_>>();
        times.sort_unstable();
        let height = parent.height.checked_add(1).ok_or("height-limit")?;
        let net = self.store.net;
        if time.is_some() && !net.is_regtest() {
            return Err("timestamp-override-regtest-only".into());
        }
        let time = time
            .unwrap_or_else(now)
            .max(times[times.len() / 2].saturating_add(1));
        if time > now().saturating_add(120) {
            return Err("future".into());
        }
        let mut fees = 0;
        let mut remaining = fees::BLOCK_TX_BYTES;
        let mut txs = Vec::new();
        for score in pool.ranked.iter().rev() {
            if txs.len() == fees::BLOCK_TX_COUNT {
                break;
            }
            if score.bytes + 4 > remaining {
                continue;
            }
            remaining -= score.bytes + 4;
            fees = u64::checked_add(fees, score.fee).ok_or("fee-overflow")?;
            txs.push(pool.entries[&score.id].raw.as_slice());
        }
        let coinbase = encode_tx(
            net.id,
            1,
            height,
            u64::from_be_bytes(random()?),
            &[],
            &[Output {
                owner: recipient,
                amount: subsidy(height)
                    .checked_add(fees)
                    .ok_or("coinbase-overflow")?,
            }],
        )?;
        txs.insert(0, &coinbase);
        let header = Header {
            version: 1,
            network: net.id,
            height,
            parent: block_id(parent),
            time,
            merkle: merkle(&txs.iter().map(|tx| tx_id(tx)).collect::<Vec<_>>()),
            target: asert(net, parent.height, parent.time),
            nonce: 0,
        };
        Ok(encode_block(&header, &txs)?)
    }

    pub fn status(&self) -> RunResult<Value> {
        let pool = self.pool()?;
        let mut status = self.store.status()?;
        status["mempool"] = json!(pool.entries.len());
        status["mempoolBytes"] = json!(pool.bytes);
        let tip = hex_array(wire::text(&status, "tip")?)?;
        let sync = self.sync_status(tip)?;
        status["connections"] = sync["peers"].clone();
        status["sync"] = sync;
        Ok(status)
    }

    pub(crate) fn sync_status(&self, tip: Id) -> RunResult<Value> {
        let peers = self.connected.lock().map_err(|_| "node-state")?;
        let pending: usize = peers.values().map(|peer| peer.sync.requested.len()).sum();
        let stalled = peers.values().filter(|peer| peer.sync.stalled).count();
        let ready = peers
            .values()
            .filter(|peer| {
                peer.sync
                    .answer
                    .is_some_and(|(id, at)| id == tip && at.elapsed() <= 3 * SYNC_INTERVAL)
            })
            .count();
        let phase = if !self.running() {
            "offline"
        } else if peers.is_empty() {
            "waiting-peers"
        } else if pending > 0 {
            "downloading"
        } else if stalled > 0 {
            "stalled"
        } else if ready == peers.len() {
            "caught-up"
        } else {
            "checking"
        };
        let progress = self.last_sync_progress.load(Ordering::Relaxed);
        Ok(
            json!({"phase":phase, "peers":peers.len(), "respondingAtTip":ready,
            "pendingBlocks":pending, "lastProgress":(progress != 0).then_some(progress)}),
        )
    }

    pub fn fee_estimates(&self) -> RunResult<Value> {
        let (tip, header, pool) = {
            let pool = self.pool()?;
            let (tip, header) = self.store.tip()?;
            let values = pool.ranked.iter().rev().map(|row| (row.fee, row.bytes));
            (tip, header, fees::samples(values))
        };
        let interval = self.store.net.block_interval_seconds();
        let fresh = header.height > 0 && now().abs_diff(header.time) <= 6 * interval;
        let mut cached = self.fee_history.lock().map_err(|_| "node-state")?;
        if fresh && cached.as_ref().is_none_or(|(id, _)| *id != tip) {
            *cached = Some((tip, self.store.recent_fee_floors(tip)?));
        }
        let history = cached
            .as_ref()
            .filter(|(id, _)| *id == tip)
            .map_or_else(Vec::new, |(_, history)| history.clone());
        let mut quotes = fees::estimates(&pool, history, self.policy.minimum_rate, fresh, interval);
        quotes["tip"] = json!(hex::encode(tip));
        Ok(quotes)
    }

    pub fn coin_page(&self, owner: Id, page: usize) -> RunResult<Value> {
        if page > 8192 {
            return Err("page-limit".into());
        }
        let pool = self.pool()?;
        let (tip, header) = self.store.tip()?;
        let coins = self.store.owner_coins(owner, page * 128, 129)?;
        let has_next = coins.len() > 128;
        let rows = coins.into_iter().take(128).map(|(point, coin)| json!({
            "txid": hex::encode(point.id), "index": point.index, "amount": coin.output.amount.to_string(),
            "height": coin.height, "coinbase": coin.coinbase,
            "reserved": pool.spent.contains_key(&point),
            "mature": !coin.coinbase || header.height.saturating_add(1).saturating_sub(coin.height) >= self.store.net.maturity,
        })).collect::<Vec<_>>();
        let unconfirmed = if page == 0 {
            pool.unconfirmed(owner)
        } else {
            0
        };
        Ok(
            json!({ "tip": hex::encode(tip), "coins": rows, "unconfirmed": unconfirmed.to_string(), "next": has_next }),
        )
    }

    pub fn wallet_view(&self, owner: Id, include_history: bool) -> RunResult<Value> {
        const MAX_VIEW_COINS: usize = 4096;
        let started = Instant::now();
        let pool = self.pool()?;
        let (tip, header) = self.store.tip()?;
        let coins = self.store.owner_coins(owner, 0, MAX_VIEW_COINS + 1)?;
        if coins.len() > MAX_VIEW_COINS {
            return Err("wallet-view-capacity".into());
        }
        let mut confirmed = 0u64;
        let mut immature = 0u64;
        let mut reserved = 0u64;
        let spend_height = header.height.saturating_add(1);
        for (point, coin) in coins {
            let amount = coin.output.amount;
            confirmed = confirmed.checked_add(amount).ok_or("balance-overflow")?;
            if coin.coinbase && spend_height.saturating_sub(coin.height) < self.store.net.maturity {
                immature += amount;
            } else if pool.spent.contains_key(&point) {
                reserved += amount;
            }
        }
        let history = if include_history {
            let mut history = self.store.owner_history(owner, None, Some(tip))?;
            pool.add_pending_activity(&self.store, &mut history, owner)?;
            history
        } else {
            Value::Null
        };
        let view = json!({
            "balance": {
                "network": self.store.net.name(), "height": header.height, "tip": hex::encode(tip),
                "confirmed": confirmed.to_string(), "immature": immature.to_string(),
                "reserved": reserved.to_string(), "unconfirmed": pool.unconfirmed(owner).to_string(),
                "spendable": (confirmed - immature - reserved).to_string(),
            },
            "history": history,
        });
        record_timing("wallet-view", started);
        Ok(view)
    }

    pub fn wallet_history(
        &self,
        owner: Id,
        cursor: Option<[u8; 6]>,
        tip: Option<Id>,
    ) -> RunResult<Value> {
        let pool = self.pool()?;
        let mut history = self.store.owner_history(owner, cursor, tip)?;
        pool.add_pending_activity(&self.store, &mut history, owner)?;
        Ok(history)
    }

    pub fn transaction(&self, id: Id) -> RunResult<Value> {
        let pool = self.pool()?;
        if let Some(entry) = pool.entries.get(&id) {
            return Ok(json!({"state": "mempool", "raw": hex::encode(&entry.raw),
                "fee":entry.score.fee.to_string(), "bytes":entry.score.bytes,
                "feeRate":fees::effective_rate(entry.score.fee, entry.score.bytes).to_string()}));
        }
        if let Some(block) = self.store.confirmed(&id)? {
            let (_, tip) = self.store.tip()?;
            let height = self.store.height_of(&block)?;
            let raw = if let Some(raw) = self.store.body(&block)? {
                let decoded = crate::codec::Block::decode(&raw)?;
                let tx = decoded
                    .txs
                    .iter()
                    .find(|tx| tx_id(tx.raw) == id)
                    .ok_or("corrupt-transaction-index")?;
                Some(hex::encode(tx.raw))
            } else {
                self.store.proof(&id)?.map(hex::encode)
            };
            return Ok(
                json!({"state": if raw.is_some() { "confirmed" } else { "confirmed-pruned" },
                "block": hex::encode(block), "raw": raw, "height": height, "confirmations": tip.height.saturating_sub(height) + 1}),
            );
        }
        if let Some(replacement) = pool.replacement_for(&self.store, id)? {
            return Ok(json!({"state":"replaced","replacedBy":hex::encode(replacement)}));
        }
        Ok(json!({"state": "unknown"}))
    }

    pub fn peers(&self) -> RunResult<Value> {
        let connected: Vec<_> = self
            .connected
            .lock()
            .map_err(|_| "node-state")?
            .keys()
            .map(SocketAddr::to_string)
            .collect();
        Ok(json!({ "connected": connected,
            "addresses": self.store.peers()? }))
    }
}

#[derive(Clone)]
pub struct PeerOptions {
    pub seeds: Vec<SocketAddr>,
    pub allow_local: bool,
    pub connect_only: bool,
}

fn global_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || a == 0
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && (b == 0 || b == 2))
        || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
        || (a == 203 && b == 0 && c == 113))
}

fn global_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    (a & 0xe000) == 0x2000
        && !(a == 0x2001 && (b < 0x200 || b == 0x0db8))
        && a != 0x2002
        && a != 0x3fff
}

fn gossipable(address: SocketAddr, allow_local: bool) -> bool {
    if address.port() == 0 {
        return false;
    }
    match address.ip() {
        IpAddr::V4(ip) => global_v4(ip) || (allow_local && (ip.is_private() || ip.is_loopback())),
        IpAddr::V6(ip) => {
            global_v6(ip) || (allow_local && (ip.is_loopback() || ip.is_unique_local()))
        }
    }
}

fn group(ip: IpAddr) -> u64 {
    match ip {
        IpAddr::V4(ip) => u64::from(u32::from(ip) >> 16),
        IpAddr::V6(ip) => {
            0x1_0000_0000
                + u64::from(u32::from_be_bytes(
                    ip.octets()[..4].try_into().expect("fixed IPv6 key"),
                ))
        }
    }
}

fn learn(
    engine: &Engine,
    options: &PeerOptions,
    addresses: impl IntoIterator<Item = SocketAddr>,
) -> RunResult<()> {
    if options.connect_only {
        return Ok(());
    }
    let _gate = engine.discovery.lock().map_err(|_| "node-state")?;
    let mut fresh = Vec::new();
    let mut known: BTreeSet<_> = engine
        .store
        .peers()?
        .into_iter()
        .filter_map(|raw| raw.parse::<SocketAddr>().ok())
        .collect();
    for address in addresses {
        if known.contains(&address)
            || known.len() >= 256
            || !gossipable(address, options.allow_local)
        {
            continue;
        }
        if !options.allow_local
            && known
                .iter()
                .filter(|peer| group(peer.ip()) == group(address.ip()))
                .count()
                >= 8
        {
            continue;
        }
        fresh.push(address.to_string());
        known.insert(address);
    }
    engine.store.remember_peers(&fresh)
}

struct LivePeer {
    address: SocketAddr,
    outbound: bool,
    started: Instant,
    worker: JoinHandle<()>,
}

struct PeerSession {
    id: u64,
    nonce: [u8; 16],
    outbound: bool,
    stream: TcpStream,
    sync: PeerSync,
}

#[derive(Default)]
struct PeerSync {
    requested: BTreeSet<Id>,
    answer: Option<(Id, Instant)>,
    stalled: bool,
}

struct PeerRegistration<'a> {
    engine: &'a Engine,
    address: SocketAddr,
    id: u64,
}

impl Drop for PeerRegistration<'_> {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.engine.connected.lock()
            && sessions
                .get(&self.address)
                .is_some_and(|active| active.id == self.id)
        {
            sessions.remove(&self.address);
        }
    }
}

impl Engine {
    fn active_peer(
        &self,
        address: SocketAddr,
        session: u64,
        update: impl FnOnce(&mut PeerSync),
    ) -> RunResult<()> {
        let mut sessions = self.connected.lock().map_err(|_| "node-state")?;
        if let Some(active) = sessions.get_mut(&address).filter(|peer| peer.id == session) {
            update(&mut active.sync);
        }
        Ok(())
    }

    fn reserve_blocks(
        &self,
        address: SocketAddr,
        session: u64,
        candidates: &[Id],
    ) -> RunResult<BTreeSet<Id>> {
        let mut sessions = self.connected.lock().map_err(|_| "node-state")?;
        let reserved = candidates
            .iter()
            .copied()
            .take_while(|id| {
                !sessions
                    .values()
                    .any(|peer| peer.id != session && peer.sync.requested.contains(id))
            })
            .collect::<BTreeSet<_>>();
        // Preserve locator order when forming the wire request. The set is for ownership only.
        if let Some(peer) = sessions.get_mut(&address).filter(|peer| peer.id == session) {
            peer.sync.requested.clone_from(&reserved);
            peer.sync.answer = None;
            if !reserved.is_empty() {
                peer.sync.stalled = false;
            }
            return Ok(reserved);
        }
        Ok(BTreeSet::new())
    }

    fn register_peer(
        &self,
        address: SocketAddr,
        local_nonce: [u8; 16],
        mut candidate: PeerSession,
    ) -> RunResult<PeerRegistration<'_>> {
        let mut sessions = self.connected.lock().map_err(|_| "node-state")?;
        if let Some(active) = sessions.get(&address) {
            // Both endpoints prefer the same physical connection. A single
            // connection is accepted regardless of direction.
            let prefer_outbound = local_nonce < candidate.nonce;
            if active.nonce != candidate.nonce
                || active.outbound == prefer_outbound
                || candidate.outbound != prefer_outbound
            {
                return Err("duplicate-peer".into());
            }
            let _ = active.stream.shutdown(std::net::Shutdown::Both);
        }
        let id = self.peer_sequence.fetch_add(1, Ordering::Relaxed);
        candidate.id = id;
        sessions.insert(address, candidate);
        Ok(PeerRegistration {
            engine: self,
            address,
            id,
        })
    }
}

struct RetryPeer {
    attempts: u8,
    next: Instant,
}

impl RetryPeer {
    fn after_failure(previous: Option<&Self>, lifetime: Duration, now: Instant) -> Self {
        let attempts = if lifetime >= Duration::from_secs(60) {
            1
        } else {
            previous.map_or(1, |retry| retry.attempts.saturating_add(1).min(6))
        };
        let delay_ms = 4_000u64 << (attempts - 1);
        let jitter = random::<2>().map(u16::from_le_bytes).unwrap_or_default() as u64;
        Self {
            attempts,
            next: now + Duration::from_millis(delay_ms + jitter % (delay_ms / 2)),
        }
    }
}

fn peer_error_reason(error: &(dyn std::error::Error + 'static)) -> String {
    if let Some(error) = error.downcast_ref::<io::Error>() {
        return match error.kind() {
            io::ErrorKind::ConnectionRefused => "peer-refused",
            io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted => "peer-reset",
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "peer-timeout",
            io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe => "peer-closed",
            _ => "peer-io",
        }
        .to_owned();
    }
    let text = error.to_string();
    match crate::wallet_client::public_error(&text) {
        "wallet-operation-failed" => "peer-operation-failed".to_owned(),
        code => code.to_owned(),
    }
}

fn spawn_peer(
    engine: Arc<Engine>,
    options: Arc<PeerOptions>,
    address: SocketAddr,
    stream: Option<TcpStream>,
    listen: u16,
    nonce: [u8; 16],
) -> RunResult<LivePeer> {
    let outbound = stream.is_none();
    let started = Instant::now();
    let worker = thread::Builder::new()
        .name("cairn-peer".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let stream = match stream {
                Some(stream) => stream,
                None => match wire::connect(address) {
                    Ok(stream) => stream,
                    Err(error) => {
                        if std::env::var_os("CAIRN_LOG_PEER_ERRORS").is_some() {
                            eprintln!("{}", json!({"event":"peer-dial-failed","reason":peer_error_reason(error.as_ref()),"durationMs":started.elapsed().as_millis()}));
                        }
                        return;
                    }
                },
            };
            let result = session(&engine, &options, address, stream, listen, nonce, outbound);
            if std::env::var_os("CAIRN_LOG_PEER_ERRORS").is_some() {
                let reason = result.as_ref().err().map(|error| peer_error_reason(error.as_ref()));
                eprintln!("{}", json!({
                    "event":"peer-session-ended", "outbound":outbound,
                    "durationMs":started.elapsed().as_millis(),
                    "reason":reason.as_deref().unwrap_or("shutdown")
                }));
            }
        })?;
    Ok(LivePeer {
        address,
        outbound,
        started,
        worker,
    })
}

pub fn serve(engine: Arc<Engine>, listener: TcpListener, options: PeerOptions) -> RunResult<()> {
    if options.seeds.len() > 256 || options.seeds.iter().any(|address| address.port() == 0) {
        return Err("seed-limit".into());
    }
    let options = Arc::new(options);
    let local = listener.local_addr()?;
    let listen = local.port();
    listener.set_nonblocking(true)?;
    let nonce = random()?;
    let mut workers: Vec<LivePeer> = Vec::new();
    let mut retry_outbound = BTreeMap::<SocketAddr, RetryPeer>::new();
    let mut retry_inbound = BTreeMap::new();
    let mut next_dial = Instant::now();
    let mut last_discovered = None;
    while engine.running() {
        for i in (0..workers.len()).rev() {
            if workers[i].worker.is_finished() {
                let peer = workers.swap_remove(i);
                let _ = peer.worker.join();
                if peer.outbound {
                    if retry_outbound.contains_key(&peer.address) || retry_outbound.len() < 512 {
                        let retry = RetryPeer::after_failure(
                            retry_outbound.get(&peer.address),
                            peer.started.elapsed(),
                            Instant::now(),
                        );
                        retry_outbound.insert(peer.address, retry);
                    }
                } else if !options.allow_local && retry_inbound.len() < 512 {
                    retry_inbound.insert(peer.address.ip(), Instant::now() + INBOUND_RETRY);
                }
            }
        }
        if workers.iter().filter(|p| !p.outbound).count() < MAX_PEERS - MAX_OUTBOUND
            && let Ok((stream, address)) = listener.accept()
        {
            let allow = if options.connect_only {
                options.seeds.iter().any(|p| p.ip() == address.ip())
            } else {
                true
            };
            let diverse = options.allow_local
                || workers
                    .iter()
                    .filter(|p| group(p.address.ip()) == group(address.ip()))
                    .count()
                    < 4;
            if allow && diverse && !retry_inbound.contains_key(&address.ip()) {
                workers.push(spawn_peer(
                    engine.clone(),
                    options.clone(),
                    address,
                    Some(stream),
                    listen,
                    nonce,
                )?);
            }
        }
        if Instant::now() >= next_dial {
            let now = Instant::now();
            retry_outbound.retain(|_, retry| {
                now.saturating_duration_since(retry.next) < Duration::from_secs(600)
            });
            retry_inbound.retain(|_, expires| *expires > now);
            let seeds = options
                .seeds
                .iter()
                .copied()
                .map(|address| (address, false));
            let mut discovered = engine
                .store
                .peers()?
                .into_iter()
                .filter_map(|text| text.parse::<SocketAddr>().ok())
                .filter(|address| {
                    !options.connect_only && gossipable(*address, options.allow_local)
                })
                .collect::<Vec<_>>();
            discovered.sort_unstable();
            let rotate = discovered.partition_point(|address| Some(*address) <= last_discovered);
            discovered.rotate_left(rotate);
            let mut scheduled = 0;
            for (address, learned) in
                seeds.chain(discovered.into_iter().map(|address| (address, true)))
            {
                if workers.iter().filter(|peer| peer.outbound).count() >= MAX_OUTBOUND
                    || scheduled == 2
                {
                    break;
                }
                if learned {
                    last_discovered = Some(address);
                }
                let duplicate = address == local
                    || workers.iter().any(|peer| peer.address == address)
                    || engine
                        .connected
                        .lock()
                        .map_err(|_| "node-state")?
                        .contains_key(&address);
                let diverse = options.allow_local
                    || workers
                        .iter()
                        .filter(|p| group(p.address.ip()) == group(address.ip()))
                        .count()
                        < 4;
                if !duplicate
                    && diverse
                    && retry_outbound
                        .get(&address)
                        .is_none_or(|retry| retry.next <= now)
                {
                    workers.push(spawn_peer(
                        engine.clone(),
                        options.clone(),
                        address,
                        None,
                        listen,
                        nonce,
                    )?);
                    scheduled += 1;
                }
            }
            next_dial = Instant::now() + Duration::from_secs(2);
        }
        thread::sleep(Duration::from_millis(25));
    }
    for peer in workers {
        let _ = peer.worker.join();
    }
    Ok(())
}

struct Peer<'a> {
    engine: &'a Engine,
    options: &'a PeerOptions,
    stream: Metered<'a, TcpStream>,
    ingress: Budget,
    egress: Budget,
    cursor: Option<Id>,
    registration: Option<(SocketAddr, u64)>,
    query: Option<(Id, Instant)>,
    blocks: BTreeSet<Id>,
    last_block_response: Instant,
    late_blocks: VecDeque<Id>,
    block_retry: Instant,
    txs: BTreeMap<Id, Instant>,
    responses: VecDeque<(bool, Id)>,
    sending: Option<Vec<u8>>,
}

impl Peer<'_> {
    fn send(&mut self, value: Value) -> RunResult<()> {
        let bytes = serde_json::to_vec(&value)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        while !self.egress.admit(bytes.len(), Instant::now()) {
            if !self.engine.running() || Instant::now() > deadline {
                return Err("egress-timeout".into());
            }
            thread::sleep(Duration::from_millis(50));
        }
        wire::write_encoded(&mut self.stream, PEER_MAGIC, &bytes)
    }

    fn sync(&mut self) -> RunResult<()> {
        if Instant::now() < self.block_retry
            || self
                .query
                .is_some_and(|(_, at)| at.elapsed() < 2 * SYNC_INTERVAL)
        {
            return Ok(());
        }
        let locator = self.engine.store.locator(self.cursor)?;
        let anchor = *locator.first().ok_or("empty-local-locator")?;
        let encoded = locator.into_iter().map(hex::encode).collect::<Vec<_>>();
        self.send(json!({"t":"sync", "locator": encoded}))?;
        self.query = Some((anchor, Instant::now()));
        Ok(())
    }

    fn release_stalled_download(&mut self) -> RunResult<()> {
        if !self.blocks.is_empty() && self.last_block_response.elapsed() >= BLOCK_PROGRESS_TIMEOUT {
            let stalled = self.blocks.len();
            self.late_blocks.retain(|id| !self.blocks.contains(id));
            self.late_blocks.extend(std::mem::take(&mut self.blocks));
            while self.late_blocks.len() > 2 * BLOCKS_PER_LOCATOR {
                self.late_blocks.pop_front();
            }
            self.block_retry = Instant::now() + STALL_COOLDOWN;
            if let Some((address, session)) = self.registration {
                self.engine.active_peer(address, session, |sync| {
                    sync.requested.clear();
                    sync.answer = None;
                    sync.stalled = true;
                })?;
            }
            if std::env::var_os("CAIRN_LOG_PEER_ERRORS").is_some() {
                eprintln!(
                    "{}",
                    json!({"event":"peer-sync-stalled", "reason":"block-no-progress", "pendingBlocks":stalled})
                );
            }
        }
        Ok(())
    }

    fn flush_responses(&mut self) -> RunResult<()> {
        for _ in 0..BLOCKS_PER_LOCATOR {
            if self.sending.is_none() {
                let Some((block, id)) = self.responses.pop_front() else {
                    break;
                };
                let raw = if block {
                    self.engine.store.body(&id)?
                } else {
                    self.engine
                        .pool()?
                        .entries
                        .get(&id)
                        .map(|entry| entry.raw.clone())
                };
                let Some(raw) = raw else {
                    continue;
                };
                let kind = if block { "b" } else { "t" };
                self.sending = Some(serde_json::to_vec(&json!({"t":"object", "kind":kind,
                    "id":hex::encode(id), "data":hex::encode(raw)}))?);
            }
            let Some(bytes) = self.sending.as_ref() else {
                break;
            };
            if !self.egress.admit_bulk(bytes.len(), Instant::now()) {
                break;
            }
            wire::write_encoded(&mut self.stream, PEER_MAGIC, bytes)?;
            self.sending = None;
        }
        Ok(())
    }

    fn message(&mut self, msg: Value) -> RunResult<()> {
        match wire::text(&msg, "t")? {
            "addr" => {
                wire::fields(&msg, &["t", "addresses"])?;
                let list = msg["addresses"].as_array().ok_or("address-array")?;
                if list.len() > 32 {
                    return Err("address-count".into());
                }
                let list = list
                    .iter()
                    .map(|item| -> RunResult<SocketAddr> {
                        let value = item
                            .as_str()
                            .filter(|s| s.len() <= 80)
                            .ok_or("address-size")?;
                        Ok(value.parse()?)
                    })
                    .collect::<RunResult<Vec<_>>>()?;
                learn(self.engine, self.options, list)
            }
            "sync" => {
                wire::fields(&msg, &["t", "locator"])?;
                let locator = wire::hashes(&msg["locator"], 64)?;
                let ids = self
                    .engine
                    .store
                    .next_ids(&locator)?
                    .into_iter()
                    .map(hex::encode)
                    .collect::<Vec<_>>();
                self.send(json!({"t":"inv", "kind":"b", "ids":ids}))
            }
            "get" => {
                wire::fields(&msg, &["t", "kind", "ids"])?;
                let kind = wire::text(&msg, "kind")?;
                if !matches!(kind, "b" | "t") {
                    return Err("object-kind".into());
                }
                let ids = wire::hashes(&msg["ids"], 32)?;
                if self.responses.len() + ids.len() > RESPONSE_QUEUE {
                    return Err("response-backlog".into());
                }
                self.responses
                    .extend(ids.into_iter().map(|id| (kind == "b", id)));
                Ok(())
            }
            "inv" => self.inventory(msg),
            "object" => self.object(msg),
            _ => Err("wire-message-type".into()),
        }
    }

    fn inventory(&mut self, msg: Value) -> RunResult<()> {
        wire::fields(&msg, &["t", "kind", "ids"])?;
        let kind = wire::text(&msg, "kind")?;
        let ids = wire::hashes(&msg["ids"], 32)?;
        let mut request = Vec::new();
        match kind {
            "b" if self.blocks.is_empty() && Instant::now() >= self.block_retry => {
                let query = self.query.take();
                let registration = self.registration.ok_or("peer-not-registered")?;
                let mut unknown = Vec::new();
                for id in &ids {
                    if !self.engine.store.contains(id)? {
                        unknown.push(*id);
                        if unknown.len() == BLOCKS_PER_LOCATOR {
                            break;
                        }
                    }
                }
                if unknown.is_empty() && ids.is_empty() {
                    if let Some((anchor, _)) = query {
                        let mut settled = true;
                        for late in &self.late_blocks {
                            if !self.engine.store.contains(late)? {
                                settled = false;
                                break;
                            }
                        }
                        self.engine
                            .active_peer(registration.0, registration.1, |sync| {
                                if settled {
                                    sync.stalled = false;
                                    sync.answer = Some((anchor, Instant::now()));
                                }
                            })?;
                    }
                } else if unknown.is_empty()
                    && let Some(&last) = ids.last()
                    && self.cursor != Some(last)
                {
                    self.cursor = Some(last);
                    return self.sync();
                }
                if !unknown.is_empty() {
                    self.blocks =
                        self.engine
                            .reserve_blocks(registration.0, registration.1, &unknown)?;
                    self.last_block_response = Instant::now();
                    request.extend(
                        unknown
                            .into_iter()
                            .filter(|id| self.blocks.contains(id))
                            .map(hex::encode),
                    );
                }
            }
            "b" => {}
            "t" => {
                let pool = self.engine.pool()?;
                for id in ids {
                    if self.txs.len() >= 28 {
                        break;
                    }
                    if !self.txs.contains_key(&id)
                        && !pool.entries.contains_key(&id)
                        && self.engine.store.confirmed(&id)?.is_none()
                    {
                        self.txs.insert(id, Instant::now());
                        request.push(hex::encode(id));
                    }
                }
            }
            _ => return Err("object-kind".into()),
        }
        if !request.is_empty() {
            self.send(json!({"t":"get", "kind":kind, "ids":request}))?;
        }
        Ok(())
    }

    fn object(&mut self, msg: Value) -> RunResult<()> {
        wire::fields(&msg, &["t", "kind", "id", "data"])?;
        let kind = wire::text(&msg, "kind")?;
        let id = hex_array(wire::text(&msg, "id")?)?;
        match kind {
            "b" if self.blocks.contains(&id) || self.late_blocks.contains(&id) => {
                let raw = wire::from_hex(&msg, "data", MAX_BLOCK)?;
                let header = Header::decode(raw.get(..HEADER_BYTES).ok_or("block-header")?)?;
                if block_id(&header) != id {
                    return Err("object-id".into());
                }
                match self.engine.submit_block(&raw) {
                    Ok(admission) => {
                        self.cursor = Some(id);
                        if admission.selected {
                            self.engine
                                .last_sync_progress
                                .store(now(), Ordering::Relaxed);
                        }
                    }
                    Err(error)
                        if matches!(
                            error.to_string().as_str(),
                            "orphan" | "future" | "local-capacity"
                        ) =>
                    {
                        // Keep the cursor and retry on the next normal sync cycle.
                        self.block_retry = Instant::now() + SYNC_INTERVAL;
                    }
                    Err(error) => return Err(error),
                }
                if self.blocks.remove(&id) {
                    self.last_block_response = Instant::now();
                    if let Some((address, session)) = self.registration {
                        self.engine.active_peer(address, session, |sync| {
                            sync.requested.remove(&id);
                        })?;
                    }
                }
                self.late_blocks.retain(|old| *old != id);
                if self.blocks.is_empty() {
                    self.sync()?;
                }
            }
            "t" if self.txs.remove(&id).is_some() => {
                let raw = wire::from_hex(&msg, "data", MAX_TX)?;
                if tx_id(&raw) != id {
                    return Err("object-id".into());
                }
                let _ = self.engine.submit_tx(raw);
            }
            _ => return Err("unsolicited-object".into()),
        }
        Ok(())
    }
}

fn session(
    engine: &Engine,
    options: &PeerOptions,
    remote: SocketAddr,
    stream: TcpStream,
    listen: u16,
    nonce: [u8; 16],
    outbound: bool,
) -> RunResult<()> {
    wire::configure(&stream)?;
    let mut peer = Peer {
        engine,
        options,
        stream: Metered(stream, &engine.peer_traffic),
        ingress: Budget::default(),
        egress: Budget::default(),
        cursor: None,
        registration: None,
        query: None,
        blocks: BTreeSet::new(),
        last_block_response: Instant::now(),
        late_blocks: VecDeque::new(),
        block_retry: Instant::now(),
        txs: BTreeMap::new(),
        responses: VecDeque::new(),
        sending: None,
    };
    let Network { id, .. } = engine.store.net;
    let genesis = hex::encode(block_id(&engine.store.net.genesis()));
    peer.send(json!({"t":"hello","genesis":genesis,"listen":listen,"network":id,"nonce":hex::encode(nonce),"version":1}))?;
    let end = Instant::now() + Duration::from_secs(5);
    let hello = loop {
        if !engine.running() || Instant::now() > end {
            return Err("handshake-timeout".into());
        }
        if let Some(hello) = wire::read(&mut peer.stream, PEER_MAGIC, 512, &mut peer.ingress)? {
            break hello;
        }
    };
    wire::fields(
        &hello,
        &["t", "genesis", "listen", "network", "nonce", "version"],
    )?;
    let remote_nonce = hex_array(wire::text(&hello, "nonce")?)?;
    if hello["t"] != "hello"
        || hello["genesis"] != genesis
        || hello["network"] != id
        || hello["version"] != 1
        || remote_nonce == nonce
    {
        return Err("handshake-network".into());
    }
    let port = hello["listen"]
        .as_u64()
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .ok_or("handshake-listen")?;
    let address = SocketAddr::new(remote.ip(), port);
    if options.connect_only && !options.seeds.contains(&address) {
        return Err("connect-only".into());
    }
    let registration = engine.register_peer(
        address,
        nonce,
        PeerSession {
            id: 0,
            nonce: remote_nonce,
            outbound,
            stream: peer.stream.0.try_clone()?,
            sync: PeerSync::default(),
        },
    )?;
    peer.registration = Some((address, registration.id));
    if std::env::var_os("CAIRN_LOG_PEER_ERRORS").is_some() {
        eprintln!(
            "{}",
            json!({"event":"peer-established","outbound":outbound,"session":registration.id})
        );
    }
    learn(engine, options, [address])?;
    let mut deadline = Instant::now();
    let mut last = Instant::now();
    let mut next_address = Instant::now();
    let mut tx_offset = 0;
    let mut announced = 0;
    while engine.running() {
        if let Some(message) =
            wire::read(&mut peer.stream, PEER_MAGIC, wire::LIMIT, &mut peer.ingress)?
        {
            peer.message(message)?;
            last = Instant::now();
        }
        if last.elapsed() > Duration::from_secs(30) {
            return Err("peer-idle".into());
        }
        peer.release_stalled_download()?;
        peer.flush_responses()?;
        peer.txs
            .retain(|_, t| t.elapsed() <= Duration::from_secs(15));
        let fresh = engine.updates.recent_transactions(announced)?;
        if let Some((revision, _)) = fresh.last() {
            let ids: BTreeSet<_> = fresh.iter().map(|(_, id)| hex::encode(id)).collect();
            let bytes = serde_json::to_vec(&json!({"t":"inv", "kind":"t", "ids":ids}))?;
            if peer.egress.admit(bytes.len(), Instant::now()) {
                wire::write_encoded(&mut peer.stream, PEER_MAGIC, &bytes)?;
                announced = *revision;
            }
        }
        if Instant::now() < deadline {
            continue;
        }
        if peer.blocks.is_empty() {
            peer.sync()?;
        }
        if Instant::now() >= next_address {
            let addresses = engine
                .store
                .peers()?
                .into_iter()
                .filter(|raw| {
                    raw.parse()
                        .is_ok_and(|address| gossipable(address, options.allow_local))
                })
                .take(32)
                .collect::<Vec<_>>();
            peer.send(json!({"t":"addr", "addresses":addresses}))?;
            next_address = Instant::now() + Duration::from_secs(12);
        }
        let batch = {
            let pool = engine.pool()?;
            if tx_offset >= pool.entries.len() {
                tx_offset = 0;
            }
            pool.entries
                .keys()
                .skip(tx_offset)
                .take(32)
                .map(hex::encode)
                .collect::<Vec<_>>()
        };
        if !batch.is_empty() {
            tx_offset += batch.len();
            peer.send(json!({"t":"inv", "kind":"t", "ids":batch}))?;
        }
        deadline = Instant::now() + SYNC_INTERVAL;
    }
    Ok(())
}

#[cfg(test)]
mod peer_lifecycle_tests {
    use super::*;

    #[test]
    fn peer_failure_labels_distinguish_network_errors_and_hide_details() {
        for (kind, label) in [
            (io::ErrorKind::ConnectionRefused, "peer-refused"),
            (io::ErrorKind::ConnectionReset, "peer-reset"),
            (io::ErrorKind::TimedOut, "peer-timeout"),
            (io::ErrorKind::BrokenPipe, "peer-closed"),
            (io::ErrorKind::Other, "peer-io"),
        ] {
            assert_eq!(
                peer_error_reason(&io::Error::new(kind, "operator-specific detail")),
                label
            );
        }
        let protocol: Box<dyn std::error::Error> = "duplicate-peer".into();
        assert_eq!(peer_error_reason(protocol.as_ref()), "duplicate-peer");
        let unknown: Box<dyn std::error::Error> = "Unexpected remote diagnostic".into();
        assert_eq!(peer_error_reason(unknown.as_ref()), "peer-operation-failed");
    }

    #[test]
    fn preferred_crossed_connection_survives_stale_session_cleanup() -> RunResult<()> {
        let path = std::env::temp_dir().join(format!(
            "cairn-peer-registry-{}",
            hex::encode(random::<12>()?)
        ));
        let net = Network::named("regtest")?;
        let engine = Engine::new(Store::open(&path, net, None, crate::store::DEFAULT_DISK)?);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let incoming = TcpStream::connect(address)?;
        let (_, _) = listener.accept()?;
        let outgoing = TcpStream::connect(address)?;
        let (_, _) = listener.accept()?;
        let peer = |stream, outbound, nonce| PeerSession {
            id: 0,
            nonce,
            outbound,
            stream,
            sync: PeerSync::default(),
        };
        let weak = engine.register_peer(address, [0; 16], peer(incoming, false, [1; 16]))?;
        let strong = engine.register_peer(address, [0; 16], peer(outgoing, true, [1; 16]))?;
        drop(weak);
        assert_eq!(engine.peers()?["connected"].as_array().unwrap().len(), 1);
        let different = TcpStream::connect(address)?;
        let (_, _) = listener.accept()?;
        assert!(
            engine
                .register_peer(address, [0; 16], peer(different, true, [2; 16]))
                .is_err()
        );
        let (tip, _) = engine.store.tip()?;
        let other_address = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        let other_stream = TcpStream::connect(address)?;
        let (_, _) = listener.accept()?;
        let other =
            engine.register_peer(other_address, [0; 16], peer(other_stream, true, [3; 16]))?;
        let first = [11; 32];
        let second = [22; 32];
        assert_eq!(engine.sync_status(tip)?["phase"], "checking");
        assert_eq!(
            engine.reserve_blocks(address, strong.id, &[first, second])?,
            BTreeSet::from([first, second])
        );
        assert!(
            engine
                .reserve_blocks(other_address, other.id, &[first, second])?
                .is_empty()
        );
        assert_eq!(engine.sync_status(tip)?["pendingBlocks"], 2);

        let waiting_stream = TcpStream::connect(address)?;
        let (_, _) = listener.accept()?;
        let options = PeerOptions {
            seeds: Vec::new(),
            allow_local: true,
            connect_only: false,
        };
        let mut stalled = Peer {
            engine: &engine,
            options: &options,
            stream: Metered(waiting_stream, &engine.peer_traffic),
            ingress: Budget::default(),
            egress: Budget::default(),
            cursor: None,
            registration: Some((address, strong.id)),
            query: None,
            blocks: BTreeSet::from([first, second]),
            last_block_response: Instant::now(),
            late_blocks: VecDeque::new(),
            block_retry: Instant::now(),
            txs: BTreeMap::new(),
            responses: VecDeque::new(),
            sending: None,
        };
        stalled.release_stalled_download()?;
        assert_eq!(engine.sync_status(tip)?["phase"], "downloading");
        stalled.last_block_response -= BLOCK_PROGRESS_TIMEOUT;
        stalled.release_stalled_download()?;
        assert_eq!(engine.sync_status(tip)?["phase"], "stalled");
        assert_eq!(stalled.late_blocks.len(), 2);
        assert_eq!(
            engine
                .reserve_blocks(other_address, other.id, &[first, second])?
                .len(),
            2
        );
        assert_eq!(engine.sync_status(tip)?["phase"], "downloading");
        drop(stalled);
        drop(other);
        drop(strong);
        assert!(engine.peers()?["connected"].as_array().unwrap().is_empty());
        assert_eq!(engine.sync_status(tip)?["phase"], "waiting-peers");
        drop(engine);
        std::fs::remove_dir_all(path)?;
        Ok(())
    }
}
