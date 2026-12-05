//! Local wallet accounting over checked headers and compact block filters.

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
    node::{AvailableCoin, Client, Status},
    payment::{Price, Review, quote},
    transaction::{self, Body, Outpoint, Output, Transaction},
    wallet_file,
};

#[derive(Clone, Copy)]
pub enum FilterPolicy {
    RequireTwoNodes,
    TrustConfiguredNode,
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
        if headers.tip().network != self.network
            || clients
                .iter()
                .any(|client| client.network() != self.network)
        {
            return Err("wallet-scan-network".into());
        }
        self.rewind(headers);
        for height in self.scanned.len() as u32..=headers.tip().height {
            if stop.load(Ordering::Relaxed) {
                return Err("wallet-scan-cancelled".into());
            }
            let id = headers.head(height).ok_or("wallet-header-missing")?.id();
            let mut responses: BTreeMap<Vec<u8>, BTreeSet<Digest>> = BTreeMap::new();
            for client in clients.iter_mut() {
                if let Ok(bytes) = client.compact_filter(&id) {
                    responses
                        .entry(bytes)
                        .or_default()
                        .insert(client.endpoint_id());
                }
            }
            let quorum = match policy {
                FilterPolicy::RequireTwoNodes => 2,
                FilterPolicy::TrustConfiguredNode => 1,
            };
            if responses.is_empty() {
                return Err("wallet-filter-unavailable".into());
            }
            let conflicting = responses.len() > 1;
            let (bytes, sources) = responses
                .into_iter()
                .next()
                .ok_or("wallet-filter-unavailable")?;
            if !conflicting && sources.len() < quorum {
                return Err("wallet-filter-quorum-unavailable".into());
            }
            let filter = Filter::decode(&bytes)?;
            let hit = conflicting
                || self
                    .owners
                    .iter()
                    .any(|owner| filter.matches_owner(&id, owner))
                || self
                    .coins
                    .keys()
                    .any(|point| filter.matches_spend(&id, point));
            if hit {
                let block = clients
                    .iter_mut()
                    .find_map(|client| client.public_block(&id).ok())
                    .ok_or("wallet-matched-block-unavailable")?;
                headers.verify_body(&block)?;
                self.apply(&block)?;
            }
            self.scanned.push(id);
        }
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
        let status = self.current(headers)?;
        if self.owners.len() != 1 || !self.owners.contains(&sender) {
            return Err("wallet-payment-owner".into());
        }
        let mut coins: Vec<_> = self
            .coins
            .iter()
            .filter(|(_, coin)| coin.maturity <= status.height.saturating_add(1))
            .map(|(point, coin)| AvailableCoin {
                point: *point,
                amount: coin.amount,
            })
            .collect();
        coins.sort_unstable_by(|a, b| b.amount.cmp(&a.amount).then_with(|| a.point.cmp(&b.point)));
        coins.truncate(transaction::MAX_ITEMS);
        let (count, amount, fee, change) = quote(&coins, Some(amount), Price::Fee(fee))?;
        let inputs = coins[..count].iter().map(|coin| coin.point).collect();
        let mut outputs = vec![Output {
            amount,
            owner: recipient,
        }];
        if change > 0 {
            outputs.push(Output {
                amount: change,
                owner: sender,
            });
        }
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
            review: Review {
                network: self.network,
                sender,
                recipient,
                amount,
                fee,
                total: transaction::add_amount(amount, fee)?,
                input_count: count,
            },
        })
    }

    fn current(&self, headers: &HeaderChain) -> RunResult<Status> {
        let header = headers.tip();
        let tip = header.id();
        if self.scanned.len() != header.height as usize + 1 || self.scanned.last() != Some(&tip) {
            return Err("wallet-scan-incomplete".into());
        }
        Ok(Status {
            height: header.height,
            tip,
        })
    }

    fn rewind(&mut self, headers: &HeaderChain) {
        while let Some((index, id)) = self.scanned.iter().enumerate().next_back() {
            if index == 0
                || headers
                    .head(index as u32)
                    .is_some_and(|header| header.id() == *id)
            {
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

impl LocalDraft {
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
        if headers.tip().id() != self.status.tip
            || crypto::owner(self.review.network, &key.public_key()) != self.review.sender
        {
            return Err("wallet-payment-context-changed".into());
        }
        let keys = vec![key; self.body.inputs.len()];
        let transaction = Transaction::authorize(self.body, &keys)?;
        wallet_file::publish(outbox, &transaction.encode())?;
        Ok(transaction)
    }
}
