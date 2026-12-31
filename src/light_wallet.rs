//! Local wallet accounting over checked headers and compact block filters.

mod checkpoint;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    Digest, Network, RunResult,
    compact_filter::Filter,
    crypto::{self, SpendingKey},
    header_chain::HeaderChain,
    ledger::Block,
    node::{AvailableCoin, Client, FILTER_PAGE, Status},
    payment::{Plan, Price, Review},
    transaction::{self, Body, Outpoint, Transaction},
    wallet_file,
};

#[derive(Clone, Copy)]
pub enum FilterPolicy {
    RequireTwoNodes,
    TrustConfiguredNode,
}

// Only shared between scans of the same verified branch, peer set and policy
// in one refresh. Disagreements must still trigger a full block check.
#[derive(Default)]
pub(crate) struct SharedFilters {
    agreed: BTreeMap<Digest, Filter>,
    // Untrusted bytes are a single source's response, never an extra vote.
    prefetched: BTreeMap<(Digest, Digest), Vec<u8>>,
}

impl SharedFilters {
    pub(crate) fn prefetch(&mut self, client: &mut Client, ids: &[Digest]) {
        let peer = client.endpoint_id();
        for page in ids.chunks(FILTER_PAGE) {
            let Ok(filters) = client.compact_filters(page) else {
                break;
            };
            for (&id, bytes) in page.iter().zip(filters) {
                if let Some(bytes) = bytes {
                    self.prefetched.insert((peer, id), bytes);
                }
            }
        }
    }

