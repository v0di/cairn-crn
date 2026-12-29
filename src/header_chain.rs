//! Lightweight verification of header ancestry and work.
//!
//! Headers commit to a block body. They do not prove that body obeys the UTXO rules.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};

use num_bigint::BigUint;

use crate::{
    Digest, Network, Result,
    ledger::{self, Block},
    miner_cache::HeaderCache,
    node::Client,
    pow::{self, HEADER_BYTES, Header, VerifiedHeader, Verifier},
    require,
    transport::Service,
    wallet_cache::{HEADER_CACHE_LIMIT, WalletCache},
};

const SIDE_HEADER_LIMIT: usize = 4096;
pub(crate) const CHECKPOINT_HEIGHT_LIMIT: u32 = (HEADER_CACHE_LIMIT / HEADER_BYTES) as u32;

struct Entry {
    header: Header,
    work: BigUint,
}

pub struct HeaderChain {
    entries: BTreeMap<Digest, Entry>,
    active: Vec<Digest>,
    tip: Header,
    verifier: Option<Verifier>,
    // Reuse the second scratch area during catch-up rather than allocating
    // and zeroing another 64 MiB for every page.
    secondary: Option<Verifier>,
}

impl HeaderChain {
    pub fn new(network: Network) -> Result<Self> {
        let tip = Block::genesis(network).header;
        let id = tip.id();
        let work = pow::work(&tip.target)?;
        Ok(Self {
            entries: BTreeMap::from([(
                id,
                Entry {
                    work,
                    header: tip.clone(),
                },
            )]),
            active: vec![id],
            tip,
            verifier: None,
            secondary: None,
        })
    }

    pub fn tip(&self) -> &Header {
        &self.tip
    }

    pub(crate) fn finish_catch_up(&mut self) {
        self.secondary = None;
    }

    pub fn head(&self, height: u32) -> Option<&Header> {
        self.head_id(height)
            .and_then(|id| self.entries.get(id))
            .map(|entry| &entry.header)
    }

    pub(crate) fn head_id(&self, height: u32) -> Option<&Digest> {
        self.active.get(height as usize)
    }

    pub(crate) fn has_more_work_than(&self, other: &Self) -> bool {
        self.entries[self.active.last().expect("genesis header")].work
            > other.entries[other.active.last().expect("genesis header")].work
    }

    pub(crate) fn extension_from_tip(&self, client: &mut Client) -> crate::RunResult<Vec<Header>> {
        let page = self.request_page(client, None)?;
        Ok(
            if page
                .first()
                .is_some_and(|head| self.active.last() == Some(&head.parent))
            {
                page
            } else {
                Vec::new()
            },
        )
    }

    pub fn contains(&self, id: &Digest) -> bool {
        self.entries.contains_key(id)
    }

    pub(crate) fn contains_at(&self, id: &Digest, height: u32) -> bool {
        self.entries
            .get(id)
            .is_some_and(|entry| entry.header.height == height)
    }

    pub fn locators(&self, from: Option<Digest>) -> Result<Vec<Digest>> {
        let mut fork = from.unwrap_or(self.active[self.active.len() - 1]);
        let mut branch = Vec::new();
        let common = loop {
            let header = &self.entries.get(&fork).ok_or("unknown-header")?.header;
            if self.active.get(header.height as usize) == Some(&fork) {
                break header.height;
            }
            if branch.is_empty() {
                branch.push(fork);
            }
            fork = header.parent;
        };
        let mut height = common as usize;
        let mut distance = 1;
        while height > 0 && branch.len() < 23 {
            branch.push(self.active[height]);
            height = height.saturating_sub(distance);
            distance *= 2;
        }
        branch.push(self.active[0]);
        Ok(branch)
    }

    pub fn check_next(&self, header: &Header, clock: u64) -> Result<()> {
        let parent = self.entries.get(&header.parent).ok_or("unknown-parent")?;
        require(header.network == self.tip.network, "block-network")?;
        require(
            parent.header.height.checked_add(1) == Some(header.height),
            "block-height",
        )?;
        require(
            header.target
                == ledger::target_for(header.network, parent.header.height, parent.header.time),
            "difficulty",
        )?;
        let mut entry = parent;
        let mut times = [0; 11];
        let mut count = 0;
        for time in &mut times {
            *time = entry.header.time;
            count += 1;
            if entry.header.height == 0 || count == 11 {
                break;
            }
            entry = self
                .entries
                .get(&entry.header.parent)
                .ok_or("unknown-parent")?;
        }
        ledger::check_header_time(header.time, &mut times[..count], clock)
    }

    pub fn accept(&mut self, header: Header, clock: u64) -> Result<bool> {
        self.accept_header(header, clock, true)
    }

