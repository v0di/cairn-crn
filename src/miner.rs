//! CPU mining over public, reward-independent node services.

use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use crate::{
    Digest, Network, RunResult, header_chain::HeaderChain, node::Peer, pow, service_discovery,
    traffic::Traffic, transport::Service,
};

pub struct Config<'a> {
    pub network: Network,
    pub endpoints: &'a [Peer],
    pub discover: bool,
    pub reward: Digest,
    pub workers: u16,
    pub memory_kib: u32,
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
    },
    Waiting(String),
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
    mine_inner(config, stop, report, None)
}

pub fn mine_metered(
    config: Config<'_>,
    stop: &AtomicBool,
    report: impl FnMut(Event) -> bool,
    traffic: &Traffic,
) -> RunResult<()> {
    mine_inner(config, stop, report, Some(traffic))
}

fn mine_inner(
    config: Config<'_>,
    stop: &AtomicBool,
    mut report: impl FnMut(Event) -> bool,
    traffic: Option<&Traffic>,
) -> RunResult<()> {
    let capacity = thread::available_parallelism().map_or(1, usize::from);
    if config.workers == 0
        || usize::from(config.workers) > capacity.min(64)
        || u32::from(config.workers) * pow::MEMORY_KIB > config.memory_kib
    {
        return Err("mining-worker-or-memory-budget".into());
    }
    let mut headers = HeaderChain::new(config.network)?;
    let mut backoff = 1u16;
    while !stop.load(Ordering::Relaxed) {
        if !report(Event::Connecting) {
            break;
        }
        match round(&config, &mut headers, stop, &mut report, traffic) {
            Ok(Some((height, id))) => {
                backoff = 1;
                if !report(Event::Accepted { height, id }) {
                    return Ok(());
                }
            }
            Ok(None) => backoff = 1,
            Err(error) if !stop.load(Ordering::Relaxed) => {
                if !report(Event::Waiting(error.to_string())) {
                    break;
                }
                let mut jitter = [0];
                getrandom::getrandom(&mut jitter).map_err(|_| "os-entropy")?;
                for _ in 0..(backoff * 10 + u16::from(jitter[0]) / 25) {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                backoff = (backoff * 2).min(30);
            }
            Err(_) => break,
        }
    }
    Ok(())
}

fn round(
    config: &Config<'_>,
    headers: &mut HeaderChain,
    stop: &AtomicBool,
    report: &mut impl FnMut(Event) -> bool,
    traffic: Option<&Traffic>,
) -> RunResult<Option<(u32, Digest)>> {
    let mut sessions = service_discovery::connect_metered(
        config.network,
        config.endpoints,
        Service::Mining,
        config.discover,
        stop,
        traffic,
    )?;
    let mut synced = Vec::new();
    let nodes = sessions.len();
    for (index, (peer, mut client)) in sessions.drain(..).enumerate() {
        let reported_height = client.status().ok().map(|status| status.height);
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
                Ok(Some(last)) => cursor = Some(last),
                Ok(None) => {
                    synced.push((peer, client));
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
    let template = synced
        .iter_mut()
        .find_map(|(peer, client)| {
            let started = Instant::now();
            let template = client.mining_template().ok()?;
            if template.header.parent != tip
                || headers.check_next(&template.header, crate::now()).is_err()
            {
                return None;
            }
            Some((*peer, template, started.elapsed()))
        })
        .ok_or("no-template-for-verified-tip")?;
    let (source, template, request_time) = template;
    let mut extra = [0u8; 8];
    getrandom::getrandom(&mut extra).map_err(|_| "os-entropy")?;
    let mut block = template.subsidy_only(config.reward, u64::from_be_bytes(extra))?;
    if !report(Event::Template(Box::new(TemplateDetails {
        source,
        request_time,
        header: block.header.clone(),
        coinbase: block.transactions()[0].id(),
        subsidy: crate::ledger::subsidy(block.header.height),
        offered_transactions: template.transactions().len(),
        offered_fees: template.advertised_fees,
    }))) {
        return Ok(None);
    }
    let mut clients = synced;
    let batch = u64::from(config.workers) * 16;
    let mut first = 0u64;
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
                let mut fresh = service_discovery::connect_metered(
                    config.network,
                    config.endpoints,
                    Service::Mining,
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
                return Ok(Some((block.header.height, block.header.id())));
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
        first = last.checked_add(1).ok_or("mining-nonce-range")?;
    }
}
