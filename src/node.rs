use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, TryLockError, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    Digest, Network, Reader,
    chain_index::Movement,
    compact_filter::Filter,
    crypto,
    discovery::{self, Announcement},
    ledger::{Activity, Block, Chain},
    pow::{HEADER_BYTES, Header, VerifiedHeader, Verifier},
    service_discovery::{self, ServiceRecord},
    store::{PrunedStorage, Store},
    template::MiningTemplate,
    traffic::Traffic,
    transaction::{self, Outpoint, Transaction},
    transport::{Channel, Connector, Identity, Listener, Result, Service},
};

const MAX_PEERS: usize = 16;

#[derive(Clone, Copy, Debug)]
pub enum BlockQuery {
    Height(u32),
    Id(Digest),
}

/// A locally stored block with chain membership as of the inspection.
pub struct BlockInspection {
    pub id: Digest,
    pub active: bool,
    pub next: Option<Digest>,
    pub tip_height: u32,
    pub encoded_bytes: usize,
    pub block: Block,
}

const INBOUND_PER_HOST: usize = 4;
const INBOUND_PER_GROUP: usize = 6;
const SCOPED_PEER_RECORDS: usize = 16;
const MAX_REQUESTS: usize = 2048;
const BUSY_RETRY_MS: [u64; 7] = [5, 15, 40, 100, 200, 400, 400];
const MAX_LOCATORS: usize = 24;
const SYNC_PAGE: usize = 16;
const POOL_BYTES: usize = 4 * transaction::MAX_BYTES;
const POOL_COUNT: usize = 512;
const TRANSACTION_PAGE: usize = 64;
pub(crate) const HISTORY_PAGE: usize = 8;
const CONNECT_TIME: Duration = Duration::from_secs(4);
const OK: u8 = 0x80;
const ERROR: u8 = 0x81;
const STATUS: u8 = 1;
const BALANCE: u8 = 2;
const COINS: u8 = 3;
const SUBMIT_TX: u8 = 4;
const NEXT_BLOCKS: u8 = 5;
const BLOCK: u8 = 6;
const TEMPLATE: u8 = 7;
const SUBMIT_BLOCK: u8 = 8;
const INVENTORY: u8 = 9;
const TRANSACTION: u8 = 10;
const TX_STATUS: u8 = 11;
const ADVERTISE: u8 = 12;
const PEERS: u8 = 13;
const SIGNING_PREVOUTS: u8 = 14;
const WALLET_HISTORY: u8 = 15;
const WALLET_SNAPSHOT: u8 = 16;
const HEADERS: u8 = 17;
const COMPACT_FILTER: u8 = 18;
const MINING_TEMPLATE: u8 = 19;
const SERVICE_CATALOG: u8 = 20;
const ADVERTISE_SERVICE: u8 = 21;
const WALLET_CHANGE: u8 = 22;
const WALLET_PENDING: u8 = 23;
const COMPACT_FILTER_BATCH: u8 = 24;
const WALLET_SENDER: u8 = 25;
pub(crate) const FILTER_PAGE: usize = 8;
const _: () =
    assert!(FILTER_PAGE * (4 + crate::compact_filter::MAX_BYTES) < crate::transport::MAX_FRAME);
const WALLET_WAIT: Duration = Duration::from_millis(500);
const WALLET_REQUEST_COST: Duration = Duration::from_millis(45);
const WALLET_BURST: Duration = WALLET_REQUEST_COST.saturating_mul(2 * FILTER_PAGE as u32);
const HEADER_PAGE: u8 = 64;
const RECENT_FILTERS: usize = 64;
const ACTIVITY_PAGE: usize = 32;

// Keep the same sustained charge per filter or request. Let idle time and
// client-side verification earn at most one page of filters and its bodies.
fn wallet_delay(charged_until: &mut Instant, now: Instant, charge: usize) -> Duration {
    *charged_until = (*charged_until).max(now) + WALLET_REQUEST_COST * charge as u32;
    charged_until
        .saturating_duration_since(now)
        .saturating_sub(WALLET_BURST)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub height: u32,
    pub tip: Digest,
}

/// Local operator information, separate from the network status response.
#[derive(Clone)]
pub struct LocalStatus {
    pub status: Status,
    pub pending: usize,
    pub chain_work: String,
    pub next_block_work: String,
    pub peer_count: usize,
    pub peer_sessions: usize,
    /// Live outbound observations for the operator UI. Never used to choose a chain.
    pub sync: PeerSync,
    pub last_peer_check: Option<u64>,
    pub peer_issue: Option<String>,
    pub pruned_storage: Option<PrunedStorage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Balance {
    pub status: Status,
    pub spendable: u64,
    pub immature: u64,
    pub reserved: u64,
    pub incoming: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvailableCoin {
    pub point: Outpoint,
    pub amount: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionStatus {
    Unknown,
    Pending,
    Confirmed(u32),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Peer {
    pub network: Network,
    pub endpoint: SocketAddr,
    pub id: Digest,
}

#[derive(Clone, Copy)]
pub(crate) struct PeerListener {
    pub bound: SocketAddr,
    pub configured: Option<SocketAddr>,
}

impl PeerListener {
    pub(crate) fn reported(self) -> SocketAddr {
        self.configured.unwrap_or_else(|| {
            let ip = match self.bound.ip() {
                IpAddr::V4(ip) if ip.is_unspecified() => std::net::Ipv4Addr::LOCALHOST.into(),
                IpAddr::V6(ip) if ip.is_unspecified() => std::net::Ipv6Addr::LOCALHOST.into(),
                ip => ip,
            };
            SocketAddr::new(ip, self.bound.port())
        })
    }

    fn advertised(self, network: Network, path: discovery::Path) -> Option<SocketAddr> {
        let matches_listener = if self.bound.ip().is_unspecified() {
            self.bound.is_ipv4() == path.local.is_ipv4()
        } else {
            self.bound.ip().to_canonical() == path.local
        };
        if matches_listener {
            let local = SocketAddr::new(path.local, self.bound.port());
            if discovery::scope(network, local).is_some_and(|scope| {
                scope != discovery::Scope::Global && path.carries(network, local)
            }) {
                return Some(local);
            }
        }
        let endpoint = self.configured.or_else(|| {
            (!self.bound.ip().is_unspecified() || matches_listener).then(|| {
                if self.bound.ip().is_unspecified() {
                    SocketAddr::new(path.local, self.bound.port())
                } else {
                    self.bound
                }
            })
        })?;
        path.carries(network, endpoint).then_some(endpoint)
    }
}

#[derive(Default)]
pub struct Admission {
    pub peers: BTreeSet<Digest>,
    pub wallets: BTreeSet<Digest>,
    pub open_peers: bool,
}

/// Operator-managed grants are separate from the local client and CLI admission.
/// A socket is registered under the same lock used to revoke its grant.
type WalletGrants = BTreeMap<Digest, Vec<Weak<TcpStream>>>;

#[derive(Clone, Default)]
pub(crate) struct WalletAccess(Arc<Mutex<WalletGrants>>);

impl WalletAccess {
    pub(crate) fn replace(&self, ids: &BTreeSet<Digest>) -> Result<()> {
        let mut grants = self.0.lock().map_err(|_| "wallet-access-lock")?;
        grants.retain(|id, connections| {
            if ids.contains(id) {
                return true;
            }
            for socket in connections.iter().filter_map(Weak::upgrade) {
                let _ = socket.shutdown(Shutdown::Both);
            }
            false
        });
        for id in ids {
            grants.entry(*id).or_default();
        }
        Ok(())
    }

    fn admit(&self, id: &Digest, socket: &Arc<TcpStream>) -> bool {
        let Ok(mut grants) = self.0.lock() else {
            return false;
        };
        let Some(connections) = grants.get_mut(id) else {
            return false;
        };
        connections.retain(|entry| entry.strong_count() != 0);
        connections.push(Arc::downgrade(socket));
        true
    }
}

/// Public roles are enabled independently by the operator.
#[derive(Clone, Copy, Debug, Default)]
pub struct PublicServices {
    pub wallet_sync: bool,
    pub mining: bool,
}

impl Admission {
    fn allows(&self, service: Service, id: &Digest) -> bool {
        match service {
            Service::Peer => self.open_peers || self.peers.contains(id),
            Service::Wallet => self.wallets.contains(id),
            Service::WalletSync | Service::Mining => false,
        }
    }
}

pub struct Node {
    pub(crate) wallet_access: WalletAccess,
    peer_trust: crate::address_connection::TrustBook,
    peer_issue: Mutex<Option<(SocketAddr, String)>>,
    state: Mutex<State>,
    proofs: Mutex<Verifier>,
    active_peers: Mutex<BTreeMap<Digest, PeerActivity>>,
    last_peer_check: AtomicU64,
    wallet_sessions: AtomicUsize,
    mining_sessions: AtomicUsize,
    service_catalog: Mutex<BTreeMap<Peer, (ServiceRecord, Vec<u8>)>>,
    recent_filters: Mutex<VecDeque<(Digest, Arc<[u8]>)>>,
    traffic: Traffic,
}

struct PeerSession<'a>(&'a AtomicUsize);

impl<'a> PeerSession<'a> {
    fn bounded(count: &'a AtomicUsize, max: usize) -> Result<Self> {
        count
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |active| {
                (active < max).then(|| active + 1)
            })
            .map_err(|_| "service-busy")?;
        Ok(Self(count))
    }
}

impl Drop for PeerSession<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeerSync {
    #[default]
    Unknown,
    Checked,
    Downloading {
        reported_height: Option<u32>,
    },
}

#[derive(Default)]
struct PeerActivity {
    sessions: usize,
    observation: Option<(Instant, PeerSync)>,
}

fn peer_progress(peers: &BTreeMap<Digest, PeerActivity>) -> PeerSync {
    peers
        .values()
        .filter_map(|peer| peer.observation)
        .filter(|(at, _)| at.elapsed() < Duration::from_secs(10))
        .map(|(_, state)| state)
        .max_by_key(|state| match state {
            PeerSync::Unknown => (0, 0),
            PeerSync::Checked => (1, 0),
            PeerSync::Downloading { reported_height } => (2, reported_height.unwrap_or(0)),
        })
        .unwrap_or_default()
}

struct ActivePeer<'a> {
    peers: &'a Mutex<BTreeMap<Digest, PeerActivity>>,
    id: Digest,
    height_sample: Option<(Instant, Option<u32>)>,
}

impl<'a> ActivePeer<'a> {
    fn new(peers: &'a Mutex<BTreeMap<Digest, PeerActivity>>, id: Digest) -> Self {
        peers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .entry(id)
            .or_default()
            .sessions += 1;
        Self {
            peers,
            id,
            height_sample: None,
        }
    }

    fn downloading(&mut self, remote: &mut Client) {
        // A height is an untrusted display hint. Never use it to choose or validate a chain.
        // Bound extra traffic to one status request per five seconds of active catch-up.
        if self
            .height_sample
            .is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5))
        {
            let height = remote.status().ok().map(|status| status.height);
            self.height_sample = Some((Instant::now(), height));
        }
        self.observe(PeerSync::Downloading {
            reported_height: self.height_sample.and_then(|(_, height)| height),
        });
    }

    fn observe(&self, sync: PeerSync) {
        let mut peers = self.peers.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(peer) = peers.get_mut(&self.id) {
            peer.observation = Some((Instant::now(), sync));
        }
    }
}

impl Drop for ActivePeer<'_> {
    fn drop(&mut self) {
        let mut peers = self.peers.lock().unwrap_or_else(|error| error.into_inner());
        if let std::collections::btree_map::Entry::Occupied(mut entry) = peers.entry(self.id) {
            if entry.get().sessions == 1 {
                entry.remove();
            } else {
                let peer = entry.get_mut();
                peer.sessions -= 1;
                peer.observation = None;
            }
        }
    }
}

struct State {
    store: Store,
    pool: Pool,
    peers: BTreeMap<Digest, PeerRecord>,
    snapshot_epoch: [u8; 32],
    wallet_changed: Arc<Condvar>,
    generic_template: Option<CachedTemplate>,
}

struct CachedTemplate {
    tip: Digest,
    pool_revision: u64,
    created: Instant,
    bytes: Vec<u8>,
}

#[derive(Clone)]
struct PeerRecord {
    peer: Peer,
    expires: u64,
    raw: Arc<[u8]>,
}

impl PeerRecord {
    fn new(announcement: Announcement, bytes: &[u8]) -> Self {
        Self {
            peer: announcement.peer,
            expires: announcement.expires,
            raw: bytes.into(),
        }
    }
}

struct Pending {
    raw: Vec<u8>,
    transaction: Transaction,
    fee: u64,
    movements: Vec<Movement>,
    timestamp: u64,
}

#[derive(Default)]
struct Pool {
    entries: BTreeMap<Digest, Pending>,
    reserved: BTreeSet<Outpoint>,
    bytes: usize,
    revision: u64,
}