    fn accept_header(&mut self, header: Header, clock: u64, verify_proof: bool) -> Result<bool> {
        let id = header.id();
        if self.entries.contains_key(&id) {
            return Ok(false);
        }
        self.check_next(&header, clock)?;
        let tip_id = self.active[self.active.len() - 1];
        if header.parent != tip_id {
            require(
                self.entries.len() - self.active.len() < SIDE_HEADER_LIMIT,
                "header-fork-budget",
            )?;
        }
        let work = &self.entries[&header.parent].work + pow::work(&header.target)?;
        if verify_proof {
            if self.verifier.is_none() {
                self.verifier = Some(Verifier::new()?);
            }
            self.verifier
                .as_mut()
                .ok_or("verifier-unavailable")?
                .verify(&header)?;
        }
        let better = work > self.entries[&tip_id].work;
        self.entries.insert(
            id,
            Entry {
                header: header.clone(),
                work,
            },
        );
        if better {
            if header.parent == tip_id {
                self.active.push(id);
                self.tip = header;
                return Ok(true);
            }
            let mut attach = vec![id];
            let mut parent = header.parent;
            let common = loop {
                let previous = &self.entries[&parent].header;
                if self.active.get(previous.height as usize) == Some(&parent) {
                    break previous.height as usize;
                }
                attach.push(parent);
                parent = previous.parent;
            };
            self.active.truncate(common + 1);
            self.active.extend(attach.into_iter().rev());
            self.tip = header;
        }
        Ok(better)
    }

    pub(crate) fn restore_wallet_checkpoint(
        network: Network,
        cache: &WalletCache,
    ) -> crate::RunResult<Self> {
        Self::restore_authenticated(network, &cache.headers()?)
    }

    pub(crate) fn restore_miner_checkpoint(
        network: Network,
        cache: &HeaderCache,
    ) -> crate::RunResult<Self> {
        Self::restore_authenticated(network, &cache.read()?)
    }

    // Only locally authenticated bytes can reuse previous proof checks.
    fn restore_authenticated(network: Network, bytes: &[u8]) -> crate::RunResult<Self> {
        let (headers, trailing) = bytes.as_chunks::<HEADER_BYTES>();
        require(trailing.is_empty(), "header-cache-size")?;
        let mut chain = Self::new(network)?;
        let clock = crate::now();
        for encoded in headers {
            let header = Header::decode(encoded)?;
            require(
                chain.active.last() == Some(&header.parent),
                "header-cache-ancestry",
            )?;
            chain.accept_header(header, clock, false)?;
        }
        Ok(chain)
    }

    pub(crate) fn save_wallet_checkpoint(&self, cache: &WalletCache) -> crate::RunResult<()> {
        cache.save_headers(self.encode_checkpoint()?)
    }

    pub(crate) fn save_miner_checkpoint(&self, cache: &HeaderCache) -> crate::RunResult<()> {
        cache.write(self.encode_checkpoint()?)
    }

    fn encode_checkpoint(&self) -> crate::RunResult<Vec<u8>> {
        let height = self.tip.height.min(CHECKPOINT_HEIGHT_LIMIT);
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(height as usize * HEADER_BYTES)?;
        for id in self.active.iter().skip(1).take(height as usize) {
            bytes.extend_from_slice(&self.entries[id].header.encode());
        }
        Ok(bytes)
    }

    pub fn verify_body(&self, block: &Block) -> Result<()> {
        require(
            self.head(block.header.height) == Some(&block.header),
            "block-not-on-verified-chain",
        )?;
        block.verify_commitment()
    }

    /// Derive chainwork from the supplied headers. A remote status is only a
    /// consistency check for an empty page, and never affects chain selection.
    pub fn synchronize(&mut self, client: &mut Client, stop: &AtomicBool) -> crate::RunResult<()> {
        let mut cursor = None;
        let mut pending = VecDeque::new();
        loop {
            cursor = self.synchronize_page(client, cursor, stop, &mut pending, usize::MAX)?;
            if cursor.is_none() {
                self.finish_catch_up();
                return Ok(());
            }
        }
    }

    pub(crate) fn synchronize_page(
        &mut self,
        client: &mut Client,
        cursor: Option<Digest>,
        stop: &AtomicBool,
        pending: &mut VecDeque<Header>,
        limit: usize,
    ) -> crate::RunResult<Option<Digest>> {
        self.queue_page(client, cursor, stop, pending)?;
        self.verify_queued(client.service(), cursor, stop, pending, limit)
    }

    pub(crate) fn queue_page(
        &self,
        client: &mut Client,
        cursor: Option<Digest>,
        stop: &AtomicBool,
        pending: &mut VecDeque<Header>,
    ) -> crate::RunResult<()> {
        if stop.load(Ordering::Relaxed) {
            return Err("header-sync-cancelled".into());
        }
        if pending.is_empty() {
            *pending = self.request_page(client, cursor)?.into();
        }
        Ok(())
    }

