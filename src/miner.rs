//! CPU mining over public, reward-independent node services.

use std::{
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use crate::{
    Digest, Network, RunResult, address_connection,
    header_chain::{CHECKPOINT_HEIGHT_LIMIT, HeaderChain},
    miner_cache::HeaderCache,
    node::{Client, Peer},
    pow, service_discovery,
    traffic::Traffic,
    transport::Service,
};

pub struct Config<'a> {
    pub network: Network,
    pub endpoints: &'a [Peer],
    pub discover: bool,
    pub reward: Digest,
    pub workers: u16,
    pub memory_kib: u32,
}

/// Identify the network of one user-supplied endpoint. A mismatch allows a
/// probe of the other known networks. The result still requires normal trust.
pub fn probe_endpoint(preferred: Network, endpoint: SocketAddr) -> RunResult<Peer> {
    let mut candidates = [Network::Mainnet, Network::Testnet, Network::Regtest];
    if let Some(index) = candidates.iter().position(|network| *network == preferred) {
        candidates.swap(0, index);
    }
    let mut failure = None;
    for network in candidates {
        if address_connection::endpoint(network, &endpoint.to_string()).is_err() {
            continue;
        }
        match Client::probe_public(network, endpoint, Service::Mining) {
            Ok(peer) => return Ok(peer),
            Err(error) if error.to_string() == "connection-network" => failure = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(failure.unwrap_or_else(|| "connection-endpoint-network".into()))
}

#[derive(Debug)]
pub enum Event {
    Connecting,
    Checking {
        verified_height: u32,
        reported_height: Option<u32>,
        node: usize,
        nodes: usize,
    },
    CheckpointWarning(&'static str),
    CheckpointRecovered,
    RequestingTemplate {
        verified_height: u32,
    },
    Template(Box<TemplateDetails>),
    Hashing {
        height: u32,
        peers: usize,
    },
    Batch {
        attempts: u64,
        elapsed: Duration,
    },
    Workers(Vec<pow::WorkerBatch>),
    Submitting {
        id: Digest,
        nonce: u64,
    },
    Accepted {
        height: u32,
        id: Digest,
        details: BlockDetails,
    },
    Waiting(String),
}

/// Data from the exact block acknowledged by a node, captured before the
/// next template can replace it. Acceptance is not a maturity guarantee.
#[derive(Debug, Clone, Copy, Default)]
pub struct BlockDetails {
    pub transactions: usize,
    pub fees: u64,
    pub reward: u64,
    pub bytes: usize,
    pub timestamp: u64,
    pub nonce: u64,
}

#[derive(Debug)]
pub struct TemplateDetails {
    pub source: Peer,
    pub request_time: Duration,
    pub header: pow::Header,
    pub coinbase: Digest,
    pub subsidy: u64,
    pub offered_transactions: usize,
    pub offered_fees: u64,
}

pub fn mine(
    config: Config<'_>,
    stop: &AtomicBool,
    report: impl FnMut(Event) -> bool,
) -> RunResult<()> {
    mine_inner(config, stop, report, None, None)
}

pub fn mine_metered(
    config: Config<'_>,
    stop: &AtomicBool,
    report: impl FnMut(Event) -> bool,
    traffic: &Traffic,
) -> RunResult<()> {
    mine_inner(config, stop, report, Some(traffic), None)
}

pub fn user_state_root() -> RunResult<PathBuf> {
    Ok(address_connection::user_config_root()?.join("miner-v2"))
}

pub fn mine_cached(
    config: Config<'_>,
    stop: &AtomicBool,
    report: impl FnMut(Event) -> bool,
    root: &Path,
    traffic: Option<&Traffic>,
) -> RunResult<()> {
    mine_inner(config, stop, report, traffic, Some(root))
}

struct Checkpoint {
    cache: HeaderCache,
    saved: Option<Digest>,
    attempted: Option<Instant>,
    warned: bool,
}

impl Checkpoint {
    fn save(&mut self, headers: &HeaderChain, stopping: bool) -> RunResult<bool> {
        let height = headers.tip().height.min(CHECKPOINT_HEIGHT_LIMIT);
        let id = headers.head(height).ok_or("miner-checkpoint-height")?.id();
        if height == 0
            || self.saved == Some(id)
            || (!stopping
                && self
                    .attempted
                    .is_some_and(|time| time.elapsed() < Duration::from_secs(30)))
        {
            return Ok(false);
        }
        self.attempted = Some(Instant::now());
        headers.save_miner_checkpoint(&self.cache)?;
        self.saved = Some(id);
        Ok(true)
    }
}

fn persist(
    checkpoint: &mut Option<Checkpoint>,
    headers: &HeaderChain,
    stopping: bool,
    report: &mut impl FnMut(Event) -> bool,
) {
    if let Some(checkpoint) = checkpoint {
        match checkpoint.save(headers, stopping) {
            Ok(true) if checkpoint.warned => {
                checkpoint.warned = false;
                report(Event::CheckpointRecovered);
            }
            Err(_) if !checkpoint.warned => {
                checkpoint.warned = true;
                report(Event::CheckpointWarning(
                    "Could not save verified mining headers.",
                ));
            }
            _ => {}
        }
    }
}

fn mine_inner(
    config: Config<'_>,
    stop: &AtomicBool,
    mut report: impl FnMut(Event) -> bool,
    traffic: Option<&Traffic>,
    root: Option<&Path>,
) -> RunResult<()> {
    let capacity = thread::available_parallelism().map_or(1, usize::from);
    if config.workers == 0
        || usize::from(config.workers) > capacity.min(64)
        || u32::from(config.workers) * pow::MEMORY_KIB > config.memory_kib
    {
        return Err("mining-worker-or-memory-budget".into());
    }
    let mut headers = HeaderChain::new(config.network)?;
    let mut checkpoint = match root.map(|root| HeaderCache::open(root, config.network)) {
        Some(Ok(cache)) => {
            let mut saved = None;
            let mut warned = false;
            match HeaderChain::restore_miner_checkpoint(config.network, &cache) {
                Ok(restored) => {
                    saved = Some(restored.tip().id());
                    headers = restored;
                }
                Err(error)
                    if error
                        .downcast_ref::<io::Error>()
                        .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) => {}
                Err(_) => {
                    warned = true;
                    if !report(Event::CheckpointWarning(
                        "The mining checkpoint could not be verified. Checking from genesis.",
                    )) {
                        return Ok(());
                    }
                }
            }
            Some(Checkpoint {
                cache,
                saved,
                attempted: None,
                warned,
            })
        }
        Some(Err(_)) => {
            if !report(Event::CheckpointWarning(
                "Verified mining header storage is unavailable.",
            )) {
                return Ok(());
            }
            None
        }
        None => None,
    };
    let mut running = true;
    let mut report = |event| {
        running = running && report(event);
        running
    };
    let mut backoff = 1u16;
    let mut discovery = service_discovery::Resolver::new(config.network, Service::Mining);
    if let Some(state) = &checkpoint {
        if config.discover {
            match state.cache.discoveries() {
                Ok(peers) => discovery.restore_mining(peers),
                Err(_) => {
                    if !report(Event::CheckpointWarning(
                        "Saved mining discoveries could not be verified.",
                    )) {
                        return Ok(());
                    }
                }
            }
        } else if state.cache.save_discoveries(&Default::default()).is_err() {
            return Err("Could not clear saved mining discoveries.".into());
        }
    }
    let result = 'mining: loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        if !report(Event::Connecting) {
            break Ok(());
        }
        let result = round(
            &config,
            &mut headers,
            stop,
            &mut report,
            traffic,
            &mut checkpoint,
            &mut discovery,
        );
        persist(&mut checkpoint, &headers, false, &mut report);
        match result {
            Ok(Some((height, id, details))) => {
                backoff = 1;
                if !report(Event::Accepted {
                    height,
                    id,
                    details,
                }) {
                    break Ok(());
                }
            }
            Ok(None) => backoff = 1,
            Err(error) if !stop.load(Ordering::Relaxed) => {
                if !report(Event::Waiting(error.to_string())) {
                    break Ok(());
                }
                let mut jitter = [0];
                if getrandom::getrandom(&mut jitter).is_err() {
                    break Err("os-entropy".into());
                }
                for _ in 0..(backoff * 10 + u16::from(jitter[0]) / 25) {
                    if stop.load(Ordering::Relaxed) {
                        break 'mining Ok(());
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                backoff = (backoff * 2).min(30);
            }
            Err(_) => break Ok(()),
        }
    };
    persist(&mut checkpoint, &headers, true, &mut report);
    result
}

fn round(
    config: &Config<'_>,
    headers: &mut HeaderChain,
    stop: &AtomicBool,
    report: &mut impl FnMut(Event) -> bool,
    traffic: Option<&Traffic>,
    checkpoint: &mut Option<Checkpoint>,
    discovery: &mut service_discovery::Resolver,
) -> RunResult<Option<(u32, Digest, BlockDetails)>> {
    let mut sessions = discovery.resolve(
        config.endpoints,
        config.endpoints,
        config.discover,
        stop,
        traffic,
    )?;
    let mut synced = Vec::new();
    let nodes = sessions.len();
    for (index, (peer, mut client)) in sessions.drain(..).enumerate() {
        let status_started = Instant::now();
        let status = client.status().ok();
        let status_elapsed = status_started.elapsed();
        let reported_height = status.map(|status| status.height);
        let mut cursor = None;
        let mut pending = std::collections::VecDeque::new();
        loop {
            if !report(Event::Checking {
                verified_height: headers.tip().height,
                reported_height,
                node: index + 1,
                nodes,
            }) {
                return Ok(None);
            }
            match headers.synchronize_page(&mut client, cursor, stop, &mut pending, 32) {
                Ok(Some(last)) => {
                    cursor = Some(last);
                    persist(checkpoint, headers, false, report);
                }
                Ok(None) => {
                    if config.discover
                        && discovery.retain_mining(peer, config.endpoints)
                        && let Some(state) = checkpoint
                        && state.cache.save_discoveries(discovery.retained()).is_err()
                        && !report(Event::CheckpointWarning(
                            "Could not save the discovered mining node.",
                        ))
                    {
                        return Ok(None);
                    }
                    synced.push((
                        peer,
                        client,
                        status.map(|status| status.tip),
                        status_elapsed,
                    ));
                    break;
                }
                Err(_) => break,
            }
        }
    }
    if synced.is_empty() {
        return Err("no-template-for-verified-tip".into());
    }
    if !report(Event::RequestingTemplate {
        verified_height: headers.tip().height,
    }) {
        return Ok(None);
    }
    let tip = headers.tip().id();
    // Status is a scheduling hint only. A faster endpoint cannot change
    // the independently verified best tip or relax template checks.
    synced.sort_by_key(|(_, _, advertised, duration)| (*advertised != Some(tip), *duration));
    let mut extra = [0u8; 8];
    getrandom::getrandom(&mut extra).map_err(|_| "os-entropy")?;
    let mut candidate = None;
    for (peer, client, _, _) in &mut synced {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let started = Instant::now();
        let Ok(template) = client.mining_template() else {
            continue;
        };
        if template.header.parent != tip
            || headers.check_next(&template.header, crate::now()).is_err()
        {
            continue;
        }
        let offered_transactions = template.transactions().len();
        let offered_fees = template.advertised_fees;
        let Ok(block) = template.candidate(config.reward, u64::from_be_bytes(extra)) else {
            continue;
        };
        candidate = Some((
            *peer,
            block,
            started.elapsed(),
            offered_transactions,
            offered_fees,
        ));
        // A fast provider with an empty pool should not mask another
        // synchronized provider offering payments on the same verified tip.
        if offered_transactions != 0 {
            break;
        }
    }
    let (source, mut block, request_time, offered_transactions, offered_fees) =
        candidate.ok_or("no-template-for-verified-tip")?;
    if !report(Event::Template(Box::new(TemplateDetails {
        source,
        request_time,
        header: block.header.clone(),
        coinbase: block.transactions()[0].id(),
        subsidy: crate::ledger::subsidy(block.header.height),
        offered_transactions,
        offered_fees,
    }))) {
        return Ok(None);
    }
    let mut clients: Vec<_> = synced
        .into_iter()
        .map(|(peer, client, _, _)| (peer, client))
        .collect();
    let batch = u64::from(config.workers) * 16;
    let mut first = 0u64;
    let mut discover_at = Instant::now() + Duration::from_secs(30);
    let mut refresh_at = Instant::now() + Duration::from_secs(5);
    if !report(Event::Hashing {
        height: block.header.height,
        peers: clients.len(),
    }) {
        return Ok(None);
    }
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let last = first.saturating_add(batch.saturating_sub(1));
        block.header.nonce = first;
        let started = Instant::now();
        let attempts = AtomicU64::new(0);
        let mut workers = Vec::with_capacity(usize::from(config.workers));
        let solved = pow::mine_batch(
            &block.header,
            last,
            config.workers,
            config.memory_kib,
            stop,
            &attempts,
            Some(&mut workers),
        )?;
        if !report(Event::Batch {
            attempts: attempts.load(Ordering::Relaxed),
            elapsed: started.elapsed(),
        }) || !report(Event::Workers(workers))
        {
            return Ok(None);
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if let Some(solution) = solved {
            block.header = solution;
            if !report(Event::Submitting {
                id: block.header.id(),
                nonce: block.header.nonce,
            }) {
                return Ok(None);
            }
            let mut accepted = false;
            for (_, client) in &mut clients {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if client.status().is_ok_and(|status| status.tip == tip)
                    && client.submit_block(&block).is_ok_and(|active| active)
                {
                    accepted = true;
                }
            }
            if !accepted {
                let mut fresh = discovery.resolve(
                    config.endpoints,
                    config.endpoints,
                    config.discover,
                    stop,
                    traffic,
                )?;
                for (_, client) in &mut fresh {
                    if client
                        .status()
                        .is_ok_and(|status| status.tip == block.header.id())
                        || client.submit_block(&block).is_ok_and(|active| active)
                    {
                        accepted = true;
                    }
                }
            }
            if accepted {
                headers.accept(block.header.clone(), crate::now())?;
                let details = BlockDetails {
                    transactions: block.transactions().len(),
                    fees: offered_fees,
                    reward: block.transactions()[0].body().total_output()?,
                    bytes: block.encoded_len(),
                    timestamp: block.header.time,
                    nonce: block.header.nonce,
                };
                return Ok(Some((block.header.height, block.header.id(), details)));
            }
            return Err("candidate-not-confirmed-by-submission-endpoints".into());
        }
        clients.retain_mut(|(_, client)| match client.status() {
            Ok(status) if status.tip == tip => true,
            Ok(_) => headers.synchronize(client, stop).is_ok(),
            Err(_) => false,
        });
        if clients.is_empty() || headers.tip().id() != tip {
            return Ok(None);
        }
        // A nonempty job can also miss later payments. Avoid restarting for
        // a timestamp change or oscillating between equally valuable jobs.
        if Instant::now() >= refresh_at {
            refresh_at = Instant::now() + Duration::from_secs(5);
            for (_, client) in &mut clients {
                if stop.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                if let Ok(next) = client.mining_template()
                    && next.header.parent == tip
                    && better_offer(
                        offered_transactions,
                        offered_fees,
                        next.transactions().len(),
                        next.advertised_fees,
                    )
                    && headers.check_next(&next.header, crate::now()).is_ok()
                    && next
                        .candidate(config.reward, u64::from_be_bytes(extra))
                        .is_ok()
                {
                    return Ok(None);
                }
            }
        }
        if config.discover
            && clients.len() < service_discovery::MAX_CONNECTIONS
            && Instant::now() >= discover_at
        {
            let before = clients.len();
            discovery.extend(
                &mut clients,
                config.endpoints,
                config.endpoints,
                true,
                stop,
                traffic,
            )?;
            discover_at = Instant::now() + Duration::from_secs(30);
            if clients.len() != before
                && !report(Event::Hashing {
                    height: block.header.height,
                    peers: clients.len(),
                })
            {
                return Ok(None);
            }
        }
        first = last.checked_add(1).ok_or("mining-nonce-range")?;
    }
}

fn better_offer(count: usize, fees: u64, next_count: usize, next_fees: u64) -> bool {
    next_fees > fees || (next_fees == fees && next_count > count)
}

#[test]
fn refresh_only_for_more_fees_or_more_payments_at_equal_fees() {
    assert!(better_offer(0, 0, 1, 1));
    assert!(better_offer(1, 5, 2, 7));
    assert!(better_offer(1, 5, 2, 5));
    assert!(!better_offer(2, 7, 2, 7));
    assert!(!better_offer(2, 7, 3, 6));
}