impl Pool {
    fn accept(&mut self, chain: &Chain, raw: &[u8]) -> Result<Digest> {
        let tx = Transaction::decode(raw)?;
        if tx.body().network != chain.network() {
            return Err("transaction-network".into());
        }
        let id = tx.id();
        if self.entries.contains_key(&id) || chain.confirmed_height(&id)?.is_some() {
            return Ok(id);
        }
        if self.entries.len() >= POOL_COUNT || raw.len() > POOL_BYTES.saturating_sub(self.bytes) {
            return Err("mempool-capacity".into());
        }
        if tx
            .body()
            .inputs
            .iter()
            .any(|point| self.reserved.contains(point))
        {
            return Err("mempool-conflict".into());
        }
        let fee = chain.validate_pending(&tx)?;
        if fee < raw.len().div_ceil(1024) as u64 {
            return Err("mempool-fee".into());
        }
        let movements = chain.pending_movements(&tx)?;
        let timestamp = now()?;
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or("mempool-revision-limit")?;
        self.reserved.extend(tx.body().inputs.iter().copied());
        self.entries.insert(
            id,
            Pending {
                raw: raw.to_vec(),
                transaction: tx,
                fee,
                movements,
                timestamp,
            },
        );
        self.bytes += raw.len();
        Ok(id)
    }

    fn reconcile(&mut self, chain: &Chain) -> Result<()> {
        let mut expired = Vec::new();
        for (id, entry) in &self.entries {
            if !chain.pending_inputs_available(&entry.transaction)? {
                expired.push(*id);
            }
        }
        if !expired.is_empty() {
            self.revision = self
                .revision
                .checked_add(1)
                .ok_or("mempool-revision-limit")?;
        }
        for id in expired {
            self.entries.remove(&id);
        }
        self.bytes = 0;
        self.reserved.clear();
        for entry in self.entries.values() {
            self.bytes += entry.raw.len();
            self.reserved
                .extend(entry.transaction.body().inputs.iter().copied());
        }
        Ok(())
    }

    fn pick(&self) -> Vec<Transaction> {
        let mut ordered: Vec<_> = self.entries.values().collect();
        ordered.sort_unstable_by(|a, b| {
            (u128::from(b.fee) * a.raw.len() as u128)
                .cmp(&(u128::from(a.fee) * b.raw.len() as u128))
                .then_with(|| a.transaction.id().cmp(&b.transaction.id()))
        });
        let mut bytes = 1024;
        let mut signatures = 0;
        let mut picked = Vec::new();
        for entry in ordered {
            let size = entry.raw.len() + 4;
            let inputs = entry.transaction.body().inputs.len();
            if bytes + size <= transaction::MAX_BYTES
                && signatures + inputs <= transaction::MAX_ITEMS
            {
                picked.push(entry.transaction.clone());
                signatures += inputs;
                bytes += size;
            }
        }
        picked
    }
}

