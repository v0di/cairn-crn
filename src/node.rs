use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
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
    hex_array, now,
    store::{Admission, Store},
    wallet::{DUST, MIN_FEE, random},
    wire::{self, Budget, PEER_MAGIC},
};

const MAX_POOL_BYTES: usize = 8 * 1024 * 1024;
const MAX_POOL: usize = 2048;
const MAX_PEERS: usize = 16;
const MAX_OUTBOUND: usize = 8;
const RETRY: Duration = Duration::from_secs(6);
const SYNC_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Pool {
    entries: BTreeMap<Id, (Vec<u8>, u64)>,
    spent: BTreeSet<Outpoint>,
    incoming: BTreeMap<Id, u64>,
    bytes: usize,
}

impl Pool {
    fn unconfirmed(&self, owner: Id) -> u64 {
        self.incoming.get(&owner).copied().unwrap_or_default()
    }

    fn add(&mut self, store: &Store, raw: Vec<u8>) -> RunResult<Id> {
        let id = tx_id(&raw);
        if self.entries.contains_key(&id) {
            return Ok(id);
        }
        if self.entries.len() >= MAX_POOL || self.bytes + raw.len() > MAX_POOL_BYTES {
            return Err("mempool-capacity".into());
        }
        let tx = Tx::decode(&raw)?;
        if tx
            .inputs
            .iter()
            .any(|input| self.spent.contains(&input.point))
        {
            return Err("mempool-conflict".into());
        }
        if tx.outputs.iter().any(|out| out.amount < DUST) {
            return Err("mempool-dust".into());
        }
        let fee = store.validate_pending(&tx)?;
        if fee < MIN_FEE {
            return Err("mempool-fee".into());
        }
        let mut incoming = BTreeMap::new();
        for output in &tx.outputs {
            let total = incoming
                .entry(output.owner)
                .or_insert_with(|| self.unconfirmed(output.owner));
            *total = total.checked_add(output.amount).ok_or("balance-overflow")?;
        }
        self.incoming.extend(incoming);
        self.spent.extend(tx.inputs.iter().map(|input| input.point));
        self.bytes += raw.len();
        self.entries.insert(id, (raw, fee));
        Ok(id)
    }
}

pub struct Engine {
    pub store: Store,
    pub pairing: Option<Arc<crate::phone::Pairing>>,
    pool: Mutex<Pool>,
    connected: Mutex<BTreeSet<SocketAddr>>,
    discovery: Mutex<()>,
    pub stop: AtomicBool,
}