    fn take_page(&mut self, peer: Digest, ids: &[Digest]) -> Option<Vec<Option<Vec<u8>>>> {
        if !ids
            .iter()
            .all(|id| self.prefetched.contains_key(&(peer, *id)))
        {
            return None;
        }
        Some(
            ids.iter()
                .map(|id| self.prefetched.remove(&(peer, *id)))
                .collect(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movement {
    pub id: Digest,
    pub height: u32,
    pub timestamp: u64,
    pub grains: i64,
    pub coinbase: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ConfirmedBalance {
    pub status: Status,
    pub spendable: u64,
    pub immature: u64,
}

#[derive(Clone, Copy)]
struct LocalCoin {
    amount: u64,
    maturity: u32,
}

#[derive(Default)]
struct Undo {
    coins: BTreeMap<Outpoint, Option<LocalCoin>>,
    entries: usize,
}

pub struct WalletScan {
    network: Network,
    owners: BTreeSet<Digest>,
    scanned: Vec<Digest>,
    coins: BTreeMap<Outpoint, LocalCoin>,
    history: Vec<Movement>,
    undo: BTreeMap<u32, Undo>,
}

impl WalletScan {
    pub fn new(network: Network, owners: impl IntoIterator<Item = Digest>) -> Self {
        Self {
            network,
            owners: owners.into_iter().collect(),
            scanned: vec![Block::genesis(network).header.id()],
            coins: BTreeMap::new(),
            history: Vec::new(),
            undo: BTreeMap::new(),
        }
    }

    pub fn synchronize(
        &mut self,
        headers: &HeaderChain,
        clients: &mut [Client],
        policy: FilterPolicy,
        stop: &AtomicBool,
    ) -> RunResult<()> {
        self.scan_batch(headers, clients, policy, stop, u32::MAX, None)
    }

    pub(crate) fn scan_batch(
        &mut self,
        headers: &HeaderChain,
        clients: &mut [Client],
        policy: FilterPolicy,
        stop: &AtomicBool,
        limit: u32,
        mut shared: Option<&mut SharedFilters>,
    ) -> RunResult<()> {
        if headers.tip().network != self.network
            || clients
                .iter()
                .any(|client| client.network() != self.network)
        {
            return Err("wallet-scan-network".into());
        }
        self.rewind(headers);
        if limit == 0 {
            return Ok(());
        }
        let mut height = self.scanned.len() as u32;
        let end = headers.tip().height.min(height.saturating_add(limit - 1));
        let quorum = match policy {
            FilterPolicy::RequireTwoNodes => 2,
            FilterPolicy::TrustConfiguredNode => 1,
        };
        while height <= end {
            if stop.load(Ordering::Relaxed) {
                return Err("wallet-scan-cancelled".into());
            }
            let last = end.min(height.saturating_add(FILTER_PAGE as u32 - 1));
            let ids = (height..=last)
                .map(|height| {
                    headers
                        .head_id(height)
                        .copied()
                        .ok_or("wallet-header-missing")
                })
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(cache) = shared.as_ref()
                && ids.iter().all(|id| cache.agreed.contains_key(id))
            {
                for id in ids {
                    if stop.load(Ordering::Relaxed) {
                        return Err("wallet-scan-cancelled".into());
                    }
                    self.apply_filter(headers, clients, id, &cache.agreed[&id], false)?;
                }
                if last == end {
                    break;
                }
                height = last + 1;
                continue;
            }
            let mut responses = vec![BTreeMap::new(); ids.len()];
            // The two independent sources can answer concurrently. Only the
            // wallet worker merges votes and advances the scan in chain order.
            let mut sources = clients.iter_mut();
            if let Some(first) = sources.next() {
                let second = sources.next();
                std::thread::scope(|scope| {
                    let worker = second.and_then(|client| {
                        let ids = &ids;
                        std::thread::Builder::new()
                            .spawn_scoped(scope, move || {
                                (client.endpoint_id(), client.compact_filters(ids))
                            })
                            .ok()
                    });
                    let cached = shared
                        .as_mut()
                        .and_then(|cache| cache.take_page(first.endpoint_id(), &ids));
                    if let Ok(filters) = cached.map_or_else(|| first.compact_filters(&ids), Ok) {
                        record_filters(&mut responses, first.endpoint_id(), filters);
                    }
                    if let Some(worker) = worker
                        && let Ok((source, Ok(filters))) = worker.join()
                    {
                        record_filters(&mut responses, source, filters);
                    }
                });
            }
            for client in sources {
                if stop.load(Ordering::Relaxed) {
                    return Err("wallet-scan-cancelled".into());
                }
                let Ok(filters) = client.compact_filters(&ids) else {
                    continue;
                };
                record_filters(&mut responses, client.endpoint_id(), filters);
            }
            for (id, votes) in ids.into_iter().zip(responses) {
                if stop.load(Ordering::Relaxed) {
                    return Err("wallet-scan-cancelled".into());
                }
                let conflicting = votes.len() > 1;
                let (bytes, sources) = votes
                    .into_iter()
                    .next()
                    .ok_or("wallet-filter-unavailable")?;
                if !conflicting && sources.len() < quorum {
                    return Err("wallet-filter-quorum-unavailable".into());
                }
                let filter = Filter::decode(&bytes)?;
                self.apply_filter(headers, clients, id, &filter, conflicting)?;
                if !conflicting && let Some(cache) = shared.as_mut() {
                    cache.agreed.insert(id, filter);
                }
            }
            if last == end {
                break;
            }
            height = last + 1;
        }
        Ok(())
    }

    fn apply_filter(
        &mut self,
        headers: &HeaderChain,
        clients: &mut [Client],
        id: Digest,
        filter: &Filter,
        conflicting: bool,
    ) -> RunResult<()> {
        if conflicting
            || self
                .owners
                .iter()
                .any(|owner| filter.matches_owner(&id, owner))
            || self
                .coins
                .keys()
                .any(|point| filter.matches_spend(&id, point))
        {
            let mut pruned = false;
            let block = clients
                .iter_mut()
                .find_map(|client| match client.public_block(&id) {
                    Ok(block) => Some(block),
                    Err(error) => {
                        pruned |= error
                            .downcast_ref::<crate::node::Rejection>()
                            .is_some_and(|reason| reason.to_string() == "block-pruned");
                        None
                    }
                })
                .ok_or(if pruned {
                    "wallet-history-pruned"
                } else {
                    "wallet-matched-block-unavailable"
                })?;
            headers.verify_body(&block)?;
            self.apply(&block)?;
        }
        self.scanned.push(id);
        Ok(())
    }

    pub fn balance(&self, headers: &HeaderChain) -> RunResult<ConfirmedBalance> {
        let status = self.current(headers)?;
        let mut spendable = 0;
        let mut immature = 0;
        for coin in self.coins.values() {
            let total = if coin.maturity <= status.height.saturating_add(1) {
                &mut spendable
            } else {
                &mut immature
            };
            *total = transaction::add_amount(*total, coin.amount)?;
        }
        Ok(ConfirmedBalance {
            status,
            spendable,
            immature,
        })
    }

    pub fn history(&self, headers: &HeaderChain) -> RunResult<&[Movement]> {
        self.current(headers)?;
        Ok(&self.history)
    }

    pub fn prepare(
        &self,
        headers: &HeaderChain,
        sender: Digest,
        recipient: Digest,
        amount: u64,
        fee: u64,
    ) -> RunResult<LocalDraft> {
        self.prepare_priced(headers, sender, recipient, Some(amount), Price::Fee(fee))
    }

    pub(crate) fn spendable_coins_excluding(
        &self,
        headers: &HeaderChain,
        reserved: &BTreeSet<Outpoint>,
    ) -> RunResult<Vec<AvailableCoin>> {
        let status = self.current(headers)?;
        let mut coins: Vec<_> = self
            .coins
            .iter()
            .filter(|(point, coin)| {
                coin.maturity <= status.height.saturating_add(1) && !reserved.contains(point)
            })
            .map(|(point, coin)| AvailableCoin {
                point: *point,
                amount: coin.amount,
            })
            .collect();
        coins.sort_unstable_by(|a, b| b.amount.cmp(&a.amount).then_with(|| a.point.cmp(&b.point)));
        coins.truncate(transaction::MAX_ITEMS);
        Ok(coins)
    }

    pub(crate) fn prepare_priced(
        &self,
        headers: &HeaderChain,
        sender: Digest,
        recipient: Digest,
        amount: Option<u64>,
        price: Price,
    ) -> RunResult<LocalDraft> {
        self.prepare_priced_excluding(
            headers,
            sender,
            Plan::single(recipient, amount),
            price,
            &BTreeSet::new(),
        )
    }

    pub fn prepare_many(
        &self,
        headers: &HeaderChain,
        sender: Digest,
        mut outputs: Vec<transaction::Output>,
        fee: u64,
    ) -> RunResult<LocalDraft> {
        if outputs.len() < 2 || outputs.len() > transaction::MAX_OUTPUTS {
            return Err("payment-recipients".into());
        }
        let first = outputs.remove(0);
        self.prepare_priced_excluding(
            headers,
            sender,
            Plan {
                recipient: first.owner,
                amount: Some(first.amount),
                additional: outputs,
            },
            Price::Fee(fee),
            &BTreeSet::new(),
        )
    }

    pub(crate) fn prepare_priced_excluding(
        &self,
        headers: &HeaderChain,
        sender: Digest,
        plan: Plan,
        price: Price,
        reserved: &BTreeSet<Outpoint>,
    ) -> RunResult<LocalDraft> {
        let status = self.current(headers)?;
        if self.owners.len() != 1 || !self.owners.contains(&sender) {
            return Err("wallet-payment-owner".into());
        }
        let coins = self.spendable_coins_excluding(headers, reserved)?;
        let (count, amount, fee, change) = plan.quote(&coins, price)?;
        let inputs = coins[..count].iter().map(|coin| coin.point).collect();
        let (outputs, review) = plan.finish(self.network, sender, count, amount, fee, change)?;
        let body = Body {
            network: self.network,
            height: 0,
            extra: 0,
            inputs,
            outputs,
        };
        if fee < body.signed_len().div_ceil(1024) as u64 {
            return Err("mempool-fee".into());
        }
        Ok(LocalDraft {
            status,
            body,
            review,
        })
    }

    pub(crate) fn scanned_height(&self) -> u32 {
        self.scanned.len().saturating_sub(1) as u32
    }

    pub(crate) fn scanned_tip(&self) -> Digest {
        self.scanned[self.scanned.len() - 1]
    }

    pub(crate) fn reserved_by(
        &self,
        headers: &HeaderChain,
        points: &BTreeSet<Outpoint>,
    ) -> RunResult<u64> {
        let spend_height = self.current(headers)?.height.saturating_add(1);
        points
            .iter()
            .try_fold(0, |total, point| {
                transaction::add_amount(
                    total,
                    self.coins
                        .get(point)
                        .filter(|coin| coin.maturity <= spend_height)
                        .map_or(0, |coin| coin.amount),
                )
            })
            .map_err(Into::into)
    }

    pub(crate) fn observed_pending(
        &self,
        headers: &HeaderChain,
        tx: &Transaction,
        owner: Digest,
    ) -> RunResult<Option<(i64, Vec<Outpoint>)>> {
        let height = self.current(headers)?.height.saturating_add(1);
        let incoming = tx
            .body()
            .outputs
            .iter()
            .filter(|out| out.owner == owner)
            .try_fold(0, |sum, out| transaction::add_amount(sum, out.amount))?;
        let mut spent = Vec::new();
        let mut outgoing = 0;
        for (index, point) in tx.body().inputs.iter().enumerate() {
            if let Some(coin) = self.coins.get(point) {
                if coin.maturity > height || tx.verify_input(index, &owner).is_err() {
                    return Ok(None);
                }
                outgoing = transaction::add_amount(outgoing, coin.amount)?;
                spent.push(*point);
            }
        }
        Ok((incoming != 0 || outgoing != 0).then_some((incoming as i64 - outgoing as i64, spent)))
    }

    pub(crate) fn pending_debit(&self, tx: &Transaction, owner: Digest) -> RunResult<Option<i128>> {
        let mut inputs = 0;
        for point in &tx.body().inputs {
            let Some(coin) = self.coins.get(point) else {
                return Ok(None);
            };
            inputs = transaction::add_amount(inputs, coin.amount)?;
        }
        let change = tx
            .body()
            .outputs
            .iter()
            .filter(|output| output.owner == owner)
            .try_fold(0, |total, output| {
                transaction::add_amount(total, output.amount)
            })?;
        Ok(Some(i128::from(inputs) - i128::from(change)))
    }

    fn current(&self, headers: &HeaderChain) -> RunResult<Status> {
        let header = headers.tip();
        let tip = *headers
            .head_id(header.height)
            .ok_or("wallet-header-missing")?;
        if self.scanned.len() != header.height as usize + 1 || self.scanned.last() != Some(&tip) {
            return Err("wallet-scan-incomplete".into());
        }
        Ok(Status {
            height: header.height,
            tip,
        })
    }

    pub(crate) fn rewind(&mut self, headers: &HeaderChain) {
        while let Some((index, id)) = self.scanned.iter().enumerate().next_back() {
            if index == 0 || headers.head_id(index as u32) == Some(id) {
                break;
            }
            self.scanned.pop();
            if let Some(undo) = self.undo.remove(&(index as u32)) {
                self.rollback(undo);
            }
        }
    }

    fn rollback(&mut self, undo: Undo) {
        self.history.truncate(undo.entries);
        for (point, previous) in undo.coins {
            if let Some(previous) = previous {
                self.coins.insert(point, previous);
            } else {
                self.coins.remove(&point);
            }
        }
    }

    fn apply(&mut self, block: &Block) -> RunResult<()> {
        let mut undo = Undo {
            entries: self.history.len(),
            ..Undo::default()
        };
        if let Err(error) = self.apply_inner(block, &mut undo) {
            self.rollback(undo);
            return Err(error);
        }
        if !undo.coins.is_empty() {
            self.undo.insert(block.header.height, undo);
        }
        Ok(())
    }

    fn apply_inner(&mut self, block: &Block, undo: &mut Undo) -> RunResult<()> {
        let height = block.header.height;
        for tx in block.transactions() {
            let mut delta = 0i64;
            let mut relevant = false;
            for point in &tx.body().inputs {
                if let Some(previous) = self.coins.remove(point) {
                    undo.coins.entry(*point).or_insert(Some(previous));
                    delta = delta
                        .checked_sub(previous.amount as i64)
                        .ok_or("wallet-movement-range")?;
                    relevant = true;
                }
            }
            let id = tx.id();
            let coinbase = tx.body().is_coinbase();
            let maturity = if coinbase {
                height
                    .checked_add(self.network.maturity())
                    .ok_or("wallet-maturity-range")?
            } else {
                height
            };
            for (index, output) in tx.body().outputs.iter().enumerate() {
                if output.amount > 0 && self.owners.contains(&output.owner) {
                    let point = Outpoint {
                        txid: id,
                        index: index as u32,
                    };
                    if self.coins.contains_key(&point) {
                        return Err("wallet-duplicate-output".into());
                    }
                    undo.coins.entry(point).or_insert(None);
                    self.coins.insert(
                        point,
                        LocalCoin {
                            amount: output.amount,
                            maturity,
                        },
                    );
                    delta = delta
                        .checked_add(output.amount as i64)
                        .ok_or("wallet-movement-range")?;
                    relevant = true;
                }
            }
            if relevant {
                self.history.push(Movement {
                    id,
                    height,
                    timestamp: block.header.time,
                    grains: delta,
                    coinbase,
                });
            }
        }
        Ok(())
    }
}

pub struct LocalDraft {
    status: Status,
    body: Body,
    review: Review,
}

fn record_filters(
    responses: &mut [BTreeMap<Vec<u8>, BTreeSet<Digest>>],
    source: Digest,
    filters: Vec<Option<Vec<u8>>>,
) {
    for (votes, filter) in responses.iter_mut().zip(filters) {
        if let Some(bytes) = filter {
            votes.entry(bytes).or_default().insert(source);
        }
    }
}

impl LocalDraft {
    pub(crate) fn conflicts_with(&self, reserved: &BTreeSet<Outpoint>) -> bool {
        self.body
            .inputs
            .iter()
            .any(|point| reserved.contains(point))
    }

    pub fn review(&self) -> Review {
        self.review
    }

    /// Persist the signed bytes once, before broadcasting the reviewed transaction.
    pub fn authorize(
        self,
        headers: &HeaderChain,
        key: &SpendingKey,
        outbox: &Path,
    ) -> RunResult<Transaction> {
        let transaction = self.sign(headers, key)?;
        wallet_file::publish(outbox, &transaction.encode())?;
        Ok(transaction)
    }

    pub(crate) fn sign(self, headers: &HeaderChain, key: &SpendingKey) -> RunResult<Transaction> {
        if headers.tip().id() != self.status.tip
            || crypto::owner(self.review.network, &key.public_key()) != self.review.sender
        {
            return Err("wallet-payment-context-changed".into());
        }
        let keys = vec![key; self.body.inputs.len()];
        Ok(Transaction::authorize(self.body, &keys)?)
    }
}