impl Node {
    pub fn new(mut store: Store) -> Result<Self> {
        let peer_trust = crate::address_connection::TrustBook::new(
            store.archive_path().with_extension("peer-trust-v1.json"),
        );
        let time = now()?;
        let mut snapshot_epoch = [0; 32];
        getrandom::getrandom(&mut snapshot_epoch).map_err(|_| "os-entropy")?;
        let network = store.chain().network();
        let peers = store
            .peer_records()?
            .into_iter()
            .filter_map(|raw| {
                let announced = discovery::verify(network, &raw, time).ok()?;
                Some((announced.peer.id, PeerRecord::new(announced, &raw)))
            })
            .collect();
        Ok(Self {
            wallet_access: WalletAccess::default(),
            peer_trust,
            peer_issue: Mutex::new(None),
            proofs: Mutex::new(store.take_verifier()?),
            active_peers: Mutex::new(BTreeMap::new()),
            last_peer_check: AtomicU64::new(0),
            wallet_sessions: AtomicUsize::new(0),
            mining_sessions: AtomicUsize::new(0),
            service_catalog: Mutex::new(BTreeMap::new()),
            recent_filters: Mutex::new(VecDeque::new()),
            traffic: Traffic::default(),
            state: Mutex::new(State {
                store,
                pool: Pool::default(),
                peers,
                snapshot_epoch,
                wallet_changed: Arc::new(Condvar::new()),
                generic_template: None,
            }),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| "node-state-lock".into())
    }

    pub fn traffic(&self) -> &Traffic {
        &self.traffic
    }

    pub fn status(&self) -> Result<Status> {
        Ok(self.lock()?.status())
    }

    pub(crate) fn local_status(&self) -> Result<LocalStatus> {
        let (peer_count, peer_sessions, sync) = {
            let peers = self
                .active_peers
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let sync = peer_progress(&peers);
            (
                peers.len(),
                peers.values().map(|peer| peer.sessions).sum(),
                sync,
            )
        };
        let state = try_lock(&self.state)?;
        let chain = state.store.chain();
        let tip = chain.tip();
        let target = crate::ledger::target_for(chain.network(), tip.height, tip.time);
        Ok(LocalStatus {
            status: state.status(),
            pending: state.pool.entries.len(),
            chain_work: chain.chainwork().to_string(),
            next_block_work: crate::pow::work(&target)?.to_string(),
            peer_count,
            peer_sessions,
            sync,
            last_peer_check: std::num::NonZeroU64::new(
                self.last_peer_check.load(Ordering::Relaxed),
            )
            .map(std::num::NonZeroU64::get),
            peer_issue: self.peer_issue.try_lock().ok().and_then(|issue| {
                issue
                    .as_ref()
                    .map(|(endpoint, detail)| format!("{endpoint} · {detail}"))
            }),
            pruned_storage: state.store.pruned_storage(),
        })
    }

    pub(crate) fn inspect_block(&self, query: BlockQuery) -> Result<BlockInspection> {
        let (id, active, next, tip_height, network, bytes) = {
            let state = try_lock(&self.state)?;
            let chain = state.store.chain();
            let id = match query {
                BlockQuery::Height(height) => {
                    chain.active_id(height)?.ok_or("unknown-active-height")?
                }
                BlockQuery::Id(id) => id,
            };
            let active = chain.active_position(&id)?;
            let next = match active.and_then(|height| height.checked_add(1)) {
                Some(height) => chain.active_id(height)?,
                None => None,
            };
            let bytes = if active == Some(0) {
                None
            } else {
                match state.store.required_block(&id) {
                    Ok(bytes) => Some(bytes),
                    Err(error) if error.to_string() == "block-unavailable" => None,
                    Err(error) => return Err(error),
                }
            };
            (id, active, next, chain.tip().height, chain.network(), bytes)
        };
        let (block, encoded_bytes) = match bytes {
            Some(bytes) => (Block::decode(&bytes)?, bytes.len()),
            // Genesis is defined by the network and has no archived body.
            None if active == Some(0) => {
                let genesis = Block::genesis(network);
                let encoded_bytes = genesis.encode().len();
                (genesis, encoded_bytes)
            }
            None => return Err("block-body-unavailable".into()),
        };
        crate::require(block.header.id() == id, "stored-block-id")?;
        block.verify_commitment()?;
        Ok(BlockInspection {
            id,
            active: active.is_some(),
            next,
            tip_height,
            encoded_bytes,
            block,
        })
    }

    pub(crate) fn mining_template(&self, owner: &Digest, extra: u64) -> Result<(Block, u64)> {
        let state = self.lock()?;
        Ok((state.template(owner, extra)?, state.pool.revision))
    }

    pub(crate) fn mining_job_current(&self, parent: Digest, revision: u64) -> Result<bool> {
        let state = self.lock()?;
        Ok(state.store.tip_id() == parent && state.pool.revision == revision)
    }

    pub(crate) fn submit_mined(&self, block: Block) -> Result<Option<bool>> {
        self.validate_and_submit(block)
    }

    pub fn synchronize(&self, remote: &mut Client, stop: &AtomicBool) -> Result<usize> {
        self.sync_round(remote, stop, None)
    }

    fn sync_round(
        &self,
        remote: &mut Client,
        stop: &AtomicBool,
        mut session: Option<&mut ActivePeer<'_>>,
    ) -> Result<usize> {
        if remote.channel.service() != Service::Peer {
            return Err("sync-peer-role".into());
        }
        if self.lock()?.store.chain().network() != remote.network {
            return Err("sync-network".into());
        }
        let mut cursor = remote.block_cursor;
        let mut accepted = 0;
        // A separate pass continues if a long branch requires more than 64 downloads.
        for page in 0..4 {
            if stop.load(Ordering::Relaxed) {
                return Ok(accepted);
            }
            let mut locators = self.lock()?.locators()?;
            if let Some(id) = cursor {
                locators.retain(|old| *old != id);
                locators.insert(0, id);
            }
            let remote_ids = remote.next_blocks(&locators)?;
            if let Some(session) = session.as_deref_mut() {
                if remote_ids.is_empty() {
                    session.observe(PeerSync::Checked);
                } else if page == 0 {
                    session.downloading(remote);
                }
            }
            if remote_ids.is_empty() {
                break;
            }
            for id in remote_ids.iter().copied() {
                if stop.load(Ordering::Relaxed) {
                    return Ok(accepted);
                }
                let known = self.lock()?.store.chain().knows(&id)?;
                if !known {
                    let raw = remote.checked(BLOCK, &id)?;
                    let block = Block::decode(&raw)?;
                    if block.header.id() != id {
                        return Err("sync-unrequested-block".into());
                    }
                    match self.validate_and_submit(block) {
                        Ok(Some(_)) => accepted += 1,
                        Ok(None) => (),
                        Err(error)
                            if error
                                .downcast_ref::<io::Error>()
                                .is_some_and(|error| error.kind() == io::ErrorKind::WouldBlock) =>
                        {
                            remote.block_cursor = cursor;
                            return Ok(accepted);
                        }
                        Err(error) => return Err(error),
                    }
                }
                cursor = Some(id);
            }
            if remote_ids.len() < SYNC_PAGE {
                if let Some(session) = session.as_deref() {
                    session.observe(PeerSync::Checked);
                }
                break;
            }
        }
        remote.block_cursor = cursor;
        if stop.load(Ordering::Relaxed) {
            return Ok(accepted);
        }
        let ids = remote.inventory()?;
        for id in ids {
            if stop.load(Ordering::Relaxed) {
                return Ok(accepted);
            }
            if self.lock()?.pool.entries.contains_key(&id) {
                continue;
            }
            let Ok(raw) = remote.checked(TRANSACTION, &id) else {
                continue;
            };
            let transaction = Transaction::decode(&raw)?;
            if transaction.id() != id {
                return Err("sync-unrequested-transaction".into());
            }
            // Different tips and local mempool policy can make a valid announcement inapplicable.
            let _ = self.lock()?.accept_tx(&raw);
        }
        Ok(accepted)
    }

    pub fn follow(&self, peer: Peer, identity: &Identity, stop: &AtomicBool) {
        self.follow_advertised(peer, identity, None, None, stop, None);
    }

    pub fn follow_network(
        &self,
        configured: &[Peer],
        identity: &Identity,
        address: SocketAddr,
        stop: &AtomicBool,
    ) -> Result<()> {
        self.follow_network_with_services(
            configured,
            identity,
            address,
            PublicServices::default(),
            stop,
        )
    }

    pub fn follow_network_with_services(
        &self,
        configured: &[Peer],
        identity: &Identity,
        address: SocketAddr,
        public: PublicServices,
        stop: &AtomicBool,
    ) -> Result<()> {
        self.follow_listener_with_services(
            configured,
            identity,
            PeerListener {
                bound: address,
                configured: None,
            },
            public,
            stop,
        )
    }

    pub(crate) fn follow_listener_with_services(
        &self,
        configured: &[Peer],
        identity: &Identity,
        listen: PeerListener,
        public: PublicServices,
        stop: &AtomicBool,
    ) -> Result<()> {
        let service_endpoint = listen.reported();
        thread::scope(|scope| {
            let cancel = Arc::new(AtomicBool::new(false));
            let mut running = BTreeMap::<Peer, thread::ScopedJoinHandle<'_, ()>>::new();
            let result = (|| {
                let mut renew_at = 0;
                while !stop.load(Ordering::Relaxed) {
                    running.retain(|_, worker| !worker.is_finished());
                    let time = now()?;
                    if (public.wallet_sync || public.mining)
                        && discovery::scope(identity.network(), service_endpoint).is_some()
                        && time >= renew_at
                    {
                        self.advertised_services(identity, service_endpoint, public, time)?;
                        renew_at = time.saturating_add(600);
                    }
                    let learned: Vec<_> = self
                        .lock()?
                        .peers
                        .values()
                        .filter(|record| record.expires > time)
                        .map(|record| (record.peer, Some(record.expires)))
                        .collect();
                    let mut groups = BTreeMap::<_, u8>::new();
                    for peer in running.keys() {
                        *groups
                            .entry(discovery::address_group(peer.endpoint.ip()))
                            .or_default() += 1;
                    }
                    for (peer, expires) in
                        configured.iter().map(|peer| (*peer, None)).chain(learned)
                    {
                        if running.len() >= MAX_PEERS {
                            break;
                        }
                        if peer.network != identity.network()
                            || peer.id == identity.id()
                            || running.keys().any(|active| {
                                active.endpoint == peer.endpoint
                                    || (peer.id != [0; 64] && active.id == peer.id)
                            })
                        {
                            continue;
                        }
                        let group = groups
                            .entry(discovery::address_group(peer.endpoint.ip()))
                            .or_default();
                        if expires.is_some()
                            && discovery::scope(peer.network, peer.endpoint)
                                == Some(discovery::Scope::Global)
                            && *group >= 2
                        {
                            continue;
                        }
                        *group += 1;
                        let outgoing = Arc::clone(&cancel);
                        let task = thread::Builder::new()
                            .name("cairn-peer".into())
                            .spawn_scoped(scope, move || {
                                self.follow_advertised(
                                    peer,
                                    identity,
                                    Some((listen, public)),
                                    expires,
                                    stop,
                                    Some(outgoing),
                                )
                            })?;
                        running.insert(peer, task);
                    }
                    pause(stop, Duration::from_secs(1));
                }
                Ok(())
            })();
            if result.is_err() {
                stop.store(true, Ordering::Relaxed);
            }
            cancel.store(true, Ordering::Relaxed);
            result
        })
    }

    fn follow_advertised(
        &self,
        peer: Peer,
        identity: &Identity,
        listen: Option<(PeerListener, PublicServices)>,
        expires: Option<u64>,
        stop: &AtomicBool,
        cancel: Option<Arc<AtomicBool>>,
    ) {
        let mut delay = 1;
        let mut last_issue = String::new();
        while !stop.load(Ordering::Relaxed) {
            if expires.is_some_and(|expiry| now().map_or(true, |time| expiry <= time)) {
                break;
            }
            let dial =
                if expires.is_some() && !discovery::reachable_scope(peer.network, peer.endpoint) {
                    Err("peer-announcement-route".into())
                } else {
                    self.dial_peer(peer, identity, expires.is_none(), cancel.clone())
                };
            if expires.is_none() {
                match &dial {
                    Ok(_) => {
                        last_issue.clear();
                        if let Ok(mut issue) = self.peer_issue.lock()
                            && issue
                                .as_ref()
                                .is_some_and(|(address, _)| *address == peer.endpoint)
                        {
                            *issue = None;
                        }
                    }
                    Err(error) => {
                        let message = error.to_string();
                        if last_issue != message {
                            eprintln!("Cairn peer {}: {message}", peer.endpoint);
                            last_issue = message;
                            if let Ok(mut issue) = self.peer_issue.lock() {
                                *issue = Some((peer.endpoint, last_issue.clone()));
                            }
                        }
                    }
                }
            }
            if let Ok(mut client) = dial {
                let mut session = ActivePeer::new(&self.active_peers, client.endpoint_id());
                let mut discover_at = std::time::Instant::now();
                while !stop.load(Ordering::Relaxed) {
                    // Introduce reachable peers before a catch-up round occupies the connection.
                    if Instant::now() >= discover_at {
                        let _ = self.exchange_peers(&mut client, identity, listen);
                        discover_at = Instant::now() + Duration::from_secs(5);
                    }
                    match self.sync_round(&mut client, stop, Some(&mut session)) {
                        Ok(_) => {
                            delay = 1;
                            if let Ok(time) = now() {
                                self.last_peer_check.fetch_max(time, Ordering::Relaxed);
                            }
                        }
                        Err(error)
                            if error
                                .downcast_ref::<Rejection>()
                                .is_some_and(|reason| reason.0 == "busy") => {}
                        Err(_) => break,
                    }
                    pause(stop, Duration::from_millis(750));
                }
            }
            let mut byte = [0; 1];
            let _ = getrandom::getrandom(&mut byte);
            pause(
                stop,
                Duration::from_secs(delay) + Duration::from_millis(u64::from(byte[0]) * 2),
            );
            delay = (delay * 2).min(60);
        }
    }

    fn dial_peer(
        &self,
        peer: Peer,
        identity: &Identity,
        configured: bool,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Client> {
        if peer.network != identity.network() {
            return Err("connection-identity-network".into());
        }
        let known = self.peer_trust.pin(peer.network, peer.endpoint)?;
        if known.is_some_and(|id| peer.id != [0; 64] && peer.id != id) {
            return Err("connection-server-pin".into());
        }
        let expected = known.or((peer.id != [0; 64]).then_some(peer.id));
        if expected.is_none() && !configured {
            return Err("connection-server-pin".into());
        }
        let client = Client::dial_cancellable(
            peer.endpoint,
            identity,
            Service::Peer,
            expected,
            Some(&self.traffic),
            cancel,
        )?;
        let id = client.endpoint_id();
        if id == identity.id() {
            return Err("connection-self".into());
        }
        if configured && expected.is_none() {
            self.peer_trust.remember(Peer { id, ..peer }, None)?;
        }
        Ok(client)
    }

    pub fn replace_peer_trust(&self, address: SocketAddr, identity: &Identity) -> Result<()> {
        let network = identity.network();
        let previous = self
            .peer_trust
            .pin(network, address)?
            .ok_or("connection-no-existing-pin")?;
        let client = Client::dial(address, identity, Service::Peer, None, Some(&self.traffic))?;
        let id = client.endpoint_id();
        if id == identity.id() {
            return Err("connection-self".into());
        }
        self.peer_trust.remember(
            Peer {
                network,
                endpoint: address,
                id,
            },
            Some(previous),
        )
    }

    fn exchange_peers(
        &self,
        client: &mut Client,
        identity: &Identity,
        listen: Option<(PeerListener, PublicServices)>,
    ) -> Result<()> {
        let time = now()?;
        let path = client.channel.peer_path()?;
        if let Some((listen, services)) = listen
            && let Some(endpoint) = listen.advertised(identity.network(), path)
        {
            let raw = discovery::announce(identity, endpoint, time)?;
            // Some NAT configurations yield a different observed IP. Those peers can still sync.
            let _ = client.checked(ADVERTISE, &raw);
            if services.wallet_sync || services.mining {
                let bytes = self.advertised_services(identity, endpoint, services, time)?;
                let _ = client.checked(ADVERTISE_SERVICE, &bytes);
            }
        }
        if let Ok(records) = client.raw_service_catalog() {
            for bytes in records.as_chunks::<{ service_discovery::RECORD_BYTES }>().0 {
                let _ = self.learn_services(identity.network(), bytes, time, path, None);
            }
        }
        let raw = client.checked(PEERS, &[])?;
        let mut input = Reader(&raw);
        let [count] = input.fixed()?;
        if usize::from(count) > discovery::MAX_RECORDS
            || input.0.len() != usize::from(count) * discovery::RECORD_BYTES
        {
            return Err("peer-inventory-length".into());
        }
        let mut new = Vec::new();
        let known: BTreeMap<_, _> = self
            .lock()?
            .peers
            .iter()
            .map(|(id, record)| (*id, record.expires))
            .collect();
        for record in input.0.as_chunks::<{ discovery::RECORD_BYTES }>().0 {
            let Ok(fields) = discovery::fields(identity.network(), record, time) else {
                continue;
            };
            if fields.peer.id == identity.id()
                || !path.carries(identity.network(), fields.peer.endpoint)
                || known
                    .get(&fields.peer.id)
                    .is_some_and(|expiry| *expiry >= fields.expires)
            {
                continue;
            }
            if let Ok(announcement) = discovery::verify(identity.network(), record, time) {
                new.push(PeerRecord::new(announcement, record));
            }
        }
        self.lock()?.record_peers(new, time)
    }

    fn advertised_services(
        &self,
        identity: &Identity,
        endpoint: SocketAddr,
        public: PublicServices,
        time: u64,
    ) -> Result<Vec<u8>> {
        let peer = Peer {
            network: identity.network(),
            endpoint,
            id: identity.id(),
        };
        if let Some(bytes) = self
            .service_catalog
            .lock()
            .map_err(|_| "service-catalog-lock")?
            .get(&peer)
            .filter(|(record, _)| record.issued.saturating_add(600) > time)
            .map(|(_, bytes)| bytes.clone())
        {
            return Ok(bytes);
        }
        let bytes = service_discovery::advertise(identity, endpoint, public, time)?;
        let record = service_discovery::verify(peer.network, &bytes, time)?;
        // A full relay catalog must not prevent the node from publishing its own offer.
        self.remember_services(record, &bytes, time, true)?;
        Ok(bytes)
    }

    fn learn_services(
        &self,
        network: Network,
        raw: &[u8],
        time: u64,
        path: discovery::Path,
        direct: Option<&Digest>,
    ) -> Result<()> {
        let (fields, _, _) = service_discovery::fields(network, raw, time)?;
        if direct
            .is_some_and(|id| fields.peer.id != *id || fields.peer.endpoint.ip() != path.remote)
        {
            return Err("service-advertisement-observation".into());
        }
        if !path.carries(network, fields.peer.endpoint) {
            return Err("service-advertisement-scope".into());
        }
        if try_lock(&self.service_catalog)?
            .get(&fields.peer)
            .is_some_and(|(known, _)| known.issued >= fields.issued)
        {
            return Ok(());
        }
        let record = service_discovery::verify(network, raw, time)?;
        self.remember_services(record, raw, time, false)
    }

    fn remember_services(
        &self,
        record: ServiceRecord,
        raw: &[u8],
        time: u64,
        local: bool,
    ) -> Result<()> {
        let mut catalog = self
            .service_catalog
            .lock()
            .map_err(|_| "service-catalog-lock")?;
        catalog.retain(|_, (item, _)| item.expires > time);
        if catalog
            .get(&record.peer)
            .is_some_and(|(known, _)| known.issued >= record.issued)
        {
            return Ok(());
        }
        if !local
            && record.peer.network != Network::Regtest
            && !catalog.contains_key(&record.peer)
            && discovery::scope(record.peer.network, record.peer.endpoint)
                != Some(discovery::Scope::Global)
            && catalog
                .keys()
                .filter(|peer| {
                    discovery::scope(peer.network, peer.endpoint) != Some(discovery::Scope::Global)
                })
                .count()
                >= SCOPED_PEER_RECORDS
        {
            return Ok(());
        }
        if catalog.len() >= usize::from(service_discovery::MAX_RECORDS)
            && !catalog.contains_key(&record.peer)
        {
            if !local {
                return Ok(());
            }
            if let Some(oldest) = catalog
                .iter()
                .min_by_key(|(peer, (offer, _))| (peer.id == record.peer.id, offer.issued))
                .map(|(peer, _)| *peer)
            {
                catalog.remove(&oldest);
            }
        }
        catalog.insert(record.peer, (record, raw.to_vec()));
        Ok(())
    }

    pub fn serve(
        self: Arc<Self>,
        listener: TcpListener,
        identity: Arc<Identity>,
        admission: Arc<Admission>,
        stop: &AtomicBool,
    ) -> Result<()> {
        self.serve_with_services(
            listener,
            identity,
            admission,
            PublicServices::default(),
            stop,
        )
    }

    pub fn serve_with_services(
        self: Arc<Self>,
        listener: TcpListener,
        identity: Arc<Identity>,
        admission: Arc<Admission>,
        public: PublicServices,
        stop: &AtomicBool,
    ) -> Result<()> {
        if self.lock()?.store.chain().network() != identity.network() {
            return Err("node-identity-network".into());
        }
        listener.set_nonblocking(true)?;
        let tls = Arc::new(Listener::new()?);
        let mut workers = Workers::default();
        while !stop.load(Ordering::Relaxed) {
            workers.reap();
            match listener.accept() {
                Ok((socket, address)) => {
                    let ip = address.ip().to_canonical();
                    if !workers.can_accept(ip, identity.network()) {
                        continue;
                    }
                    let shutdown = Arc::new(socket.try_clone()?);
                    let session_socket = Arc::clone(&shutdown);
                    let node = Arc::clone(&self);
                    let tls = Arc::clone(&tls);
                    let identity = Arc::clone(&identity);
                    let admission = Arc::clone(&admission);
                    let stopping = Arc::clone(&workers.1);
                    let worker = thread::Builder::new()
                        .name("cairn-connection".into())
                        .spawn(move || {
                            let Ok(mut channel) = tls.accept_metered(
                                socket,
                                &identity,
                                |service, peer| match service {
                                    Service::WalletSync => public.wallet_sync,
                                    Service::Mining => public.mining,
                                    Service::Wallet => {
                                        admission.allows(service, peer)
                                            || node.wallet_access.admit(peer, &session_socket)
                                    }
                                    _ => admission.allows(service, peer),
                                },
                                Some(node.traffic.meter(None)),
                            ) else {
                                return;
                            };
                            let Ok(path) = channel.peer_path() else {
                                return;
                            };
                            let service = channel.service();
                            let _peer = (service == Service::Peer)
                                .then(|| ActivePeer::new(&node.active_peers, *channel.peer()));
                            let session = match service {
                                Service::Peer | Service::Wallet => Ok(None),
                                Service::WalletSync => {
                                    PeerSession::bounded(&node.wallet_sessions, 4).map(Some)
                                }
                                Service::Mining => {
                                    PeerSession::bounded(&node.mining_sessions, 2).map(Some)
                                }
                            };
                            let Ok(_session) = session else { return };
                            let interval = match service {
                                Service::WalletSync => 0,
                                Service::Mining => 60,
                                _ => 15,
                            };
                            let mut remaining = MAX_REQUESTS;
                            let mut charged_until = Instant::now();
                            while remaining != 0 {
                                if stopping.load(Ordering::Relaxed) {
                                    break;
                                }
                                let Ok(request) = channel.receive_request(&stopping) else {
                                    break;
                                };
                                let charge = if service == Service::WalletSync {
                                    match request.as_slice() {
                                        [COMPACT_FILTER_BATCH, count, ..] => {
                                            usize::from(*count).clamp(1, FILTER_PAGE)
                                        }
                                        _ => 1,
                                    }
                                } else {
                                    1
                                };
                                if charge > remaining {
                                    break;
                                }
                                remaining -= charge;
                                if service == Service::WalletSync {
                                    let delay =
                                        wallet_delay(&mut charged_until, Instant::now(), charge);
                                    if !delay.is_zero() {
                                        thread::sleep(delay);
                                        if stopping.load(Ordering::Relaxed) {
                                            break;
                                        }
                                    }
                                }
                                let restricted_peer = (public.wallet_sync || public.mining)
                                    && service == Service::Peer
                                    && !admission.peers.contains(channel.peer());
                                let response = if restricted_peer
                                    && matches!(
                                        request.first(),
                                        Some(&BALANCE | &COINS | &TEMPLATE)
                                    ) {
                                    failure("public-peer-request-forbidden")
                                } else {
                                    node.dispatch(service, channel.peer(), path, &request)
                                };
                                if channel.send(&response).is_err() {
                                    break;
                                }
                                if interval != 0 {
                                    thread::sleep(Duration::from_millis(interval * charge as u64));
                                }
                            }
                        })?;
                    workers.0.push((worker, shutdown, ip));
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20))
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn validate_and_submit(&self, block: Block) -> Result<Option<bool>> {
        let id = block.header.id();
        {
            let state = try_lock(&self.state)?;
            if state.store.chain().knows(&id)? {
                return Ok(None);
            }
            state.store.chain().check_candidate(&block, now()?)?;
        }
        let proof = try_lock(&self.proofs)?.prove(&block.header)?;
        let mut state = self.lock()?;
        if state.store.chain().knows(&id)? {
            return Ok(None);
        }
        Ok(Some(state.submit_block(block, proof)?))
    }

    fn serve_request(
        &self,
        service: Service,
        peer: &Digest,
        path: discovery::Path,
        request: &[u8],
    ) -> Result<Vec<u8>> {
        if request == [SERVICE_CATALOG] && service != Service::Wallet {
            let time = now()?;
            let catalog = try_lock(&self.service_catalog)?;
            let mut response = vec![OK, 0];
            for (_, bytes) in catalog.values().filter(|(record, _)| {
                record.expires > time && path.carries(record.peer.network, record.peer.endpoint)
            }) {
                response.extend_from_slice(bytes);
                response[1] += 1;
            }
            return Ok(response);
        }
        if let Some((&ADVERTISE_SERVICE, payload)) = request.split_first()
            && service == Service::Peer
        {
            let network = try_lock(&self.state)?.store.chain().network();
            self.learn_services(network, payload, now()?, path, Some(peer))?;
            return Ok(vec![OK]);
        }
        if matches!(service, Service::WalletSync | Service::Mining) {
            let (&command, payload) = request.split_first().ok_or("empty-request")?;
            let shared = matches!(command, STATUS | HEADERS);
            let allowed = shared
                || match service {
                    Service::WalletSync => matches!(
                        command,
                        COMPACT_FILTER
                            | COMPACT_FILTER_BATCH
                            | BLOCK
                            | SUBMIT_TX
                            | WALLET_CHANGE
                            | WALLET_PENDING
                    ),
                    Service::Mining => matches!(command, MINING_TEMPLATE | SUBMIT_BLOCK),
                    _ => false,
                };
            if !allowed {
                return Err("public-service-request-forbidden".into());
            }
            if command == COMPACT_FILTER {
                let mut response = vec![OK];
                response.extend_from_slice(&self.block_filter(&payload.try_into()?)?);
                return Ok(response);
            }
            if command == COMPACT_FILTER_BATCH {
                let ids = read_ids(payload, FILTER_PAGE)?;
                if ids.is_empty() {
                    return Err("empty-filter-page".into());
                }
                let mut response = vec![OK];
                for id in ids {
                    // A missing entry cannot count toward quorum. Include other entries so
                    // an unavailable block does not suppress earlier filters in this page.
                    match self.block_filter(&id) {
                        Ok(bytes) if bytes.len() <= crate::compact_filter::MAX_BYTES => {
                            response.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
                            response.extend_from_slice(&bytes);
                        }
                        Err(error) if error.to_string() == "busy" => return Err(error),
                        _ => response.extend_from_slice(&0u32.to_be_bytes()),
                    }
                }
                return Ok(response);
            }
            if command == WALLET_CHANGE {
                let known: Option<Digest> = if payload.is_empty() {
                    None
                } else {
                    Some(payload.try_into()?)
                };
                let mut state = try_lock(&self.state)?;
                if known == Some(state.wallet_revision()) {
                    let changed = Arc::clone(&state.wallet_changed);
                    (state, _) = changed
                        .wait_timeout_while(state, WALLET_WAIT, |state| {
                            known == Some(state.wallet_revision())
                        })
                        .map_err(|_| "node-state-lock")?;
                }
                let mut response = vec![OK];
                write_status(&mut response, state.status());
                response.extend_from_slice(&state.wallet_revision());
                return Ok(response);
            }
        }
        if let Some((&SUBMIT_BLOCK, payload)) = request.split_first() {
            if !matches!(service, Service::Peer | Service::Mining) {
                return Err("wallet-request-forbidden".into());
            }
            let block = Block::decode(payload)?;
            let id = block.header.id();
            let chosen = self.validate_and_submit(block)?.ok_or("known-block")?;
            let mut response = vec![OK, u8::from(chosen)];
            response.extend_from_slice(&id);
            return Ok(response);
        }
        try_lock(&self.state)?.request(service, peer, path, request)
    }

    fn block_filter(&self, id: &Digest) -> Result<Arc<[u8]>> {
        if let Some((_, bytes)) = try_lock(&self.recent_filters)?
            .iter()
            .find(|(known, _)| known == id)
        {
            return Ok(Arc::clone(bytes));
        }
        let (indexed, raw) = {
            let state = try_lock(&self.state)?;
            let indexed = state.store.block_filter(id)?;
            let raw = if indexed.is_none() {
                state.store.block_bytes(id)?
            } else {
                None
            };
            (indexed, raw)
        };
        let bytes: Arc<[u8]> = match indexed {
            Some(filter) => filter.into(),
            None => {
                let block = Block::decode(&raw.ok_or("block-unavailable")?)?;
                block.verify_commitment()?;
                if block.header.id() != *id {
                    return Err("archive-block-mismatch".into());
                }
                Filter::for_block(&block)?.encode().into()
            }
        };
        let mut filters = self
            .recent_filters
            .lock()
            .map_err(|_| "filter-cache-lock")?;
        if !filters.iter().any(|(known, _)| known == id) {
            if filters.len() == RECENT_FILTERS {
                filters.pop_front();
            }
            filters.push_back((*id, Arc::clone(&bytes)));
        }
        Ok(bytes)
    }

    fn dispatch(
        &self,
        service: Service,
        peer: &Digest,
        path: discovery::Path,
        request: &[u8],
    ) -> Vec<u8> {
        match self.serve_request(service, peer, path, request) {
            Ok(response) => response,
            Err(error) => {
                // Keep filesystem and transport diagnostics out of peer responses.
                let text = error.to_string();
                if text.len() <= 64
                    && text
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
                {
                    failure(&text)
                } else {
                    failure("node-operation-failed")
                }
            }
        }
    }
}

fn try_lock<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Ok(guard),
        Err(TryLockError::WouldBlock) => {
            Err(io::Error::new(io::ErrorKind::WouldBlock, "busy").into())
        }
        Err(TryLockError::Poisoned(_)) => Err("node-state-lock".into()),
    }
}

#[derive(Default)]
struct Workers(
    Vec<(JoinHandle<()>, Arc<TcpStream>, IpAddr)>,
    Arc<AtomicBool>,
);

impl Workers {
    fn can_accept(&self, ip: IpAddr, network: Network) -> bool {
        if self.0.len() >= MAX_PEERS {
            return false;
        }
        if network == Network::Regtest && ip.is_loopback() {
            return true;
        }
        let group = discovery::address_group(ip);
        self.0.iter().filter(|(_, _, peer)| *peer == ip).count() < INBOUND_PER_HOST
            && self
                .0
                .iter()
                .filter(|(_, _, peer)| discovery::address_group(*peer) == group)
                .count()
                < INBOUND_PER_GROUP
    }

    fn reap(&mut self) {
        let mut i = 0;
        while i < self.0.len() {
            if self.0[i].0.is_finished() {
                let _ = self.0.swap_remove(i).0.join();
            } else {
                i += 1;
            }
        }
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
        for (_, socket, _) in &self.0 {
            let _ = socket.shutdown(Shutdown::Both);
        }
        for (worker, _, _) in self.0.drain(..) {
            let _ = worker.join();
        }
    }
}

fn failure(text: &str) -> Vec<u8> {
    [&[ERROR][..], text.as_bytes()].concat()
}

impl State {
    fn template(&self, owner: &Digest, extra: u64) -> Result<Block> {
        let chain = self.store.chain();
        let time = now()?.max(chain.tip().time.saturating_add(1));
        Ok(chain.template(&self.store.tip_id(), time, extra, *owner, self.pool.pick())?)
    }

    fn generic_template(&mut self) -> Result<&[u8]> {
        let tip = self.store.tip_id();
        let pool_revision = self.pool.revision;
        if !self.generic_template.as_ref().is_some_and(|cached| {
            cached.tip == tip
                && cached.pool_revision == pool_revision
                && cached.created.elapsed() < Duration::from_secs(5)
        }) {
            let candidate = self.template(&[0; 64], 0)?;
            self.generic_template = Some(CachedTemplate {
                tip,
                pool_revision,
                created: Instant::now(),
                bytes: MiningTemplate::from_block(candidate)?.encode(),
            });
        }
        Ok(&self
            .generic_template
            .as_ref()
            .ok_or("template-unavailable")?
            .bytes)
    }

    fn status(&self) -> Status {
        Status {
            height: self.store.chain().tip().height,
            tip: self.store.tip_id(),
        }
    }

    fn accept_tx(&mut self, raw: &[u8]) -> Result<Digest> {
        let before = self.pool.revision;
        let result = self.pool.accept(self.store.chain(), raw);
        if self.pool.revision != before {
            self.wallet_changed.notify_all();
        }
        result
    }

    fn wallet_revision(&self) -> Digest {
        crypto::hash(
            35,
            &[
                &self.snapshot_epoch,
                &self.store.tip_id(),
                &self.pool.revision.to_be_bytes(),
            ],
        )
    }

    fn record_peers(&mut self, peers: Vec<PeerRecord>, time: u64) -> Result<()> {
        let mut updated = self.peers.clone();
        updated.retain(|_, record| record.expires > time);
        let mut changed = updated.len() != self.peers.len();
        for record in peers {
            let Some(scope) = discovery::scope(record.peer.network, record.peer.endpoint) else {
                continue;
            };
            if let Some(earlier) = updated.get(&record.peer.id) {
                if record.expires <= earlier.expires {
                    continue;
                }
            } else if updated.len() >= discovery::MAX_RECORDS {
                break;
            } else if scope != discovery::Scope::Global
                && record.peer.network != Network::Regtest
                && updated
                    .values()
                    .filter(|entry| {
                        discovery::scope(entry.peer.network, entry.peer.endpoint)
                            != Some(discovery::Scope::Global)
                    })
                    .count()
                    >= SCOPED_PEER_RECORDS
            {
                continue;
            }
            let group = discovery::address_group(record.peer.endpoint.ip());
            if scope == discovery::Scope::Global
                && updated
                    .values()
                    .filter(|entry| {
                        entry.peer.id != record.peer.id
                            && discovery::address_group(entry.peer.endpoint.ip()) == group
                    })
                    .count()
                    >= 2
            {
                continue;
            }
            updated.insert(record.peer.id, record);
            changed = true;
        }
        if changed {
            self.store.replace_peer_records(
                updated.iter().map(|(id, record)| (id, record.raw.as_ref())),
            )?;
            self.peers = updated;
        }
        Ok(())
    }

    fn submit_block(&mut self, block: Block, proof: VerifiedHeader) -> Result<bool> {
        let old_tip = self.store.tip_id();
        let chosen = self.store.accept_proven(block, now()?, proof)?;
        if chosen {
            self.wallet_changed.notify_all();
            self.pool.reconcile(self.store.chain())?;
            let mut budget = POOL_BYTES;
            for id in self.store.chain().detached_blocks(old_tip)? {
                let Some(raw) = self.store.block_bytes(&id)? else {
                    continue;
                };
                if raw.len() > budget {
                    break;
                }
                budget -= raw.len();
                for tx in Block::decode(&raw)?.transactions().iter().skip(1) {
                    let _ = self.accept_tx(&tx.encode());
                }
            }
        }
        Ok(chosen)
    }

    fn locators(&self) -> Result<Vec<Digest>> {
        let chain = self.store.chain();
        let mut index = chain.tip().height;
        let mut stride = 1u32;
        let mut locator = Vec::with_capacity(MAX_LOCATORS - 1);
        while index > 0 && locator.len() < MAX_LOCATORS - 2 {
            locator.push(chain.active_id(index)?.ok_or("active-height-missing")?);
            index = index.saturating_sub(stride);
            if locator.len() >= 8 {
                stride = stride.saturating_mul(2);
            }
        }
        locator.push(chain.active_id(0)?.ok_or("active-genesis-missing")?);
        Ok(locator)
    }

    fn request(
        &mut self,
        service: Service,
        peer: &Digest,
        path: discovery::Path,
        request: &[u8],
    ) -> Result<Vec<u8>> {
        let (&command, payload) = request.split_first().ok_or("empty-request")?;
        let mut out = vec![OK];
        match command {
            STATUS if payload.is_empty() => write_status(&mut out, self.status()),
            HEADERS if matches!(service, Service::WalletSync | Service::Mining) => {
                let locators = read_ids(payload, MAX_LOCATORS)?;
                let headers = self
                    .store
                    .chain()
                    .active_headers(&locators, u32::from(HEADER_PAGE))?;
                out.push(headers.len() as u8);
                for header in headers {
                    out.extend_from_slice(&header.encode());
                }
            }
            BLOCK if service == Service::WalletSync => {
                out.extend_from_slice(&self.store.required_block(&payload.try_into()?)?)
            }
            WALLET_PENDING if service == Service::WalletSync => {
                use std::ops::Bound::{Excluded, Unbounded};
                let mut input = Reader(payload);
                let revision: Digest = input.fixed()?;
                let cursor = match input.0.len() {
                    0 => Unbounded,
                    64 => Excluded(input.fixed::<64>()?),
                    _ => return Err("wallet-pending-cursor".into()),
                };
                if revision != self.wallet_revision() {
                    return Err("wallet-pending-changed".into());
                }
                out.extend_from_slice(&[0; 2]);
                let mut count = 0u16;
                for (_, pending) in self.pool.entries.range((cursor, Unbounded)) {
                    let raw = &pending.raw;
                    if out.len() + 4 + raw.len() > crate::transport::MAX_FRAME {
                        break;
                    }
                    out.extend_from_slice(&(raw.len() as u32).to_be_bytes());
                    out.extend_from_slice(raw);
                    count += 1;
                }
                out[1..3].copy_from_slice(&count.to_be_bytes());
            }
            MINING_TEMPLATE if service == Service::Mining && payload.is_empty() => {
                out.extend_from_slice(self.generic_template()?);
            }
            BALANCE => self.write_balance(&mut out, &payload.try_into()?)?,
            COINS => self.write_coins(&mut out, &payload.try_into()?)?,
            WALLET_HISTORY if service == Service::Wallet => {
                self.write_history(&mut out, payload)?
            }
            WALLET_SENDER if service == Service::Wallet => {
                let id: Digest = payload.try_into()?;
                let sender = if let Some(entry) = self.pool.entries.get(&id) {
                    entry.transaction.sender()
                } else {
                    let chain = self.store.chain();
                    let height = chain.confirmed_height(&id)?.ok_or("sender-unavailable")?;
                    let block_id = chain.active_id(height)?.ok_or("sender-unavailable")?;
                    let block = Block::decode(&self.store.required_block(&block_id)?)?;
                    if block.header.id() != block_id {
                        return Err("block-receipt-mismatch".into());
                    }
                    block.verify_commitment()?;
                    block
                        .transactions()
                        .iter()
                        .find(|tx| tx.id() == id)
                        .ok_or("sender-unavailable")?
                        .sender()
                };
                match sender {
                    transaction::Sender::Address(owner) => out.extend_from_slice(&owner),
                    transaction::Sender::Multiple => out.push(1),
                    transaction::Sender::Reward => out.push(2),
                }
            }
            WALLET_SNAPSHOT if service == Service::Wallet => {
                self.write_snapshot(&mut out, payload)?
            }
            SIGNING_PREVOUTS if service == Service::Wallet => {
                self.write_previous_bodies(&mut out, payload)?
            }
            SUBMIT_TX => out.extend_from_slice(&self.accept_tx(payload)?),
            TX_STATUS => {
                let id: Digest = payload.try_into()?;
                if let Some(height) = self.store.chain().confirmed_height(&id)? {
                    out.push(2);
                    out.extend_from_slice(&height.to_be_bytes());
                } else {
                    out.push(u8::from(self.pool.entries.contains_key(&id)));
                }
            }
            command if service == Service::Peer => match command {
                NEXT_BLOCKS => self.write_next(&mut out, payload)?,
                BLOCK => out.extend_from_slice(&self.store.required_block(&payload.try_into()?)?),
                TEMPLATE => {
                    let mut input = Reader(payload);
                    let owner = input.fixed()?;
                    let extra = u64::from_be_bytes(input.fixed()?);
                    input.end()?;
                    let block = self.template(&owner, extra)?;
                    out.extend_from_slice(&block.encode());
                }
                INVENTORY => {
                    use std::ops::Bound::{Excluded, Unbounded};
                    if payload.is_empty() {
                        write_ids(
                            &mut out,
                            self.pool.entries.keys().take(TRANSACTION_PAGE).copied(),
                        );
                    } else {
                        let cursor: Digest = payload.try_into()?;
                        write_ids(
                            &mut out,
                            self.pool
                                .entries
                                .range((Excluded(cursor), Unbounded))
                                .map(|(id, _)| *id)
                                .take(TRANSACTION_PAGE),
                        );
                    }
                }
                TRANSACTION => {
                    let id: Digest = payload.try_into()?;
                    out.extend_from_slice(
                        &self
                            .pool
                            .entries
                            .get(&id)
                            .ok_or("transaction-unavailable")?
                            .raw,
                    );
                }
                ADVERTISE => {
                    let network = self.store.chain().network();
                    let time = now()?;
                    let fields = discovery::fields(network, payload, time)?;
                    if &fields.peer.id != peer || fields.peer.endpoint.ip() != path.remote {
                        return Err("peer-announcement-observation".into());
                    }
                    if !path.carries(network, fields.peer.endpoint) {
                        return Err("peer-announcement-scope".into());
                    }
                    if !self.peers.get(peer).is_some_and(|existing| {
                        existing.expires.saturating_add(120) > fields.expires
                    }) {
                        let announcement = discovery::verify(network, payload, time)?;
                        self.record_peers(vec![PeerRecord::new(announcement, payload)], time)?;
                    }
                }
                PEERS if payload.is_empty() => {
                    let time = now()?;
                    let network = self.store.chain().network();
                    let start = out.len();
                    out.push(0);
                    for record in self.peers.values().filter(|record| {
                        record.expires > time && path.carries(network, record.peer.endpoint)
                    }) {
                        out.extend_from_slice(&record.raw);
                        out[start] += 1;
                    }
                }
                _ => return Err("unknown-peer-request".into()),
            },
            _ => return Err("wallet-request-forbidden".into()),
        }
        Ok(out)
    }

    fn write_next(&self, out: &mut Vec<u8>, payload: &[u8]) -> Result<()> {
        let locators = read_ids(payload, MAX_LOCATORS)?;
        let chain = self.store.chain();
        let mut common = None;
        for locator in &locators {
            if let Some(height) = chain.active_position(locator)? {
                common = Some(height);
                break;
            }
        }
        let common = common.ok_or("sync-genesis-mismatch")?;
        let mut ids = Vec::new();
        for offset in 1..=SYNC_PAGE as u32 {
            let Some(height) = common.checked_add(offset) else {
                break;
            };
            if height > chain.tip().height {
                break;
            }
            ids.push(chain.active_id(height)?.ok_or("active-height-missing")?);
        }
        write_ids(out, ids.into_iter());
        Ok(())
    }

    fn write_coins(&self, out: &mut Vec<u8>, owner: &Digest) -> Result<()> {
        let coins = self
            .store
            .chain()
            .select_coins(owner, |point| !self.pool.reserved.contains(point))?;
        let count = coins.len();
        write_status(out, self.status());
        out.extend_from_slice(&(count as u16).to_be_bytes());
        for (point, coin) in coins {
            out.extend_from_slice(&point.txid);
            out.extend_from_slice(&point.index.to_be_bytes());
            out.extend_from_slice(&coin.output.amount.to_be_bytes());
        }
        Ok(())
    }

    fn write_previous_bodies(&self, out: &mut Vec<u8>, payload: &[u8]) -> Result<()> {
        let ids = read_ids(payload, HISTORY_PAGE)?;
        if ids.is_empty() {
            return Err("empty-previous-transaction-list".into());
        }
        let chain = self.store.chain();
        let mut by_height: BTreeMap<u32, Vec<(usize, &Digest)>> = BTreeMap::new();
        for (index, id) in ids.iter().enumerate() {
            let height = chain
                .confirmed_height(id)?
                .ok_or("previous-transaction-not-confirmed")?;
            by_height.entry(height).or_default().push((index, id));
        }
        let mut ordered = vec![None; ids.len()];
        for (height, wanted) in by_height {
            let block_id = chain.active_id(height)?.ok_or("previous-block-height")?;
            let bytes = self.store.required_block(&block_id)?;
            let block = Block::decode(&bytes)?;
            for tx in block.transactions() {
                let actual = tx.id();
                if let Some((index, _)) = wanted.iter().find(|(_, id)| **id == actual) {
                    ordered[*index] = Some(tx.body().encode());
                }
            }
        }
        out.push(ids.len() as u8);
        for body in ordered {
            let body = body.ok_or("previous-transaction-unavailable")?;
            out.extend_from_slice(&(body.len() as u16).to_be_bytes());
            out.extend_from_slice(&body);
        }
        Ok(())
    }

    fn write_balance(&self, out: &mut Vec<u8>, owner: &Digest) -> Result<()> {
        let chain = self.store.chain();
        let (spendable, immature) = chain.balance(owner)?;
        let mut reserved = 0;
        for point in &self.pool.reserved {
            if let Some(coin) = chain
                .unspent(point)?
                .filter(|coin| &coin.output.owner == owner)
            {
                reserved = transaction::add_amount(reserved, coin.output.amount)?;
            }
        }
        let incoming = self
            .pool
            .entries
            .values()
            .flat_map(|entry| &entry.transaction.body().outputs)
            .filter(|output| &output.owner == owner)
            .try_fold(0, |sum, output| transaction::add_amount(sum, output.amount))?;
        let available = spendable
            .checked_sub(reserved)
            .ok_or("reserved-balance-invariant")?;
        write_status(out, self.status());
        for number in [available, immature, reserved, incoming] {
            out.extend_from_slice(&number.to_be_bytes());
        }
        Ok(())
    }

    fn write_history(&self, out: &mut Vec<u8>, payload: &[u8]) -> Result<()> {
        let mut input = Reader(payload);
        let owner: Digest = input.fixed()?;
        let status = self.status();
        let cursor = if input.0.is_empty() {
            None
        } else {
            let tip: Digest = input.fixed()?;
            if tip != status.tip {
                return Err("activity-tip-changed".into());
            }
            Some((u32::from_be_bytes(input.fixed()?), input.fixed()?))
        };
        input.end()?;
        let mut confirmed = self
            .store
            .chain()
            .wallet_history(&owner, cursor, ACTIVITY_PAGE + 1)?;
        let more = confirmed.len() > ACTIVITY_PAGE;
        confirmed.truncate(ACTIVITY_PAGE);
        let next = if more {
            confirmed.last().map(|row| (row.height, row.id))
        } else {
            None
        };
        let mut pending = Vec::new();
        if cursor.is_none() {
            for entry in self.pool.entries.values().rev() {
                if let Some((_, id, net, _)) =
                    entry.movements.iter().find(|(key, _, _, _)| *key == owner)
                {
                    pending.push(Activity {
                        id: *id,
                        net: *net,
                        height: 0,
                        timestamp: entry.timestamp,
                        coinbase: false,
                    });
                }
            }
            newest_pending(&mut pending);
        }
        write_status(out, status);
        out.push(u8::from(next.is_some()));
        if let Some((height, id)) = next {
            out.extend_from_slice(&height.to_be_bytes());
            out.extend_from_slice(&id);
        }
        out.push((confirmed.len() + pending.len()) as u8);
        for row in pending.into_iter().chain(confirmed) {
            out.extend_from_slice(&row.id);
            out.extend_from_slice(&row.net.to_be_bytes());
            out.extend_from_slice(&row.height.to_be_bytes());
            out.extend_from_slice(&row.timestamp.to_be_bytes());
            out.push(u8::from(row.coinbase));
        }
        Ok(())
    }

    fn write_snapshot(&self, out: &mut Vec<u8>, payload: &[u8]) -> Result<()> {
        let mut query = Reader(payload);
        let owner: Digest = query.fixed()?;
        let previous = if query.0.is_empty() {
            None
        } else {
            Some(query.fixed::<64>()?)
        };
        query.end()?;
        let status = self.status();
        let revision = crypto::hash(
            18,
            &[
                &self.snapshot_epoch,
                &status.tip,
                &owner,
                &self.pool.revision.to_be_bytes(),
            ],
        );
        let unchanged = previous == Some(revision);
        write_status(out, status);
        out.extend_from_slice(&revision);
        out.push(u8::from(unchanged));
        if !unchanged {
            self.write_balance(out, &owner)?;
            self.write_history(out, &owner)?;
        }
        Ok(())
    }
}

fn newest_pending(rows: &mut Vec<Activity>) {
    let order =
        |a: &Activity, b: &Activity| b.timestamp.cmp(&a.timestamp).then_with(|| a.id.cmp(&b.id));
    if rows.len() > ACTIVITY_PAGE {
        rows.select_nth_unstable_by(ACTIVITY_PAGE, order);
        rows.truncate(ACTIVITY_PAGE);
    }
    rows.sort_unstable_by(order);
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn pause(stop: &AtomicBool, duration: Duration) {
    let until = std::time::Instant::now() + duration;
    while !stop.load(Ordering::Relaxed) {
        let remaining = until.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        thread::sleep(remaining.min(Duration::from_millis(50)));
    }
}

fn write_status(out: &mut Vec<u8>, status: Status) {
    out.extend_from_slice(&status.height.to_be_bytes());
    out.extend_from_slice(&status.tip);
}

fn read_status(input: &mut Reader<'_>) -> Result<Status> {
    Ok(Status {
        height: u32::from_be_bytes(input.fixed()?),
        tip: input.fixed()?,
    })
}

fn write_ids(out: &mut Vec<u8>, ids: impl Iterator<Item = Digest>) {
    let start = out.len();
    out.push(0);
    for id in ids {
        out.extend_from_slice(&id);
        out[start] += 1;
    }
}

fn read_ids(bytes: &[u8], maximum: usize) -> Result<Vec<Digest>> {
    let mut input = Reader(bytes);
    let [count] = input.fixed()?;
    if usize::from(count) > maximum || input.0.len() != usize::from(count) * 64 {
        return Err("invalid-inventory-count".into());
    }
    let mut out = Vec::with_capacity(usize::from(count));
    let mut unique = BTreeSet::new();
    for _ in 0..count {
        let id = input.fixed()?;
        if !unique.insert(id) {
            return Err("duplicate-inventory-id".into());
        }
        out.push(id);
    }
    Ok(out)
}

fn read_filter_page(bytes: &[u8], count: usize) -> Result<Vec<Option<Vec<u8>>>> {
    let mut input = Reader(bytes);
    let mut filters = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u32::from_be_bytes(input.fixed()?) as usize;
        if len > crate::compact_filter::MAX_BYTES {
            return Err("filter-page-size".into());
        }
        let bytes = input.take(len)?;
        filters.push(Filter::decode(bytes).ok().map(|_| bytes.to_vec()));
    }
    input.end()?;
    Ok(filters)
}

pub struct Client {
    network: Network,
    channel: Channel,
    block_cursor: Option<Digest>,
    transaction_cursor: Option<Digest>,
    legacy_filters: bool,
}

pub struct HistoryPage {
    pub status: Status,
    pub next: Option<(u32, Digest)>,
    pub entries: Vec<Activity>,
}

pub struct WalletSnapshot {
    pub status: Status,
    pub revision: Digest,
    pub changed: Option<(Balance, HistoryPage)>,
}

#[derive(Debug)]
pub struct Rejection(String);

impl std::error::Error for Rejection {}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Client {
    pub(crate) fn service(&self) -> Service {
        self.channel.service()
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn endpoint_id(&self) -> Digest {
        *self.channel.peer()
    }

    pub fn connect(peer: Peer, identity: &Identity, service: Service) -> Result<Self> {
        Self::connect_metered(peer, identity, service, None)
    }

    pub(crate) fn connect_metered(
        peer: Peer,
        identity: &Identity,
        service: Service,
        traffic: Option<&Traffic>,
    ) -> Result<Self> {
        if peer.network != identity.network() {
            return Err("connection-identity-network".into());
        }
        if peer.id == [0; 64] {
            return Err("connection-server-pin".into());
        }
        Self::dial(peer.endpoint, identity, service, Some(peer.id), traffic)
    }

    pub(crate) fn dial(
        endpoint: SocketAddr,
        identity: &Identity,
        service: Service,
        expected: Option<Digest>,
        traffic: Option<&Traffic>,
    ) -> Result<Self> {
        Self::dial_cancellable(endpoint, identity, service, expected, traffic, None)
    }

    fn dial_cancellable(
        endpoint: SocketAddr,
        identity: &Identity,
        service: Service,
        expected: Option<Digest>,
        traffic: Option<&Traffic>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Self> {
        let socket = TcpStream::connect_timeout(&endpoint, CONNECT_TIME).map_err(|error| {
            io::Error::new(error.kind(), format!("connection-unreachable: {error}"))
        })?;
        let meter = traffic.map(|traffic| traffic.meter(Some(endpoint)));
        let channel = Connector::new()?
            .connect_cancellable(socket, service, identity, expected, meter, cancel)?;
        Ok(Self {
            network: identity.network(),
            channel,
            block_cursor: None,
            transaction_cursor: None,
            legacy_filters: false,
        })
    }

    pub fn probe_public(network: Network, endpoint: SocketAddr, service: Service) -> Result<Peer> {
        if !matches!(service, Service::WalletSync | Service::Mining) {
            return Err("public-connection-service".into());
        }
        let mut client = Self::dial(endpoint, &Identity::generate(network)?, service, None, None)?;
        client.status()?;
        Ok(Peer {
            network,
            endpoint,
            id: client.endpoint_id(),
        })
    }

    /// Connect with a new transport key that is unrelated to any wallet or operator identity.
    pub fn connect_public(peer: Peer, service: Service) -> Result<Self> {
        Self::connect_public_metered(peer, service, None)
    }

    pub(crate) fn connect_public_metered(
        peer: Peer,
        service: Service,
        traffic: Option<&Traffic>,
    ) -> Result<Self> {
        if !matches!(service, Service::WalletSync | Service::Mining) {
            return Err("public-connection-service".into());
        }
        Self::connect_metered(peer, &Identity::generate(peer.network)?, service, traffic)
    }

    pub fn headers(&mut self, locator: &[Digest]) -> Result<Vec<Header>> {
        if locator.is_empty() || locator.len() > MAX_LOCATORS {
            return Err("header-locator-count".into());
        }
        let mut payload = Vec::new();
        write_ids(&mut payload, locator.iter().copied());
        let response = self.checked(HEADERS, &payload)?;
        let mut reader = Reader(&response);
        let [count] = reader.fixed()?;
        if count > HEADER_PAGE || reader.0.len() != usize::from(count) * HEADER_BYTES {
            return Err("header-page-size".into());
        }
        let mut headers = Vec::with_capacity(count.into());
        for _ in 0..count {
            let header = Header::decode(reader.take(HEADER_BYTES)?)?;
            if header.network != self.network {
                return Err("block-network".into());
            }
            headers.push(header);
        }
        Ok(headers)
    }

    pub fn compact_filter(&mut self, id: &Digest) -> Result<Vec<u8>> {
        let bytes = self.checked(COMPACT_FILTER, id)?;
        Filter::decode(&bytes)?;
        Ok(bytes)
    }

    pub(crate) fn compact_filters(&mut self, ids: &[Digest]) -> Result<Vec<Option<Vec<u8>>>> {
        if ids.is_empty() || ids.len() > FILTER_PAGE {
            return Err("filter-page-count".into());
        }
        if !self.legacy_filters && ids.len() > 1 {
            let mut payload = Vec::with_capacity(1 + ids.len() * 64);
            write_ids(&mut payload, ids.iter().copied());
            match self.checked(COMPACT_FILTER_BATCH, &payload) {
                Ok(bytes) => return read_filter_page(&bytes, ids.len()),
                Err(error)
                    if error
                        .downcast_ref::<Rejection>()
                        .is_some_and(|error| error.0 == "public-service-request-forbidden") =>
                {
                    self.legacy_filters = true;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(ids.iter().map(|id| self.compact_filter(id).ok()).collect())
    }

    pub(crate) fn wallet_change(&mut self, known: Option<Digest>) -> Result<(Status, Digest)> {
        let raw = self.checked(WALLET_CHANGE, known.as_ref().map_or(&[], |id| &id[..]))?;
        let mut input = Reader(&raw);
        let status = read_status(&mut input)?;
        let revision = input.fixed()?;
        input.end()?;
        Ok((status, revision))
    }

    pub(crate) fn wallet_sender(&mut self, id: &Digest) -> Result<transaction::Sender> {
        let response = self.checked(WALLET_SENDER, id)?;
        Ok(match response.as_slice() {
            [1] => transaction::Sender::Multiple,
            [2] => transaction::Sender::Reward,
            bytes => transaction::Sender::Address(bytes.try_into()?),
        })
    }

    pub(crate) fn wallet_pending(&mut self, revision: Digest) -> Result<Vec<Transaction>> {
        let mut result = Vec::new();
        let mut cursor: Option<Digest> = None;
        let mut bytes = 0usize;
        // A greedy page packs at least half a frame across every pair of nonempty pages.
        for _ in 0..12 {
            let mut request = revision.to_vec();
            if let Some(id) = cursor {
                request.extend_from_slice(&id);
            }
            let raw = self.checked(WALLET_PENDING, &request)?;
            let mut input = Reader(&raw);
            let count = usize::from(u16::from_be_bytes(input.fixed()?));
            if count > POOL_COUNT - result.len() {
                return Err("wallet-pending-count".into());
            }
            for _ in 0..count {
                let size = u32::from_be_bytes(input.fixed()?) as usize;
                if size > POOL_BYTES - bytes {
                    return Err("wallet-pending-size".into());
                }
                bytes += size;
                let tx = Transaction::decode(input.take(size)?)?;
                let id = tx.id();
                if tx.body().network != self.network
                    || tx.body().inputs.is_empty()
                    || cursor.is_some_and(|last| id <= last)
                {
                    return Err("wallet-pending-transaction".into());
                }
                cursor = Some(id);
                result.push(tx);
            }
            input.end()?;
            if count == 0 {
                return Ok(result);
            }
        }
        Err("wallet-pending-pages".into())
    }

    pub fn public_block(&mut self, id: &Digest) -> Result<Block> {
        let block = Block::decode(&self.checked(BLOCK, id)?)?;
        if block.header.network != self.network || block.header.id() != *id {
            return Err("block-receipt-mismatch".into());
        }
        block.verify_commitment()?;
        Ok(block)
    }

    pub fn mining_template(&mut self) -> Result<MiningTemplate> {
        let template = MiningTemplate::decode(&self.checked(MINING_TEMPLATE, &[])?)?;
        if template.header.network != self.network {
            return Err("block-network".into());
        }
        Ok(template)
    }

    fn raw_service_catalog(&mut self) -> Result<Vec<u8>> {
        let bytes = self.checked(SERVICE_CATALOG, &[])?;
        let (&count, records) = bytes.split_first().ok_or("service-advertisement-count")?;
        if count > service_discovery::MAX_RECORDS
            || records.len() != usize::from(count) * service_discovery::RECORD_BYTES
        {
            return Err("service-advertisement-count".into());
        }
        Ok(records.to_vec())
    }

    pub fn discovered_services(&mut self, clock: u64) -> Result<Vec<ServiceRecord>> {
        let path = self.channel.peer_path()?;
        let bytes = self.raw_service_catalog()?;
        let records = bytes.as_chunks::<{ service_discovery::RECORD_BYTES }>().0;
        Ok(records
            .iter()
            .filter_map(|raw| {
                let record = service_discovery::verify(self.network, raw, clock).ok()?;
                path.carries(self.network, record.peer.endpoint)
                    .then_some(record)
            })
            .collect())
    }

    pub fn status(&mut self) -> Result<Status> {
        let response = self.checked(STATUS, &[])?;
        let mut input = Reader(&response);
        let status = read_status(&mut input)?;
        input.end()?;
        Ok(status)
    }

    pub fn balance(&mut self, owner: &Digest) -> Result<Balance> {
        let response = self.checked(BALANCE, owner)?;
        let mut input = Reader(&response);
        let balance = read_balance(&mut input)?;
        input.end()?;
        Ok(balance)
    }

    pub fn coins(&mut self, owner: &Digest) -> Result<(Status, Vec<AvailableCoin>)> {
        let response = self.checked(COINS, owner)?;
        let mut input = Reader(&response);
        let status = read_status(&mut input)?;
        let count = u16::from_be_bytes(input.fixed()?);
        if usize::from(count) > transaction::MAX_ITEMS {
            return Err("wallet-utxo-count".into());
        }
        let mut coins = Vec::with_capacity(usize::from(count));
        let mut points = BTreeSet::new();
        let mut total = 0;
        for _ in 0..count {
            let point = Outpoint {
                txid: input.fixed()?,
                index: u32::from_be_bytes(input.fixed()?),
            };
            let amount = read_amount(&mut input)?;
            if amount == 0 || !points.insert(point) {
                return Err("wallet-invalid-utxo".into());
            }
            total = transaction::add_amount(total, amount)?;
            coins.push(AvailableCoin { point, amount });
        }
        input.end()?;
        Ok((status, coins))
    }

    pub fn history(
        &mut self,
        owner: &Digest,
        cursor: Option<(Digest, u32, Digest)>,
    ) -> Result<HistoryPage> {
        let mut query = owner.to_vec();
        if let Some((tip, height, id)) = cursor {
            query.extend_from_slice(&tip);
            query.extend_from_slice(&height.to_be_bytes());
            query.extend_from_slice(&id);
        }
        let response = self.checked(WALLET_HISTORY, &query)?;
        let page = read_history(Reader(&response))?;
        if cursor.is_some_and(|(tip, _, _)| tip != page.status.tip) {
            return Err("activity-tip-changed".into());
        }
        Ok(page)
    }

    pub fn wallet_snapshot(
        &mut self,
        owner: &Digest,
        known: Option<Digest>,
    ) -> Result<WalletSnapshot> {
        let mut request = owner.to_vec();
        if let Some(known) = known {
            request.extend_from_slice(&known);
        }
        let bytes = self.checked(WALLET_SNAPSHOT, &request)?;
        let mut input = Reader(&bytes);
        let status = read_status(&mut input)?;
        let revision = input.fixed()?;
        let changed = match input.fixed::<1>()? {
            [0] if Some(revision) != known => {
                let balance = read_balance(&mut input)?;
                let history = read_history(input)?;
                if balance.status != status || history.status != status {
                    return Err("wallet-tip-changed".into());
                }
                Some((balance, history))
            }
            [1] if Some(revision) == known => {
                input.end()?;
                None
            }
            _ => return Err("wallet-snapshot-revision".into()),
        };
        Ok(WalletSnapshot {
            status,
            revision,
            changed,
        })
    }

    pub(crate) fn previous_bodies(&mut self, ids: &[Digest]) -> Result<Vec<transaction::Body>> {
        if !(1..=HISTORY_PAGE).contains(&ids.len()) {
            return Err("previous-transaction-count".into());
        }
        let mut query = Vec::new();
        write_ids(&mut query, ids.iter().copied());
        let response = self.checked(SIGNING_PREVOUTS, &query)?;
        let mut input = Reader(&response);
        if usize::from(input.fixed::<1>()?[0]) != ids.len() {
            return Err("previous-transaction-count".into());
        }
        let mut bodies = Vec::with_capacity(ids.len());
        for expected in ids {
            let size = usize::from(u16::from_be_bytes(input.fixed()?));
            let raw = input.take(size)?;
            let body = transaction::Body::decode_canonical(raw)?;
            if body.network != self.network || &body.id() != expected {
                return Err("previous-transaction-mismatch".into());
            }
            bodies.push(body);
        }
        input.end()?;
        Ok(bodies)
    }

    pub fn submit_transaction(&mut self, tx: &Transaction) -> Result<Digest> {
        let received: Digest = self
            .checked(SUBMIT_TX, &tx.encode())?
            .try_into()
            .map_err(|_| "transaction-receipt-length")?;
        if received != tx.id() {
            return Err("transaction-receipt-mismatch".into());
        }
        Ok(received)
    }

    pub fn transaction_status(&mut self, id: &Digest) -> Result<TransactionStatus> {
        let response = self.checked(TX_STATUS, id)?;
        match response.as_slice() {
            [0] => Ok(TransactionStatus::Unknown),
            [1] => Ok(TransactionStatus::Pending),
            [2, height @ ..] if height.len() == 4 => Ok(TransactionStatus::Confirmed(
                u32::from_be_bytes(height.try_into()?),
            )),
            _ => Err("invalid-transaction-status".into()),
        }
    }

    pub fn template(&mut self, reward: &Digest, extra: u64) -> Result<Block> {
        let block = Block::decode(&self.checked(
            TEMPLATE,
            &[reward.as_slice(), &extra.to_be_bytes()].concat(),
        )?)?;
        let coinbase = block
            .transactions()
            .first()
            .ok_or("template-missing-coinbase")?
            .body();
        let [output] = coinbase.outputs.as_slice() else {
            return Err("template-reward-count".into());
        };
        if block.header.network != self.network
            || coinbase.network != self.network
            || !coinbase.is_coinbase()
            || coinbase.height != block.header.height
            || coinbase.extra != extra
            || output.owner != *reward
        {
            return Err("template-reward-commitment".into());
        }
        Ok(block)
    }

    pub fn submit_block(&mut self, block: &Block) -> Result<bool> {
        let response = self.checked(SUBMIT_BLOCK, &block.encode())?;
        if response.len() != 65 || response[0] > 1 || response[1..] != block.header.id() {
            return Err("block-receipt-mismatch".into());
        }
        Ok(response[0] == 1)
    }

    fn next_blocks(&mut self, locator: &[Digest]) -> Result<Vec<Digest>> {
        let mut payload = Vec::new();
        write_ids(&mut payload, locator.iter().copied());
        read_ids(&self.checked(NEXT_BLOCKS, &payload)?, SYNC_PAGE)
    }

    fn inventory(&mut self) -> Result<Vec<Digest>> {
        let cursor = self.transaction_cursor;
        let response = self.checked(
            INVENTORY,
            cursor.as_ref().map_or(&[][..], |id| id.as_slice()),
        )?;
        let ids = read_ids(&response, TRANSACTION_PAGE)?;
        if !ids.windows(2).all(|pair| pair[0] < pair[1])
            || cursor.is_some_and(|cursor| ids.first().is_some_and(|first| *first <= cursor))
        {
            return Err("sync-inventory-order".into());
        }
        self.transaction_cursor = if ids.len() == TRANSACTION_PAGE {
            ids.last().copied()
        } else {
            None
        };
        Ok(ids)
    }

    fn checked(&mut self, command: u8, payload: &[u8]) -> Result<Vec<u8>> {
        if payload.len() >= crate::transport::MAX_FRAME {
            return Err("request-size".into());
        }
        let mut request = Vec::with_capacity(1 + payload.len());
        request.push(command);
        request.extend_from_slice(payload);
        let mut waits = BUSY_RETRY_MS.into_iter();
        let response = loop {
            self.channel.send(&request)?;
            let response = if command == SUBMIT_BLOCK {
                self.channel.receive_block_result()?
            } else {
                self.channel.receive()?
            };
            // This response is sent before the server acquires the state lock.
            // Transport failures have no such guarantee and are surfaced to the caller.
            if let ([ERROR, b'b', b'u', b's', b'y'], Some(ms)) = (response.as_slice(), waits.next())
            {
                thread::sleep(Duration::from_millis(ms));
                continue;
            }
            break response;
        };
        match response.split_first() {
            Some((&OK, bytes)) => Ok(bytes.to_vec()),
            Some((&ERROR, bytes))
                if bytes.len() <= 64
                    && bytes
                        .iter()
                        .all(|byte| byte.is_ascii_lowercase() || *byte == b'-') =>
            {
                Err(Rejection(String::from_utf8(bytes.to_vec())?).into())
            }
            _ => Err("invalid-node-response".into()),
        }
    }
}

fn read_amount(input: &mut Reader<'_>) -> Result<u64> {
    Ok(transaction::add_amount(
        0,
        u64::from_be_bytes(input.fixed()?),
    )?)
}

fn read_balance(input: &mut Reader<'_>) -> Result<Balance> {
    let status = read_status(input)?;
    let spendable = read_amount(input)?;
    let immature = read_amount(input)?;
    let reserved = read_amount(input)?;
    let incoming = read_amount(input)?;
    transaction::add_amount(transaction::add_amount(spendable, immature)?, reserved)?;
    Ok(Balance {
        status,
        spendable,
        immature,
        reserved,
        incoming,
    })
}

fn read_history(mut reader: Reader<'_>) -> Result<HistoryPage> {
    let status = read_status(&mut reader)?;
    let next = match reader.fixed::<1>()? {
        [0] => None,
        [1] => Some((u32::from_be_bytes(reader.fixed()?), reader.fixed()?)),
        _ => return Err("activity-cursor".into()),
    };
    let count = usize::from(reader.fixed::<1>()?[0]);
    if count > ACTIVITY_PAGE * 2 || reader.0.len() != count * 85 {
        return Err("activity-count".into());
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let id = reader.fixed()?;
        let net = i64::from_be_bytes(reader.fixed()?);
        let height = u32::from_be_bytes(reader.fixed()?);
        let timestamp = u64::from_be_bytes(reader.fixed()?);
        let [flag] = reader.fixed()?;
        if flag > 1 || net.unsigned_abs() > crate::MAX_MONEY || height > status.height {
            return Err("activity-record".into());
        }
        entries.push(Activity {
            id,
            net,
            height,
            timestamp,
            coinbase: flag == 1,
        });
    }
    reader.end()?;
    Ok(HistoryPage {
        status,
        next,
        entries,
    })
}

pub fn invitation(peer: Peer) -> String {
    let endpoint = peer.endpoint.to_string();
    let pin = hex::encode(peer.id);
    let network = format!("{:08x}", peer.network.id());
    let tag = crypto::hash(14, &[network.as_bytes(), endpoint.as_bytes(), &peer.id]);
    format!(
        "cairn:1:{network}|{endpoint}|{pin}|{}",
        hex::encode(&tag[..4])
    )
}

pub fn parse_invitation(text: &str) -> Result<Peer> {
    if text.len() > 240 {
        return Err("invitation-length".into());
    }
    let input = text.strip_prefix("cairn:1:").ok_or("invitation-version")?;
    let parts: Vec<_> = input.split('|').collect();
    let [network, endpoint, pin, checksum] = parts[..] else {
        return Err("invitation-format".into());
    };
    if network.len() != 8 || pin.len() != 128 || checksum.len() != 8 {
        return Err("invitation-network-or-fields".into());
    }
    let network = Network::from_id(u32::from_str_radix(network, 16)?)?;
    let id: Digest = hex::decode(pin)?
        .try_into()
        .map_err(|_| "invitation-pin-length")?;
    let endpoint: SocketAddr = endpoint.parse()?;
    if endpoint.port() == 0 || endpoint.ip().is_unspecified() || endpoint.ip().is_multicast() {
        return Err("invitation-endpoint".into());
    }
    let peer = Peer {
        network,
        endpoint,
        id,
    };
    if invitation(peer) != text {
        return Err("invitation-checksum-or-canonical-encoding".into());
    }
    Ok(peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_progress_expires_and_is_removed_with_the_session() {
        let peers = Mutex::new(BTreeMap::new());
        let session = ActivePeer::new(&peers, [1; 64]);
        let other = ActivePeer::new(&peers, [2; 64]);
        other.observe(PeerSync::Checked);
        let download = PeerSync::Downloading {
            reported_height: Some(100),
        };
        session.observe(download);
        assert_eq!(peer_progress(&peers.lock().unwrap()), download);
        peers
            .lock()
            .unwrap()
            .get_mut(&session.id)
            .unwrap()
            .observation = Some((Instant::now() - Duration::from_secs(11), download));
        assert_eq!(peer_progress(&peers.lock().unwrap()), PeerSync::Checked);
        drop(other);
        assert_eq!(peer_progress(&peers.lock().unwrap()), PeerSync::Unknown);
        drop(session);
        assert!(peers.lock().unwrap().is_empty());
    }

    #[test]
    fn pending_page_keeps_newest_even_when_ids_sort_first() {
        let mut rows: Vec<_> = (0..=ACTIVITY_PAGE)
            .rev()
            .map(|index| Activity {
                id: [index as u8; 64],
                net: -1,
                height: 0,
                coinbase: false,
                timestamp: if index == 0 { 100 } else { 1 },
            })
            .collect();
        newest_pending(&mut rows);
        assert_eq!(rows.len(), ACTIVITY_PAGE);
        assert_eq!(rows[0].id, [0; 64]);
        assert_eq!(rows.last().unwrap().id, [(ACTIVITY_PAGE - 1) as u8; 64]);
    }

    #[test]
    fn wallet_pacing_counts_each_filter_and_caps_idle_credit() {
        let now = Instant::now();
        let mut debt = now;
        assert!(wallet_delay(&mut debt, now, FILTER_PAGE).is_zero());
        for _ in 0..FILTER_PAGE {
            assert!(wallet_delay(&mut debt, now, 1).is_zero());
        }
        assert_eq!(wallet_delay(&mut debt, now, 1), WALLET_REQUEST_COST);
        let next = now + WALLET_REQUEST_COST;
        assert_eq!(
            wallet_delay(&mut debt, next, FILTER_PAGE),
            WALLET_REQUEST_COST * 8
        );
        let idle = next + Duration::from_secs(20);
        assert!(wallet_delay(&mut debt, idle, FILTER_PAGE).is_zero());
        assert!(wallet_delay(&mut debt, idle, FILTER_PAGE).is_zero());
        assert_eq!(wallet_delay(&mut debt, idle, 1), WALLET_REQUEST_COST);
    }

    #[test]
    fn stopping_the_peer_manager_cancels_an_inflight_discovery_request() {
        let network = Network::Regtest;
        let path = std::env::temp_dir().join(format!(
            "cairn-outgoing-stop-{}-{}.redb",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let node = Node::new(Store::create(network, &path).unwrap()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server_id = Identity::generate(network).unwrap();
        let client_id = Identity::generate(network).unwrap();
        let peer = Peer {
            network,
            endpoint: listener.local_addr().unwrap(),
            id: server_id.id(),
        };
        let (received, wait) = std::sync::mpsc::channel();
        let stop = AtomicBool::new(false);
        let elapsed = thread::scope(|scope| {
            scope.spawn(|| {
                let mut conn = Listener::new()
                    .unwrap()
                    .accept(listener.accept().unwrap().0, &server_id, |role, _| {
                        role == Service::Peer
                    })
                    .unwrap();
                assert_eq!(conn.receive().unwrap()[0], ADVERTISE);
                received.send(()).unwrap();
                // A healthy transport can stall while servicing this request.
                assert!(conn.receive().is_err());
            });
            let client_node = &node;
            let client_key = &client_id;
            let stopping = &stop;
            let manager = scope.spawn(move || {
                // A separate listen port represents the in-process node's endpoint.
                client_node
                    .follow_network(
                        &[peer],
                        client_key,
                        "127.0.0.1:1".parse().unwrap(),
                        stopping,
                    )
                    .unwrap();
            });
            let started = wait.recv_timeout(Duration::from_secs(15));
            let start = Instant::now();
            stop.store(true, Ordering::Relaxed);
            manager.join().unwrap();
            started.unwrap();
            start.elapsed()
        });
        drop(node);
        std::fs::remove_file(path).unwrap();
        assert!(
            elapsed < Duration::from_secs(5),
            "stopping took {elapsed:?}"
        );
    }

    #[test]
    fn wildcard_listener_announces_the_session_address_without_changing_its_bind() {
        let listen = PeerListener {
            bound: "0.0.0.0:41000".parse().unwrap(),
            configured: None,
        };
        let path = discovery::Path {
            local: "192.168.10.3".parse().unwrap(),
            remote: "192.168.10.4".parse().unwrap(),
        };
        assert_eq!(listen.reported(), "127.0.0.1:41000".parse().unwrap());
        assert_eq!(
            listen.advertised(Network::Testnet, path),
            Some("192.168.10.3:41000".parse().unwrap())
        );
        let external = discovery::Path {
            remote: "192.0.2.1".parse().unwrap(),
            ..path
        };
        assert_eq!(listen.advertised(Network::Testnet, external), None);
        let loopback = PeerListener {
            bound: "127.0.0.1:41000".parse().unwrap(),
            configured: None,
        };
        assert_eq!(loopback.advertised(Network::Testnet, path), None);
    }

    #[test]
    fn loopback_nodes_learn_each_other_before_the_seed_stops() {
        fn wait(check: impl Fn() -> bool) -> bool {
            let until = Instant::now() + Duration::from_secs(12);
            while Instant::now() < until {
                if check() {
                    return true;
                }
                thread::sleep(Duration::from_millis(30));
            }
            false
        }

        for network in [Network::Mainnet, Network::Testnet] {
            let directory = std::env::temp_dir().join(format!(
                "cairn-bootstrap-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&directory).unwrap();
            let nodes: Vec<_> = (0..3)
                .map(|index| {
                    let path = directory.join(format!("node-{index}.redb"));
                    let node = Arc::new(Node::new(Store::create(network, &path).unwrap()).unwrap());
                    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                    let identity = Arc::new(Identity::generate(network).unwrap());
                    let peer = Peer {
                        network,
                        endpoint: listener.local_addr().unwrap(),
                        id: identity.id(),
                    };
                    (
                        node,
                        listener,
                        identity,
                        peer,
                        Arc::new(AtomicBool::new(false)),
                    )
                })
                .collect();
            let peers: Vec<_> = nodes.iter().map(|entry| entry.3).collect();
            let assertions = thread::scope(|scope| {
                let mut listeners = Vec::new();
                for (index, (node, listener, identity, peer, stop)) in nodes.iter().enumerate() {
                    let listen = listener.try_clone().unwrap();
                    listeners.push(scope.spawn(move || {
                        Arc::clone(node)
                            .serve(
                                listen,
                                Arc::clone(identity),
                                Arc::new(Admission {
                                    open_peers: true,
                                    ..Admission::default()
                                }),
                                stop,
                            )
                            .unwrap();
                    }));
                    if index != 0 {
                        let seed = peers[0];
                        scope.spawn(move || {
                            node.follow_network(&[seed], identity, peer.endpoint, stop)
                                .unwrap();
                        });
                    }
                }
                let introduced = wait(|| {
                    nodes[1].0.lock().unwrap().peers.contains_key(&peers[2].id)
                        && nodes[2].0.lock().unwrap().peers.contains_key(&peers[1].id)
                });
                nodes[0].4.store(true, Ordering::Relaxed);
                listeners.remove(0).join().unwrap();
                let connected = introduced
                    && wait(|| {
                        nodes[1..].iter().all(|(node, _, _, _, _)| {
                            node.local_status().is_ok_and(|status| {
                                status.peer_count == 1 && status.peer_sessions >= 2
                            })
                        })
                    });
                for (_, _, _, _, stop) in &nodes[1..] {
                    stop.store(true, Ordering::Relaxed);
                }
                (introduced, connected)
            });
            drop(nodes);
            let stored = Store::open(network, &directory.join("node-1.redb"), now().unwrap())
                .unwrap()
                .peer_records()
                .unwrap();
            for index in 0..3 {
                std::fs::remove_file(directory.join(format!("node-{index}.redb"))).unwrap();
            }
            std::fs::remove_dir(directory).unwrap();
            assert!(
                assertions.0,
                "{network:?}: bootstrap never introduced the two nodes"
            );
            assert!(
                assertions.1,
                "{network:?}: direct sessions were unavailable after shutdown"
            );
            assert!(stored.iter().any(|record| {
                discovery::verify(network, record, now().unwrap())
                    .unwrap()
                    .peer
                    == peers[2]
            }));
        }
    }

    #[test]
    fn filter_pages_preserve_order_and_fall_back_once_for_legacy_peers() {
        const FILTER: [u8; 5] = [1, 0, 0, 0, 0];
        let ids: Vec<Digest> = (1..=FILTER_PAGE).map(|n| [n as u8; 64]).collect();
        for legacy in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let network = Network::Regtest;
            let server_id = Identity::generate(network).unwrap();
            let peer = Peer {
                network,
                endpoint: listener.local_addr().unwrap(),
                id: server_id.id(),
            };
            let expected = ids.clone();
            let server = thread::spawn(move || {
                let mut channel = Listener::new()
                    .unwrap()
                    .accept(listener.accept().unwrap().0, &server_id, |role, _| {
                        role == Service::WalletSync
                    })
                    .unwrap();
                let first = channel.receive().unwrap();
                assert_eq!(first[0], COMPACT_FILTER_BATCH);
                assert_eq!(read_ids(&first[1..], FILTER_PAGE).unwrap(), expected);
                if legacy {
                    channel
                        .send(&failure("public-service-request-forbidden"))
                        .unwrap();
                    for id in expected.iter().cycle().take(FILTER_PAGE * 2) {
                        let request = channel.receive().unwrap();
                        assert_eq!(
                            request.split_first(),
                            Some((&COMPACT_FILTER, id.as_slice()))
                        );
                        thread::sleep(Duration::from_millis(15));
                        channel.send(&[&[OK], FILTER.as_slice()].concat()).unwrap();
                    }
                } else {
                    let mut response = vec![OK];
                    for index in 0..FILTER_PAGE {
                        if index == 1 {
                            response.extend_from_slice(&0u32.to_be_bytes());
                        } else {
                            response.extend_from_slice(&(FILTER.len() as u32).to_be_bytes());
                            response.extend_from_slice(&FILTER);
                        }
                    }
                    thread::sleep(Duration::from_millis(15));
                    channel.send(&response).unwrap();
                }
            });
            let mut client = Client::connect_public(peer, Service::WalletSync).unwrap();
            let start = Instant::now();
            let filters = client.compact_filters(&ids).unwrap();
            eprintln!(
                "Eight-filter fixture ({legacy:?} legacy) completed in {:?}",
                start.elapsed()
            );
            let mut expected = vec![Some(FILTER.to_vec()); FILTER_PAGE];
            if legacy {
                assert_eq!(client.compact_filters(&ids).unwrap(), expected);
            } else {
                expected[1] = None;
            }
            assert_eq!(filters, expected);
            server.join().unwrap();
        }
        assert!(read_filter_page(&[0, 1, 0, 1], 1).is_err());
        assert!(read_filter_page(&[0, 0, 0, 0, 1], 1).is_err());
        assert!(read_filter_page(&[0, 0, 0, 5, 1], 1).is_err());
    }

    #[test]
    fn local_inspection_returns_validated_archive_data_only() {
        let directory = std::env::temp_dir().join(format!(
            "cairn-inspect-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("chain.redb");
        let network = Network::Regtest;
        let genesis = Block::genesis(network);
        let id = genesis.header.id();
        let node = Node::new(Store::create(network, &path).unwrap()).unwrap();
        for query in [BlockQuery::Height(0), BlockQuery::Id(id)] {
            let view = node.inspect_block(query).unwrap();
            assert_eq!(view.id, id);
            assert_eq!(view.tip_height, 0);
            assert!(view.active);
            assert_eq!(view.next, None);
            assert_eq!(view.encoded_bytes, genesis.encode().len());
            assert_eq!(view.block.encode(), genesis.encode());
        }
        assert!(node.inspect_block(BlockQuery::Height(1)).is_err());
        assert!(node.inspect_block(BlockQuery::Id([1; 64])).is_err());
        assert_eq!(node.status().unwrap().tip, id);
        drop(node);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn block_result_can_start_after_the_frame_window() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let network = Network::Regtest;
        let identity = Identity::generate(network).unwrap();
        let peer = Peer {
            network,
            endpoint: listener.local_addr().unwrap(),
            id: identity.id(),
        };
        let block = Block::genesis(network);
        let encoded = block.encode();
        let id = block.header.id();
        let server = thread::spawn(move || {
            let socket = listener.accept().unwrap().0;
            let mut channel = Listener::new()
                .unwrap()
                .accept(socket, &identity, |_, _| true)
                .unwrap();
            let request = channel.receive_request(&AtomicBool::new(false)).unwrap();
            assert_eq!(
                request.split_first(),
                Some((&SUBMIT_BLOCK, encoded.as_slice()))
            );
            thread::sleep(Duration::from_millis(8_250));
            let mut response = vec![OK, 1];
            response.extend_from_slice(&id);
            channel.send(&response).unwrap();
        });
        let mut client =
            Client::connect(peer, &Identity::generate(network).unwrap(), Service::Peer).unwrap();
        assert!(client.submit_block(&block).unwrap());
        server.join().unwrap();
    }

    #[test]
    fn authenticated_idle_session_retries_only_explicit_busy_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let identity = Identity::generate(Network::Regtest).unwrap();
        let peer = Peer {
            network: Network::Regtest,
            endpoint: listener.local_addr().unwrap(),
            id: identity.id(),
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let server_cancelled = Arc::clone(&cancelled);
        let (waiting, start_shutdown) = std::sync::mpsc::channel();
        let server = thread::spawn(move || {
            let socket = listener.accept().unwrap().0;
            let mut channel = Listener::new()
                .unwrap()
                .accept(socket, &identity, |_, _| true)
                .unwrap();
            assert_eq!(
                channel.receive_request(&AtomicBool::new(false)).unwrap(),
                [STATUS]
            );
            channel.send(&failure("busy")).unwrap();
            assert_eq!(channel.receive().unwrap(), [STATUS]);
            let mut response = vec![OK];
            write_status(
                &mut response,
                Status {
                    height: 7,
                    tip: [3; 64],
                },
            );
            channel.send(&response).unwrap();
            assert_eq!(channel.receive().unwrap(), [STATUS]);
            channel.send(&failure("forbidden")).unwrap();
            waiting.send(()).unwrap();
            assert_eq!(
                channel
                    .receive_request(&server_cancelled)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::ConnectionAborted
            );
        });
        let identity = Identity::generate(Network::Regtest).unwrap();
        let mut client = Client::connect(peer, &identity, Service::Wallet).unwrap();
        thread::sleep(Duration::from_millis(8_250));
        assert_eq!(
            client.status().unwrap(),
            Status {
                height: 7,
                tip: [3; 64]
            }
        );
        let result = client.status().unwrap_err();
        assert_eq!(
            result.downcast_ref::<Rejection>().unwrap().to_string(),
            "forbidden"
        );
        start_shutdown.recv_timeout(Duration::from_secs(2)).unwrap();
        let shutdown_started = std::time::Instant::now();
        cancelled.store(true, Ordering::Relaxed);
        server.join().unwrap();
        assert!(shutdown_started.elapsed() < Duration::from_secs(3));
    }
}