impl Engine {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            pairing: None,
            pool: Mutex::default(),
            connected: Mutex::default(),
            discovery: Mutex::default(),
            stop: AtomicBool::new(false),
        }
    }

    pub fn running(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }

    pub fn submit_tx(&self, raw: Vec<u8>) -> RunResult<Id> {
        self.pool
            .lock()
            .map_err(|_| "node-state")?
            .add(&self.store, raw)
    }

    pub fn submit_block(&self, raw: &[u8]) -> RunResult<Admission> {
        let mut pool = self.pool.lock().map_err(|_| "node-state")?;
        let accepted = self.store.add(raw, now())?;
        if accepted.selected {
            let previous = std::mem::take(&mut *pool);
            for (raw, _) in previous.entries.into_values() {
                let _ = pool.add(&self.store, raw);
            }
            for id in accepted.disconnected.iter().rev().take(256) {
                if pool.bytes >= MAX_POOL_BYTES || pool.entries.len() >= MAX_POOL {
                    break;
                }
                if let Ok(Some(old)) = self.store.body(id)
                    && let Ok(block) = crate::codec::Block::decode(&old)
                {
                    for tx in block.txs.into_iter().skip(1) {
                        let _ = pool.add(&self.store, tx.raw.to_vec());
                    }
                }
            }
        }
        Ok(accepted)
    }

    pub fn template(&self, recipient: Id, time: Option<u64>) -> RunResult<Vec<u8>> {
        let pool = self.pool.lock().map_err(|_| "node-state")?;
        let ancestors = self.store.recent_headers()?;
        let parent = ancestors.last().ok_or("missing-tip")?;
        let mut times = ancestors
            .iter()
            .map(|header| header.time)
            .collect::<Vec<_>>();
        times.sort_unstable();
        let height = parent.height.checked_add(1).ok_or("height-limit")?;
        let net = self.store.net;
        if time.is_some() && net.id != 3 {
            return Err("timestamp-override-regtest-only".into());
        }
        let time = time
            .unwrap_or_else(now)
            .max(times[times.len() / 2].saturating_add(1));
        if time > now().saturating_add(120) {
            return Err("future".into());
        }
        let mut fees = 0;
        let mut size = HEADER_BYTES + 2 + 4 + 63;
        let mut txs = Vec::new();
        for (raw, fee) in pool.entries.values().take(1023) {
            if size + 4 + raw.len() > MAX_BLOCK {
                break;
            }
            size += 4 + raw.len();
            fees += *fee;
            txs.push(raw.as_slice());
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
        let mut status = self.store.status()?;
        let pool = self.pool.lock().map_err(|_| "node-state")?;
        status["mempool"] = json!(pool.entries.len());
        status["mempoolBytes"] = json!(pool.bytes);
        status["connections"] = json!(self.connected.lock().map_err(|_| "node-state")?.len());
        Ok(status)
    }

    pub fn coin_page(&self, owner: Id, page: usize) -> RunResult<Value> {
        if page > 8192 {
            return Err("page-limit".into());
        }
        let pool = self.pool.lock().map_err(|_| "node-state")?;
        let (tip, header) = self.store.tip()?;
        let coins = self.store.owner_coins(owner, page * 128, 129)?;
        let has_next = coins.len() > 128;
        let rows = coins.into_iter().take(128).map(|(point, coin)| json!({
            "txid": hex::encode(point.id), "index": point.index, "amount": coin.output.amount.to_string(),
            "height": coin.height, "coinbase": coin.coinbase,
            "reserved": pool.spent.contains(&point),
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
        let pool = self.pool.lock().map_err(|_| "node-state")?;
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
            } else if pool.spent.contains(&point) {
                reserved += amount;
            }
        }
        let history = if include_history {
            self.store.owner_history(owner, None, Some(tip))?
        } else {
            Value::Null
        };
        Ok(json!({
            "balance": {
                "network": self.store.net.name(), "height": header.height, "tip": hex::encode(tip),
                "confirmed": confirmed.to_string(), "immature": immature.to_string(),
                "reserved": reserved.to_string(), "unconfirmed": pool.unconfirmed(owner).to_string(),
                "spendable": (confirmed - immature - reserved).to_string(),
            },
            "history": history,
        }))
    }

    pub fn transaction(&self, id: Id) -> RunResult<Value> {
        let pool = self.pool.lock().map_err(|_| "node-state")?;
        if let Some((raw, _)) = pool.entries.get(&id) {
            return Ok(json!({"state": "mempool", "raw": hex::encode(raw)}));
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
        Ok(json!({"state": "unknown"}))
    }

    pub fn peers(&self) -> RunResult<Value> {
        let connected = self.connected.lock().map_err(|_| "node-state")?;
        Ok(
            json!({ "connected": connected.iter().map(SocketAddr::to_string).collect::<Vec<_>>(),
            "addresses": self.store.peers()? }),
        )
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
    worker: JoinHandle<()>,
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
    let worker = thread::Builder::new()
        .name("cairn-peer".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let stream = match stream {
                Some(stream) => stream,
                None => match wire::connect(address) {
                    Ok(stream) => stream,
                    Err(_) => return,
                },
            };
            if let Err(error) = session(&engine, &options, address, stream, listen, nonce)
                && std::env::var_os("CAIRN_LOG_PEER_ERRORS").is_some()
            {
                eprintln!("peer-session-ended: {error}");
            }
        })?;
    Ok(LivePeer {
        address,
        outbound,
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
    let mut retry_outbound = BTreeMap::new();
    let mut retry_inbound = BTreeMap::new();
    let mut next_dial = Instant::now();
    let mut last_discovered = None;
    while engine.running() {
        for i in (0..workers.len()).rev() {
            if workers[i].worker.is_finished() {
                let peer = workers.swap_remove(i);
                let _ = peer.worker.join();
                if peer.outbound {
                    if retry_outbound.len() < 512 {
                        retry_outbound.insert(peer.address, Instant::now() + RETRY);
                    }
                } else if !options.allow_local && retry_inbound.len() < 512 {
                    retry_inbound.insert(peer.address.ip(), Instant::now() + RETRY);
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
            retry_outbound.retain(|_, expires| *expires > now);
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
            for (address, learned) in
                seeds.chain(discovered.into_iter().map(|address| (address, true)))
            {
                if workers.iter().filter(|peer| peer.outbound).count() >= MAX_OUTBOUND {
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
                        .contains(&address);
                let diverse = options.allow_local
                    || workers
                        .iter()
                        .filter(|p| group(p.address.ip()) == group(address.ip()))
                        .count()
                        < 4;
                if !duplicate && diverse && !retry_outbound.contains_key(&address) {
                    workers.push(spawn_peer(
                        engine.clone(),
                        options.clone(),
                        address,
                        None,
                        listen,
                        nonce,
                    )?);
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
    stream: TcpStream,
    ingress: Budget,
    egress: Budget,
    cursor: Option<Id>,
    blocks: BTreeMap<Id, Instant>,
    block_retry: Instant,
    txs: BTreeMap<Id, Instant>,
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
        if Instant::now() < self.block_retry {
            return Ok(());
        }
        let locator = self
            .engine
            .store
            .locator(self.cursor)?
            .into_iter()
            .map(hex::encode)
            .collect::<Vec<_>>();
        self.send(json!({"t":"sync", "locator": locator}))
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
                for id in wire::hashes(&msg["ids"], 32)? {
                    let raw = if kind == "b" {
                        self.engine.store.body(&id)?
                    } else {
                        self.engine
                            .pool
                            .lock()
                            .map_err(|_| "node-state")?
                            .entries
                            .get(&id)
                            .map(|(raw, _)| raw.clone())
                    };
                    if let Some(raw) = raw {
                        self.send(json!({"t":"object", "kind":kind, "id":hex::encode(id), "data":hex::encode(raw)}))?;
                    }
                }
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
                for id in &ids {
                    if !self.engine.store.contains(id)? {
                        self.blocks.insert(*id, Instant::now());
                        request.push(hex::encode(id));
                        if request.len() == 4 {
                            break;
                        }
                    }
                }
                if request.is_empty()
                    && let Some(&last) = ids.last()
                    && self.cursor != Some(last)
                {
                    self.cursor = Some(last);
                    return self.sync();
                }
            }
            "b" => {}
            "t" => {
                let pool = self.engine.pool.lock().map_err(|_| "node-state")?;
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
            "b" if self.blocks.remove(&id).is_some() => {
                let raw = wire::from_hex(&msg, "data", MAX_BLOCK)?;
                let header = Header::decode(raw.get(..HEADER_BYTES).ok_or("block-header")?)?;
                if block_id(&header) != id {
                    return Err("object-id".into());
                }
                match self.engine.submit_block(&raw) {
                    Ok(_) => self.cursor = Some(id),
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
) -> RunResult<()> {
    wire::configure(&stream)?;
    let mut peer = Peer {
        engine,
        options,
        stream,
        ingress: Budget::default(),
        egress: Budget::default(),
        cursor: None,
        blocks: BTreeMap::new(),
        block_retry: Instant::now(),
        txs: BTreeMap::new(),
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
    if hello["t"] != "hello"
        || hello["genesis"] != genesis
        || hello["network"] != id
        || hello["version"] != 1
        || hex_array(wire::text(&hello, "nonce")?)? == nonce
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
    if !engine
        .connected
        .lock()
        .map_err(|_| "node-state")?
        .insert(address)
    {
        return Err("duplicate-peer".into());
    }
    let result = (|| -> RunResult<()> {
        learn(engine, options, [address])?;
        let mut deadline = Instant::now();
        let mut last = Instant::now();
        let mut next_address = Instant::now();
        let mut tx_offset = 0;
        while engine.running() {
            if let Some(message) =
                wire::read(&mut peer.stream, PEER_MAGIC, wire::LIMIT, &mut peer.ingress)?
            {
                last = Instant::now();
                peer.message(message)?;
            }
            if last.elapsed() > Duration::from_secs(30) {
                return Err("peer-idle".into());
            }
            if peer
                .blocks
                .values()
                .any(|t| t.elapsed() > Duration::from_secs(45))
            {
                return Err("block-timeout".into());
            }
            peer.txs
                .retain(|_, t| t.elapsed() <= Duration::from_secs(15));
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
                let pool = engine.pool.lock().map_err(|_| "node-state")?;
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
    })();
    engine
        .connected
        .lock()
        .map_err(|_| "node-state")?
        .remove(&address);
    result
}
