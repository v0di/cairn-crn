use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

use super::outbox::{self, Pending};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Digest, Network, RunResult, crypto,
    header_chain::{CHECKPOINT_HEIGHT_LIMIT, HeaderChain},
    light_wallet::{FilterPolicy, LocalDraft, SharedFilters, WalletScan},
    node::{Client, Peer, Status},
    pow::Header,
    service_discovery,
    traffic::Traffic,
    transaction::{self, Outpoint},
    transport::Service,
    wallet_cache::WalletCache,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mode {
    #[default]
    Authorized,
    Public,
    Trusted,
}

impl Mode {
    pub(super) fn from_request(value: &Value) -> RunResult<Self> {
        match value.as_str() {
            Some("public") => Ok(Self::Public),
            Some("trusted") => Ok(Self::Trusted),
            Some("authorized") => Ok(Self::Authorized),
            None if value.is_null() => Ok(Self::Authorized),
            _ => Err("wallet-connection-mode".into()),
        }
    }

    pub(super) fn enabled(self) -> bool {
        self != Self::Authorized
    }
}

struct PendingFeed {
    revision: Digest,
    entries: BTreeMap<Digest, (i64, Vec<Outpoint>)>,
}

type Sessions = Vec<(Peer, Client)>;

pub(super) struct PublicWallet {
    mode: Mode,
    peers: Vec<Peer>,
    identity: ScanIdentity,
    pub(super) headers: HeaderChain,
    pub(super) scan: WalletScan,
    background: VecDeque<(ScanIdentity, WalletScan)>,
    background_catching_up: bool,
    // In-memory high-water marks only. Never persist notification history.
    notified: BTreeMap<ScanIdentity, u32>,
    retained_headers: Option<HeaderChain>,
    checkpoint_probes: BTreeSet<Digest>,
    restored_scan: Option<WalletScan>,
    saved_scan: Option<Digest>,
    complete_scan_attempted: bool,
    scan_checkpoint_after: Option<Instant>,
    cursors: BTreeMap<Digest, Digest>,
    pages: BTreeMap<Digest, VecDeque<Header>>,
    saved_header: Option<(u32, Digest)>,
    checkpoint_after: Option<Instant>,
    pub(super) draft: Option<LocalDraft>,
    ready: bool,
    wallet_ready: bool,
    issue: Option<&'static str>,
    sessions: Sessions,
    discovery: service_discovery::Resolver,
    discover_after: Option<Instant>,
    next_seed: usize,
    scan_trust: Option<Digest>,
    feeds: BTreeMap<Digest, PendingFeed>,
    reported: BTreeMap<Digest, (i64, u64)>,
    pub(super) reserved: BTreeSet<Outpoint>,
    incoming: Option<u64>,
    live: bool,
    cache_attached: bool,
    wait_revision: Option<(Digest, Digest)>,
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct ScanIdentity {
    pub(super) wallet: String,
    pub(super) reference: String,
    pub(super) owner: Digest,
}

impl PublicWallet {
    pub(super) fn new(
        network: Network,
        mode: Mode,
        peers: Vec<Peer>,
        identity: ScanIdentity,
        cache: Option<&WalletCache>,
    ) -> RunResult<Self> {
        let headers = HeaderChain::new(network)?;
        let scan_trust = (mode == Mode::Trusted).then(|| {
            if peers.len() == 1 {
                return peers[0].id;
            }
            // All members were explicitly configured in single-source trust mode.
            // Changing the set invalidates cached filters learned under that policy.
            let ids: Vec<_> = peers
                .iter()
                .map(|peer| peer.id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .flatten()
                .collect();
            crypto::hash(36, &[b"wallet/trusted-scan-sources-v1", &ids])
        });
        let scan = WalletScan::new(network, [identity.owner]);
        let mut wallet = Self {
            mode,
            peers,
            identity,
            headers,
            scan,
            background: VecDeque::new(),
            background_catching_up: false,
            notified: BTreeMap::new(),
            retained_headers: None,
            checkpoint_probes: BTreeSet::new(),
            restored_scan: None,
            saved_scan: None,
            complete_scan_attempted: false,
            scan_checkpoint_after: None,
            cursors: BTreeMap::new(),
            pages: BTreeMap::new(),
            saved_header: None,
            checkpoint_after: None,
            draft: None,
            ready: false,
            wallet_ready: false,
            issue: None,
            sessions: Vec::new(),
            discovery: service_discovery::Resolver::new(network, Service::WalletSync),
            discover_after: None,
            next_seed: 0,
            scan_trust,
            feeds: BTreeMap::new(),
            reported: BTreeMap::new(),
            reserved: BTreeSet::new(),
            incoming: None,
            live: false,
            cache_attached: false,
            wait_revision: None,
        };
        if let Some(cache) = cache {
            wallet.attach_cache(cache);
        }
        Ok(wallet)
    }

    pub(super) fn identity(&self) -> &ScanIdentity {
        &self.identity
    }

    pub(super) fn matches(&self, mode: Mode, peers: &[Peer], identity: &ScanIdentity) -> bool {
        self.same_connection(mode, peers) && self.identity() == identity
    }

    pub(super) fn same_connection(&self, mode: Mode, peers: &[Peer]) -> bool {
        self.mode == mode && self.peers == peers
    }

    pub(super) fn select(&mut self, identity: ScanIdentity) {
        if self.identity == identity {
            return;
        }
        self.lock();
        let scan = self
            .background
            .iter()
            .position(|(id, _)| id == &identity)
            .and_then(|index| self.background.remove(index))
            .map_or_else(
                || WalletScan::new(self.headers.tip().network, [identity.owner]),
                |(_, scan)| scan,
            );
        let previous = std::mem::replace(&mut self.identity, identity);
        let old_scan = std::mem::replace(&mut self.scan, scan);
        self.background.push_back((previous, old_scan));
        self.ready = false;
        self.issue = None;
        self.restored_scan = None;
        self.saved_scan = None;
        self.saved_header = None;
        self.cache_attached = false;
        self.checkpoint_probes.clear();
        self.complete_scan_attempted = false;
        self.scan_checkpoint_after = None;
        self.checkpoint_after = None;
        self.wait_revision = None;
    }

    pub(super) fn set_background(&mut self, mut saved: BTreeSet<ScanIdentity>) {
        saved.remove(&self.identity);
        self.background.retain(|(id, _)| saved.remove(id));
        for id in saved {
            let scan = WalletScan::new(self.headers.tip().network, [id.owner]);
            self.background.push_back((id, scan));
        }
    }

    pub(super) fn clear_background(&mut self) {
        self.background.clear();
        self.background_catching_up = false;
    }

    pub(super) fn forget(&mut self, wallet: &str) {
        self.background.retain(|(id, _)| id.wallet != wallet);
        self.notified.retain(|id, _| id.wallet != wallet);
    }

    /// Only a fully verified, scanned tip can advance a notification cursor.
    /// The first observation establishes a baseline, including after a cold start.
    pub(super) fn transaction_notice(&mut self, enabled: bool) -> bool {
        if !enabled {
            self.notified.clear();
            return false;
        }
        if !self.ready {
            return false;
        }
        self.notified.retain(|id, _| {
            id == &self.identity || self.background.iter().any(|(saved, _)| saved == id)
        });
        let mut notify = false;
        let scans = std::iter::once((&self.identity, &self.scan))
            .chain(self.background.iter().map(|(id, scan)| (id, scan)));
        for (id, scan) in scans {
            let Ok(history) = scan.history(&self.headers) else {
                continue;
            };
            let height = scan.scanned_height();
            let cursor = self.notified.entry(id.clone()).or_insert(height);
            if height > *cursor {
                notify |= history
                    .iter()
                    .rev()
                    .take_while(|row| row.height > *cursor)
                    .any(|row| !row.coinbase);
                *cursor = height;
            }
        }
        notify
    }

    fn scan_background(
        &mut self,
        clients: &mut [Client],
        policy: FilterPolicy,
        stop: &AtomicBool,
        shared: &mut SharedFilters,
        limit: u32,
    ) {
        self.background_catching_up = false;
        // One bounded turn per refresh. Rotate even on a missing body so a
        // pruned source cannot prevent another wallet from making progress.
        for _ in 0..self.background.len() {
            let Some((id, mut scan)) = self.background.pop_front() else {
                break;
            };
            scan.rewind(&self.headers);
            let needed = scan.history(&self.headers).is_err();
            if needed {
                self.background_catching_up = scan
                    .scan_batch(&self.headers, clients, policy, stop, limit, Some(shared))
                    .is_ok();
            }
            self.background.push_back((id, scan));
            if needed {
                break;
            }
        }
        self.background_catching_up &= self
            .background
            .iter()
            .any(|(_, scan)| scan.history(&self.headers).is_err());
    }

    pub(super) fn attach_cache(&mut self, cache: &WalletCache) {
        if self.cache_attached {
            return;
        }
        self.cache_attached = true;
        let network = self.headers.tip().network;
        if let Ok(headers) = HeaderChain::restore_wallet_checkpoint(network, cache) {
            let cached_height = headers.tip().height;
            let cached_tip = *headers.head_id(cached_height).expect("cached tip");
            self.saved_header = Some((cached_height, cached_tip));
            if headers.has_more_work_than(&self.headers)
                && self
                    .retained_headers
                    .as_ref()
                    .is_none_or(|retained| headers.has_more_work_than(retained))
            {
                // Keep previous verified work without moving the live scan to a
                // branch the connected endpoints have not shown that they serve.
                self.retained_headers = Some(headers);
            }
        }
        if let Ok(bytes) = cache.scan()
            && let Ok(scan) =
                WalletScan::decode_checkpoint(network, self.identity.owner, self.scan_trust, &bytes)
        {
            self.saved_scan = Some(scan.scanned_tip());
            if scan.scanned_height() > self.scan.scanned_height() {
                self.restored_scan = Some(scan);
            }
        }
    }

    fn resume_checkpoint(&mut self, peer: Peer, remote: Status, client: &mut Client) {
        let Some(retained) = &mut self.retained_headers else {
            return;
        };
        if self.headers.has_more_work_than(retained) {
            self.retained_headers = None;
            return;
        }
        if remote.height < retained.tip().height {
            return;
        }
        let mut page = Vec::new();
        if !retained.contains_at(&remote.tip, remote.height) {
            if !self.checkpoint_probes.insert(peer.id) {
                return;
            }
            page = retained.extension_from_tip(client).unwrap_or_default();
            let Some(first) = page.first() else { return };
            if retained.accept(first.clone(), crate::now()).is_err() {
                return;
            }
        }
        let Some(headers) = self.retained_headers.take() else {
            return;
        };
        self.headers = headers;
        self.scan.rewind(&self.headers);
        self.cursors.clear();
        self.pages.clear();
        if !page.is_empty() {
            self.pages.insert(peer.id, page.into());
        }
    }

    pub(super) fn lock(&mut self) {
        self.draft = None;
        self.wallet_ready = false;
        self.feeds.clear();
        self.reported.clear();
        self.reserved.clear();
        self.incoming = None;
    }

    pub(super) fn sync(&mut self, traffic: &Traffic) -> RunResult<(Peer, Status, Vec<Client>)> {
        let (peer, status, sessions) = self.sync_round(traffic, false, true)?;
        Ok((
            peer,
            status,
            sessions.into_iter().map(|(_, client)| client).collect(),
        ))
    }

    pub(super) fn follow(
        &mut self,
        traffic: &Traffic,
        wait: bool,
        opened: bool,
    ) -> RunResult<(Peer, Status)> {
        let had_session = !self.sessions.is_empty();
        let result = self.sync_round(traffic, wait, opened);
        let (peer, status, sessions) = match result {
            Err(_) if had_session => self.sync_round(traffic, false, opened)?,
            result => result?,
        };
        self.sessions = sessions;
        Ok((peer, status))
    }

    fn sync_round(
        &mut self,
        traffic: &Traffic,
        wait: bool,
        opened: bool,
    ) -> RunResult<(Peer, Status, Sessions)> {
        let burst = wait && self.catching_up() && self.headers.tip().height > 0;
        let header_limit = if burst { 48 } else { 16 };
        // During catch-up advance both cursors at the same pace. Each
        // individual response still uses the usual eight-filter limit.
        let filter_limit = crate::node::FILTER_PAGE as u32 * if burst { 6 } else { 1 };
        let background = wait && !self.background.is_empty();
        let wait =
            wait && self.ready && (!opened || self.wallet_ready) && !self.background_catching_up;
        self.background_catching_up = false;
        self.ready = false;
        self.wallet_ready = false;
        let blocked = self.issue.take().is_some();
        let stop = AtomicBool::new(false);
        let minimum = if self.mode == Mode::Public { 2 } else { 1 };
        let mut sessions = std::mem::take(&mut self.sessions);
        if sessions.is_empty()
            || ((sessions.len() < minimum || blocked)
                && self
                    .discover_after
                    .is_none_or(|after| Instant::now() >= after))
        {
            self.discover_after = Some(Instant::now() + Duration::from_secs(4));
            let count = self.peers.len().min(service_discovery::MAX_CONNECTIONS);
            let seeds: Vec<_> = self
                .peers
                .iter()
                .cycle()
                .skip(self.next_seed)
                .take(count)
                .copied()
                .collect();
            self.next_seed = (self.next_seed + count) % self.peers.len();
            if blocked && sessions.len() == service_discovery::MAX_CONNECTIONS {
                // A full set can still be the wrong set, such as when all
                // current sources pruned a matched block.
                if let Ok(new) = self.discovery.resolve(
                    &seeds,
                    &self.peers,
                    self.mode == Mode::Public,
                    &stop,
                    Some(traffic),
                ) {
                    for (peer, client) in new {
                        if !sessions.iter().any(|(active, _)| {
                            active.id == peer.id || active.endpoint == peer.endpoint
                        }) {
                            sessions.pop();
                            sessions.insert(1, (peer, client));
                        }
                    }
                }
            } else {
                self.discovery.extend(
                    &mut sessions,
                    &seeds,
                    &self.peers,
                    self.mode == Mode::Public,
                    &stop,
                    Some(traffic),
                )?;
            }
        }
        let mut usable = Vec::new();
        let mut reachable = None;
        let mut reports = Vec::new();
        let mut completed = false;
        // Only the primary session waits. Other sources are checked in the same round.
        self.cursors
            .retain(|id, _| sessions.iter().any(|(peer, _)| peer.id == *id));
        self.pages
            .retain(|id, _| sessions.iter().any(|(peer, _)| peer.id == *id));
        self.checkpoint_probes
            .retain(|id| sessions.iter().any(|(peer, _)| peer.id == *id));
        let mut fork_budget = false;
        let mut shared = SharedFilters::default();
        for (index, (peer, mut client)) in sessions.into_iter().enumerate() {
            let known = if wait && index == 0 {
                self.wait_revision
                    .filter(|(id, _)| *id == peer.id)
                    .map(|(_, rev)| rev)
            } else {
                None
            };
            let (remote, revision) = match client.wallet_change(known) {
                Ok((status, revision)) => (status, Some(revision)),
                Err(_) => match client.status() {
                    Ok(status) => (status, None),
                    Err(_) => continue,
                },
            };
            reachable.get_or_insert((peer, remote));
            self.resume_checkpoint(peer, remote, &mut client);
            let cursor = self.cursors.get(&peer.id).copied();
            let page = if self.headers.contains_at(&remote.tip, remote.height) {
                Ok(None)
            } else {
                let pending = self.pages.entry(peer.id).or_default();
                self.headers
                    .queue_page(&mut client, cursor, &stop, pending)
                    .and_then(|()| {
                        // Only prefetch a direct extension of an already scanned prefix.
                        // The scan still consumes the winning, verified IDs in order.
                        let service = client.service();
                        let tip = self.headers.tip();
                        let prefetch = burst
                            && usable.is_empty()
                            && self.scan.scanned_tip() == tip.id()
                            && pending.front().is_some_and(|head| head.parent == tip.id())
                            && pending.len() >= crate::node::FILTER_PAGE;
                        let verify = |chain: &mut HeaderChain, pending: &mut VecDeque<Header>| {
                            chain.verify_queued(service, cursor, &stop, pending, header_limit)
                        };
                        if !prefetch {
                            return verify(&mut self.headers, pending);
                        }
                        let ids: Vec<_> =
                            pending.iter().take(header_limit).map(Header::id).collect();
                        std::thread::scope(|scope| {
                            let worker = std::thread::Builder::new()
                                .spawn_scoped(scope, || shared.prefetch(&mut client, &ids));
                            let result = verify(&mut self.headers, pending);
                            if let Ok(worker) = worker {
                                worker.join().map_err(|_| "wallet-filter-worker")?;
                            }
                            result
                        })
                    })
            };
            match page {
                Ok(Some(last)) => {
                    self.cursors.insert(peer.id, last);
                }
                Ok(None) => {
                    self.cursors.remove(&peer.id);
                    self.pages.remove(&peer.id);
                    completed = true;
                }
                Err(error) => {
                    fork_budget |= error.to_string() == "header-fork-budget";
                    self.cursors.remove(&peer.id);
                    self.pages.remove(&peer.id);
                    continue;
                }
            }
            reports.push((peer, remote, revision));
            usable.push(client);
        }
        let winning = self.headers.tip();
        let winning_id = winning.id();
        let matches_winner = reports
            .iter()
            .copied()
            .find(|(_, status, _)| status.height == winning.height && status.tip == winning_id);
        let (peer, remote) = matches_winner
            .or_else(|| reports.first().copied())
            .map(|(peer, status, _)| (peer, status))
            .or(reachable)
            .ok_or("wallet-public-unavailable")?;
        if self
            .retained_headers
            .as_ref()
            .is_some_and(|retained| self.headers.has_more_work_than(retained))
        {
            self.retained_headers = None;
        }
        if fork_budget && matches_winner.is_none() && self.retained_headers.is_none() {
            // A deep replacement may need more headers than the shared side
            // branch budget. Verify it separately and keep the old work floor.
            let fresh = HeaderChain::new(self.headers.tip().network)?;
            self.retained_headers = Some(std::mem::replace(&mut self.headers, fresh));
            self.cursors.clear();
            self.pages.clear();
            let fresh_scan = WalletScan::new(self.headers.tip().network, [self.identity.owner]);
            let previous = std::mem::replace(&mut self.scan, fresh_scan);
            if self
                .restored_scan
                .as_ref()
                .is_none_or(|cached| cached.scanned_height() < previous.scanned_height())
            {
                self.restored_scan = Some(previous);
            }
            return Ok((
                peer,
                remote,
                reports.into_iter().map(|(p, _, _)| p).zip(usable).collect(),
            ));
        }
        self.live = reports.iter().any(|(_, _, revision)| revision.is_some());
        let policy = match self.mode {
            Mode::Trusted => FilterPolicy::TrustConfiguredNode,
            _ => FilterPolicy::RequireTwoNodes,
        };
        let headers_ready = completed && self.cursors.is_empty();
        if headers_ready {
            self.headers.finish_catch_up();
        }
        if self.restored_scan.as_ref().is_some_and(|scan| {
            self.headers.head_id(scan.scanned_height()) == Some(&scan.scanned_tip())
                || (headers_ready && self.retained_headers.is_none())
        }) && let Some(mut scan) = self.restored_scan.take()
        {
            self.scan.rewind(&self.headers);
            scan.rewind(&self.headers);
            if scan.scanned_height() > self.scan.scanned_height() {
                self.scan = scan;
            }
        }
        let serving_prefix = matches_winner.is_none() && self.node_behind(remote);
        if usable.len() < minimum {
            self.scan.rewind(&self.headers);
            self.issue = Some("wallet-filter-quorum-unavailable");
        } else if headers_ready && matches_winner.is_none() && !serving_prefix {
            self.scan.rewind(&self.headers);
            self.issue = Some("wallet-verified-tip-unavailable");
        } else {
            // The active verified prefix is safe to scan while later headers are pending.
            // Balances and payment operations still wait for the checked, fully scanned tip.
            self.scan.rewind(&self.headers);
            let limit = if serving_prefix {
                filter_limit.min(remote.height.saturating_sub(self.scan.scanned_height()))
            } else {
                filter_limit
            };
            match self.scan.scan_batch(
                &self.headers,
                &mut usable,
                policy,
                &stop,
                limit,
                Some(&mut shared),
            ) {
                Ok(()) if serving_prefix && self.scan.scanned_height() >= remote.height => {
                    self.issue = Some("wallet-node-behind");
                }
                Ok(()) if headers_ready && self.scan.history(&self.headers).is_ok() => {
                    self.ready = self.retained_headers.is_none() && matches_winner.is_some();
                    if self.retained_headers.is_some() {
                        self.issue = Some("wallet-node-behind");
                    }
                }
                Ok(()) => (),
                Err(error) if error.to_string() == "wallet-history-pruned" => {
                    self.issue = Some("wallet-history-pruned");
                }
                Err(_) if headers_ready => self.issue = Some("wallet-filter-scan-unavailable"),
                Err(_) => (), // A source can still be catching up to the verified branch.
            }
        }
        self.wait_revision =
            matches_winner.and_then(|(peer, _, rev)| rev.map(|rev| (peer.id, rev)));
        if self.ready && opened {
            self.update_pending(&reports, &mut usable, minimum);
            self.wallet_ready = true;
        }
        if background
            && (!headers_ready || matches_winner.is_some())
            && self.retained_headers.is_none()
            && usable.len() >= minimum
        {
            self.scan_background(&mut usable, policy, &stop, &mut shared, filter_limit);
        }
        let mut sessions: Sessions = reports
            .into_iter()
            .map(|(peer, _, _)| peer)
            .zip(usable)
            .collect();
        if let Some(active) = sessions.iter().position(|(source, _)| *source == peer) {
            sessions.swap(0, active);
        }
        Ok((peer, remote, sessions))
    }

    fn update_pending(
        &mut self,
        reports: &[(Peer, Status, Option<Digest>)],
        clients: &mut [Client],
        minimum: usize,
    ) {
        let tip = self.headers.tip().id();
        let Ok(history) = self.scan.history(&self.headers) else {
            return;
        };
        self.feeds.retain(|id, feed| {
            reports.iter().any(|(peer, status, rev)| {
                peer.id == *id && status.tip == tip && *rev == Some(feed.revision)
            })
        });
        let mut confirmed = None;
        let mut trusted_feed = None;
        for ((peer, status, revision), client) in reports.iter().zip(clients) {
            let Some(revision) = *revision else { continue };
            if status.tip != tip {
                continue;
            }
            if !self.feeds.contains_key(&peer.id)
                && let Ok(transactions) = client.wallet_pending(revision)
            {
                let confirmed = confirmed.get_or_insert_with(|| {
                    history.iter().map(|row| row.id).collect::<BTreeSet<_>>()
                });
                let entries = transactions
                    .into_iter()
                    .filter(|tx| !confirmed.contains(&tx.id()))
                    .filter_map(|tx| {
                        self.scan
                            .observed_pending(&self.headers, &tx, self.identity.owner)
                            .ok()
                            .flatten()
                            .map(|entry| (tx.id(), entry))
                    })
                    .collect();
                self.feeds
                    .insert(peer.id, PendingFeed { revision, entries });
            }
            if self.mode == Mode::Trusted && self.feeds.contains_key(&peer.id) {
                trusted_feed = Some(peer.id);
                break;
            }
        }
        let previous = std::mem::take(&mut self.reported);
        self.reserved.clear();
        let covered = if self.mode == Mode::Trusted {
            trusted_feed.is_some()
        } else {
            self.feeds.len() >= minimum
        };
        self.incoming = covered.then_some(0);
        if self.incoming.is_none() {
            return;
        }
        let mut votes = BTreeMap::new();
        for (_, feed) in self
            .feeds
            .iter()
            .filter(|(id, _)| trusted_feed.is_none_or(|one| **id == one))
        {
            for (id, entry) in &feed.entries {
                let (count, value) = votes.entry(*id).or_insert((0, entry));
                if *value == entry {
                    *count += 1;
                }
            }
        }
        for (id, (count, (delta, points))) in votes {
            if count < minimum || points.iter().any(|point| self.reserved.contains(point)) {
                continue;
            }
            let time = previous.get(&id).map_or_else(crate::now, |entry| entry.1);
            self.reported.insert(id, (*delta, time));
            self.reserved.extend(points.iter().copied());
            self.incoming = self
                .incoming
                .and_then(|sum| transaction::add_amount(sum, (*delta).max(0) as u64).ok());
        }
    }

    // Fetch details only on demand. Keep the existing encrypted history format
    // and never accept a sender from an unverified block or an unsigned claim.
    pub(super) fn sender(&mut self, id: Digest, height: u32) -> RunResult<transaction::Sender> {
        self.ready()?;
        if height != 0 {
            if !self
                .scan
                .history(&self.headers)?
                .iter()
                .any(|row| row.id == id && row.height == height)
            {
                return Err("sender-unavailable".into());
            }
            let block_id = *self.headers.head_id(height).ok_or("sender-unavailable")?;
            for (_, client) in &mut self.sessions {
                if let Ok(block) = client.public_block(&block_id)
                    && self.headers.verify_body(&block).is_ok()
                    && let Some(tx) = block.transactions().iter().find(|tx| tx.id() == id)
                {
                    tx.verify_template_signatures()?;
                    return Ok(tx.sender());
                }
            }
        } else if self.reported_pending(&id) {
            let mut result = None;
            let mut votes = 0;
            for (peer, client) in &mut self.sessions {
                if let Some(feed) = self.feeds.get(&peer.id)
                    && feed.entries.contains_key(&id)
                    && let Ok(txs) = client.wallet_pending(feed.revision)
                    && let Some(tx) = txs.iter().find(|tx| tx.id() == id)
                    && tx.body().network == self.headers.tip().network
                    && tx.verify_template_signatures().is_ok()
                {
                    let sender = tx.sender();
                    if result.is_some_and(|prior| prior != sender) {
                        return Err("sender-unavailable".into());
                    }
                    result = Some(sender);
                    votes += 1;
                    if votes >= if self.mode == Mode::Public { 2 } else { 1 } {
                        return Ok(sender);
                    }
                }
            }
        }
        Err("sender-unavailable".into())
    }

    pub(super) fn reported_pending(&self, id: &Digest) -> bool {
        self.reported.contains_key(id)
    }

    pub(super) fn revision(&self, pending: &Pending) -> String {
        let mut ids = Vec::new();
        for (id, (_, time)) in &self.reported {
            ids.extend_from_slice(id);
            ids.extend_from_slice(&time.to_be_bytes());
        }
        let outbox = pending.keys().copied().flatten().collect::<Vec<_>>();
        hex::encode(crypto::hash(
            36,
            &[
                &self.headers.tip().id(),
                &self.identity.owner,
                &[u8::from(self.mode == Mode::Trusted)],
                &[u8::from(self.incoming.is_some())],
                &ids,
                &outbox,
            ],
        ))
    }

    pub(super) fn catching_up(&self) -> bool {
        (!self.ready && self.issue.is_none()) || self.background_catching_up
    }

    pub(super) fn remember_checkpoint(&mut self, cache: &WalletCache, remote: Status) {
        let tip = self.headers.tip();
        let height = tip.height.min(CHECKPOINT_HEIGHT_LIMIT);
        let checkpoint_height = self
            .saved_header
            .filter(|(height, id)| self.headers.head_id(*height) == Some(id))
            .map_or(0, |(height, _)| height);
        if self.retained_headers.is_some()
            || height <= checkpoint_height
            || self
                .checkpoint_after
                .is_some_and(|after| Instant::now() < after)
        {
            return;
        }
        let gain = height - checkpoint_height;
        let at_peer_tip = remote.tip == tip.id();
        // Space out large writes during catch-up and ordinary refreshes.
        if gain < (checkpoint_height / 4).max(128)
            && !(at_peer_tip && (checkpoint_height == 0 || gain >= 64))
        {
            return;
        }
        self.write_checkpoint(cache, height);
    }

    pub(super) fn flush_checkpoint(&mut self, cache: &WalletCache) {
        let height = self.headers.tip().height.min(CHECKPOINT_HEIGHT_LIMIT);
        if self.ready
            && self.retained_headers.is_none()
            && height != 0
            && self.saved_header != self.headers.head_id(height).map(|id| (height, *id))
        {
            self.write_checkpoint(cache, height);
        }
    }

    fn write_checkpoint(&mut self, cache: &WalletCache, height: u32) {
        self.checkpoint_after = Some(Instant::now() + Duration::from_secs(60));
        if self.headers.save_wallet_checkpoint(cache).is_ok() {
            self.saved_header = self.headers.head_id(height).map(|id| (height, *id));
        }
    }

    pub(super) fn remember_scan(&mut self, cache: &WalletCache, flush: bool) {
        let tip = self.scan.scanned_tip();
        if self.retained_headers.is_some()
            || self.restored_scan.is_some()
            || self.saved_scan == Some(tip)
            || (self.saved_scan.is_none() && self.scan.scanned_height() == 0)
        {
            return;
        }
        let first_complete = self.ready && !self.complete_scan_attempted;
        let now = Instant::now();
        if !flush && !first_complete && self.scan_checkpoint_after.is_some_and(|after| now < after)
        {
            return;
        }
        self.complete_scan_attempted |= self.ready;
        self.scan_checkpoint_after = Some(now + Duration::from_secs(15));
        if let Ok(bytes) = self.scan.encode_checkpoint(self.scan_trust)
            && cache.save_scan(bytes).is_ok()
        {
            self.saved_scan = Some(tip);
        }
    }

    pub(super) fn ready(&self) -> RunResult<()> {
        if self.wallet_ready {
            Ok(())
        } else {
            Err("wallet-scan-incomplete".into())
        }
    }

    fn node_behind(&self, remote: Status) -> bool {
        remote.height < self.headers.tip().height
            && self.headers.head_id(remote.height) == Some(&remote.tip)
    }

    pub(super) fn progress(&self, remote: Status) -> Value {
        let complete =
            self.ready && self.headers.head_id(self.headers.tip().height) == Some(&remote.tip);
        let verified = self.headers.tip().height;
        let scanned = self.scan.scanned_height();
        let prefix = self.node_behind(remote);
        let previous = self
            .retained_headers
            .as_ref()
            .map(|chain| chain.tip().height)
            .or_else(|| prefix.then_some(verified));
        let synced = self
            .background
            .iter()
            .filter(|(_, scan)| scan.history(&self.headers).is_ok())
            .count();
        json!({"verifiedHeight":if prefix { remote.height } else { verified },
            "scannedHeight":if prefix { scanned.min(remote.height) } else { scanned },
            "previousVerifiedHeight":previous,"complete":complete,
            "backgroundTotal":self.background.len(),"backgroundSynced":if complete {synced} else {0},
            "liveUpdates":self.live,"problem":self.issue})
    }

    pub(super) fn view(&self, address: &str, pending: &Pending) -> RunResult<Value> {
        self.ready()?;
        let balance = self.scan.balance(&self.headers)?;
        let history = self.history(None, pending)?;
        let mut reserved = self.reserved.clone();
        reserved.extend(outbox::reserved(pending));
        let reserved = self.scan.reserved_by(&self.headers, &reserved)?;
        let spendable = balance
            .spendable
            .checked_sub(reserved)
            .ok_or("wallet-reservation-range")?;
        let confirmed = transaction::add_amount(balance.spendable, balance.immature)?;
        Ok(
            json!({"address":address,"height":balance.status.height,"tip":hex::encode(balance.status.tip),"history":history,
            "balance":{"spendable":spendable.to_string(),"immature":balance.immature.to_string(),"reserved":reserved.to_string(),
            "unconfirmed":self.incoming.map(|amount| amount.to_string()),"confirmed":confirmed.to_string()}}),
        )
    }

    pub(super) fn history(
        &self,
        cursor: Option<(u32, Digest)>,
        pending: &Pending,
    ) -> RunResult<Value> {
        self.ready()?;
        const PAGE: usize = 32;
        let history = self.scan.history(&self.headers)?;
        let from = if let Some((height, id)) = cursor {
            history
                .iter()
                .rposition(|row| row.id == id && row.height == height)
                .ok_or("activity-cursor")?
        } else {
            history.len()
        };
        let height = self.headers.tip().height;
        let mut rows = Vec::with_capacity(PAGE);
        if cursor.is_none() {
            for (id, payment) in pending {
                let Some(debit) = self.scan.pending_debit(&payment.tx, self.identity.owner)? else {
                    continue;
                };
                let status = if self.reported_pending(id) {
                    "pending"
                } else {
                    "unknown"
                };
                rows.push(pending_row(*id, -debit, status, payment.time, true));
            }
            rows.extend(
                self.reported
                    .iter()
                    .filter(|(id, _)| !pending.contains_key(*id))
                    .map(|(id, (delta, time))| {
                        pending_row(*id, i128::from(*delta), "pending", *time, false)
                    }),
            );
            rows.sort_unstable_by(|a, b| {
                b["time"]
                    .as_u64()
                    .cmp(&a["time"].as_u64())
                    .then_with(|| a["txid"].as_str().cmp(&b["txid"].as_str()))
            });
        }
        let count = PAGE.min(from);
        for row in history[..from].iter().rev().take(count) {
            let confirmations = height - row.height + 1;
            let status = if row.coinbase && confirmations < self.headers.tip().network.maturity() {
                "immature"
            } else {
                "confirmed"
            };
            rows.push(json!({"txid":hex::encode(row.id),"net":row.grains.to_string(),"time":row.timestamp,
                "height":row.height,"confirmations":confirmations,"coinbase":row.coinbase,"status":status}));
        }
        let next = (from > count).then(|| {
            let row = &history[from - count];
            format!("{}:{}", row.height, hex::encode(row.id))
        });
        Ok(
            json!({"entries":rows,"tip":hex::encode(self.headers.tip().id()),"cursor":next,
            "pendingSupported":self.incoming.is_some()}),
        )
    }
}

fn pending_row(id: Digest, delta: i128, status: &str, time: u64, local: bool) -> Value {
    json!({"txid":hex::encode(id),"net":delta.to_string(),"time":time,"local":local,"height":0,
        "confirmations":0,"coinbase":false,"status":status})
}