    pub(crate) fn verify_queued(
        &mut self,
        service: Service,
        cursor: Option<Digest>,
        stop: &AtomicBool,
        pending: &mut VecDeque<Header>,
        limit: usize,
    ) -> crate::RunResult<Option<Digest>> {
        let Some(last) = pending.get(pending.len().min(limit).saturating_sub(1)) else {
            return Ok(None);
        };
        let last = last.id();
        if cursor == Some(last) {
            return Err("headers-page-repeated".into());
        }
        let clock = crate::now();
        let count = pending.len().min(limit);
        if service == Service::WalletSync
            && count >= 4
            && !cfg!(any(target_os = "android", target_os = "ios"))
            && std::thread::available_parallelism().is_ok_and(|n| n.get() >= 4)
        {
            let page: Vec<_> = pending.drain(..count).collect();
            self.accept_wallet_page(&page, clock, stop)?;
            return Ok(Some(last));
        }
        for header in pending.drain(..count) {
            if stop.load(Ordering::Relaxed) {
                return Err("header-sync-cancelled".into());
            }
            self.accept(header, clock)?;
        }
        Ok(Some(last))
    }

    // Proofs are independent. Apply them in ancestry order, with the usual
    // difficulty, timestamp, fork-budget and cumulative-work checks.
    fn accept_wallet_page(&mut self, page: &[Header], clock: u64, stop: &AtomicBool) -> Result<()> {
        let Some(first) = page.iter().position(|header| !self.contains(&header.id())) else {
            return Ok(());
        };
        let page = &page[first..];
        if stop.load(Ordering::Relaxed) {
            return Err("header-sync-cancelled");
        }
        self.check_next(&page[0], clock)?;
        if self.verifier.is_none() {
            self.verifier = Some(Verifier::new()?);
        }
        let primary = self.verifier.as_mut().ok_or("verifier-unavailable")?;
        if page.len() >= 4 && self.secondary.is_none() {
            self.secondary = Verifier::new().ok();
        }
        let proofs = std::thread::scope(|scope| {
            if page.len() >= 4
                && let Some(secondary) = self.secondary.as_mut()
            {
                let (left, right) = page.split_at(page.len().div_ceil(2));
                if let Ok(worker) = std::thread::Builder::new()
                    .spawn_scoped(scope, move || prove_headers(secondary, right, stop))
                {
                    let mut proofs = prove_headers(primary, left, stop);
                    proofs.extend(worker.join().map_err(|_| "header-verifier-thread")?);
                    return Ok(proofs);
                }
            }
            Ok(prove_headers(primary, page, stop))
        })?;
        for (header, proof) in page.iter().zip(proofs) {
            if stop.load(Ordering::Relaxed) {
                return Err("header-sync-cancelled");
            }
            require(proof?.matches(header), "header-proof-mismatch")?;
            self.accept_header(header.clone(), clock, false)?;
        }
        Ok(())
    }

    fn request_page(
        &self,
        client: &mut Client,
        cursor: Option<Digest>,
    ) -> crate::RunResult<Vec<Header>> {
        let locators = self.locators(cursor)?;
        let headers = client.headers(&locators)?;
        let Some(first) = headers.first() else {
            let remote = client.status()?;
            if !self.contains_at(&remote.tip, remote.height) {
                return Err("headers-incomplete".into());
            }
            return Ok(headers);
        };
        if !locators.contains(&first.parent)
            || headers
                .windows(2)
                .any(|pair| pair[0].id() != pair[1].parent)
        {
            return Err("headers-page-continuity".into());
        }
        Ok(headers)
    }
}

fn prove_headers(
    verifier: &mut Verifier,
    page: &[Header],
    stop: &AtomicBool,
) -> Vec<Result<VerifiedHeader>> {
    let mut proofs = Vec::with_capacity(page.len());
    for header in page {
        if stop.load(Ordering::Relaxed) {
            proofs.push(Err("header-sync-cancelled"));
            break;
        }
        let proof = verifier.prove(header);
        let failed = proof.is_err();
        proofs.push(proof);
        if failed {
            break;
        }
    }
    proofs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallet_page_commits_only_the_verified_prefix() {
        let network = Network::Regtest;
        let mut chain = HeaderChain::new(network).unwrap();
        let stop = AtomicBool::new(false);
        let mut next = chain.tip().clone();
        next.parent = next.id();
        next.height += 1;
        next.time += network.block_seconds();
        next.target = ledger::target_for(network, 0, chain.tip().time);
        let first = pow::mine(&next, 1024, 1, pow::MEMORY_KIB, &stop)
            .unwrap()
            .unwrap();
        let mut bad = first.clone();
        bad.height += 1;
        bad.parent = first.id();
        bad.time += network.block_seconds();
        bad.target = [0; 64];
        let page = [first.clone(), bad.clone(), bad.clone(), bad];
        assert_eq!(
            chain.accept_wallet_page(&page, crate::now(), &stop),
            Err("target-range")
        );
        assert_eq!(chain.tip(), &first);
        assert_eq!(chain.active.len(), 2);
        assert_eq!(chain.entries.len(), 2);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            chain.accept_wallet_page(&page, crate::now(), &stop),
            Err("header-sync-cancelled")
        );
        assert_eq!(chain.tip(), &first);
    }
}
