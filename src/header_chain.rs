//! Lightweight verification of header ancestry and work.
//!
//! Headers commit to a block body. They do not prove that body obeys the UTXO rules.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use num_bigint::BigUint;

use crate::{
    Digest, Network, Result,
    ledger::{self, Block},
    node::Client,
    pow::{self, Header, Verifier},
    require,
};

const SIDE_HEADER_LIMIT: usize = 4096;

struct Entry {
    header: Header,
    work: BigUint,
}

pub struct HeaderChain {
    entries: BTreeMap<Digest, Entry>,
    active: Vec<Digest>,
    tip: Header,
    verifier: Option<Verifier>,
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
        })
    }

    pub fn tip(&self) -> &Header {
        &self.tip
    }

    pub fn head(&self, height: u32) -> Option<&Header> {
        self.active
            .get(height as usize)
            .and_then(|id| self.entries.get(id))
            .map(|entry| &entry.header)
    }

    pub fn contains(&self, id: &Digest) -> bool {
        self.entries.contains_key(id)
    }

    pub fn locators(&self, from: Option<Digest>) -> Result<Vec<Digest>> {
        let mut fork = from.unwrap_or_else(|| self.tip.id());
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
        let id = header.id();
        if self.entries.contains_key(&id) {
            return Ok(false);
        }
        self.check_next(&header, clock)?;
        let tip_id = self.tip.id();
        if header.parent != tip_id {
            require(
                self.entries.len() - self.active.len() < SIDE_HEADER_LIMIT,
                "header-fork-budget",
            )?;
        }
        let work = &self.entries[&header.parent].work + pow::work(&header.target)?;
        if self.verifier.is_none() {
            self.verifier = Some(Verifier::new()?);
        }
        self.verifier
            .as_mut()
            .ok_or("verifier-unavailable")?
            .verify(&header)?;
        let better = work > self.entries[&tip_id].work;
        self.entries.insert(
            id,
            Entry {
                header: header.clone(),
                work,
            },
        );
        if better {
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
        loop {
            cursor = self.synchronize_page(client, cursor, stop, usize::MAX)?;
            if cursor.is_none() {
                return Ok(());
            }
        }
    }

    pub(crate) fn synchronize_page(
        &mut self,
        client: &mut Client,
        cursor: Option<Digest>,
        stop: &AtomicBool,
        limit: usize,
    ) -> crate::RunResult<Option<Digest>> {
        if stop.load(Ordering::Relaxed) {
            return Err("header-sync-cancelled".into());
        }
        let locators = self.locators(cursor)?;
        let mut headers = client.headers(&locators)?;
        let Some(first) = headers.first() else {
            let remote = client.status()?;
            if self
                .entries
                .get(&remote.tip)
                .is_none_or(|entry| entry.header.height != remote.height)
            {
                return Err("headers-incomplete".into());
            }
            return Ok(None);
        };
        if !locators.contains(&first.parent)
            || headers
                .windows(2)
                .any(|pair| pair[0].id() != pair[1].parent)
        {
            return Err("headers-page-continuity".into());
        }
        headers.truncate(limit);
        let last = headers.last().ok_or("headers-empty")?.id();
        if cursor == Some(last) {
            return Err("headers-page-repeated".into());
        }
        let clock = crate::now();
        for header in headers {
            if stop.load(Ordering::Relaxed) {
                return Err("header-sync-cancelled".into());
            }
            self.accept(header, clock)?;
        }
        Ok(Some(last))
    }
}
