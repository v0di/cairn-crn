use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use argon2::{Algorithm, Argon2, Block, Params, Version};
use num_bigint::BigUint;

use crate::{Digest, Network, Reader, Result, crypto, require};

pub const HEADER_BYTES: usize = 218;
pub const MEMORY_KIB: u32 = 65_536;
pub const PASSES: u32 = 2;
pub const LANES: u32 = 1;

/// Measurements for one worker's latest nonce batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerBatch {
    pub first: u64,
    pub last: u64,
    pub stride: u16,
    pub attempts: u64,
    pub elapsed: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub network: Network,
    pub height: u32,
    pub parent: Digest,
    pub witness_root: Digest,
    pub time: u64,
    pub target: Digest,
    pub nonce: u64,
}

impl Header {
    pub fn encode(&self) -> [u8; HEADER_BYTES] {
        let mut bytes = [0; HEADER_BYTES];
        bytes[..2].copy_from_slice(&1u16.to_be_bytes());
        bytes[2..6].copy_from_slice(&self.network.id().to_be_bytes());
        bytes[6..10].copy_from_slice(&self.height.to_be_bytes());
        bytes[10..74].copy_from_slice(&self.parent);
        bytes[74..138].copy_from_slice(&self.witness_root);
        bytes[138..146].copy_from_slice(&self.time.to_be_bytes());
        bytes[146..210].copy_from_slice(&self.target);
        bytes[210..].copy_from_slice(&self.nonce.to_be_bytes());
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() == HEADER_BYTES, "header-size")?;
        let mut bytes = Reader(bytes);
        require(u16::from_be_bytes(bytes.fixed()?) == 1, "header-version")?;
        let header = Self {
            network: Network::from_id(u32::from_be_bytes(bytes.fixed()?))?,
            height: u32::from_be_bytes(bytes.fixed()?),
            parent: bytes.fixed()?,
            witness_root: bytes.fixed()?,
            time: u64::from_be_bytes(bytes.fixed()?),
            target: bytes.fixed()?,
            nonce: u64::from_be_bytes(bytes.fixed()?),
        };
        bytes.end()?;
        require(header.target != [0; 64], "target-range")?;
        Ok(header)
    }

    pub fn id(&self) -> Digest {
        crypto::hash(8, &[&self.encode()])
    }

    pub fn challenge(&self) -> Digest {
        crypto::hash(9, &[&self.encode()])
    }

    pub fn salt(&self) -> [u8; 32] {
        let digest = crypto::hash(
            10,
            &[
                &self.network.id().to_be_bytes(),
                &1u16.to_be_bytes(),
                &self.parent,
                &self.height.to_be_bytes(),
            ],
        );
        let mut salt = [0; 32];
        salt.copy_from_slice(&digest[..32]);
        salt
    }
}

struct Scratch {
    function: Argon2<'static>,
    blocks: Vec<Block>,
}

impl Scratch {
    fn allocate(memory_kib: u32, passes: u32, lanes: u32) -> Result<Self> {
        let params = Params::new(memory_kib, passes, lanes, Some(64)).map_err(|_| "pow-profile")?;
        let count = params.block_count();
        let mut blocks = Vec::new();
        blocks.try_reserve_exact(count).map_err(|_| "pow-memory")?;
        blocks.resize(count, Block::default());
        Ok(Self {
            function: Argon2::new(Algorithm::Argon2d, Version::V0x13, params),
            blocks,
        })
    }

    fn tag(&mut self, header: &Header) -> Result<Digest> {
        let mut tag = [0; 64];
        self.function
            .hash_password_into_with_memory(
                &header.challenge(),
                &header.salt(),
                &mut tag,
                &mut self.blocks,
            )
            .map_err(|_| "pow-computation")?;
        Ok(tag)
    }
}

pub struct Verifier(Scratch);

pub(crate) struct VerifiedHeader(Header);

impl VerifiedHeader {
    pub(crate) fn matches(&self, header: &Header) -> bool {
        &self.0 == header
    }
}

impl Verifier {
    pub fn new() -> Result<Self> {
        Ok(Self(Scratch::allocate(MEMORY_KIB, PASSES, LANES)?))
    }

    pub fn tag(&mut self, header: &Header) -> Result<Digest> {
        self.0.tag(header)
    }

    pub fn verify(&mut self, header: &Header) -> Result<()> {
        require(header.target != [0; 64], "target-range")?;
        require(self.tag(header)? <= header.target, "proof-of-work")
    }

    pub(crate) fn prove(&mut self, header: &Header) -> Result<VerifiedHeader> {
        self.verify(header)?;
        Ok(VerifiedHeader(header.clone()))
    }
}

pub fn work(target: &Digest) -> Result<BigUint> {
    require(*target != [0; 64], "target-range")?;
    Ok((BigUint::from(1u8) << 512usize) / (BigUint::from_bytes_be(target) + 1u8))
}

pub fn mine(
    header: &Header,
    last_nonce: u64,
    workers: u16,
    memory_budget_kib: u32,
    cancelled: &AtomicBool,
) -> Result<Option<Header>> {
    mine_counted(
        header,
        last_nonce,
        workers,
        memory_budget_kib,
        cancelled,
        &AtomicU64::new(0),
    )
}

pub(crate) fn mine_counted(
    header: &Header,
    last_nonce: u64,
    workers: u16,
    memory_budget_kib: u32,
    cancelled: &AtomicBool,
    attempts: &AtomicU64,
) -> Result<Option<Header>> {
    mine_batch(
        header,
        last_nonce,
        workers,
        memory_budget_kib,
        cancelled,
        attempts,
        None,
    )
}

pub(crate) fn mine_batch(
    header: &Header,
    last_nonce: u64,
    workers: u16,
    memory_budget_kib: u32,
    cancelled: &AtomicBool,
    attempts: &AtomicU64,
    mut reports: Option<&mut Vec<WorkerBatch>>,
) -> Result<Option<Header>> {
    require(
        header.target != [0; 64] && header.nonce <= last_nonce,
        "mining-range",
    )?;
    let capacity = thread::available_parallelism().map_or(1, usize::from);
    require(
        workers != 0 && usize::from(workers) <= capacity.min(64),
        "mining-workers",
    )?;
    require(
        u32::from(workers) * MEMORY_KIB <= memory_budget_kib,
        "mining-memory-budget",
    )?;
    if cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let mut scratch = Vec::with_capacity(usize::from(workers));
    for _ in 0..workers {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        scratch.push(Scratch::allocate(MEMORY_KIB, PASSES, LANES)?);
    }
    let done = AtomicBool::new(false);
    let measure = reports.is_some();
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(scratch.len());
        for (index, mut scratch) in scratch.into_iter().enumerate() {
            let Some(first) = header
                .nonce
                .checked_add(index as u64)
                .filter(|nonce| *nonce <= last_nonce)
            else {
                break;
            };
            let done = &done;
            let result = thread::Builder::new().spawn_scoped(scope, move || {
                let started = measure.then(Instant::now);
                let mut count = 0u64;
                let mut solved = None;
                let mut candidate = header.clone();
                candidate.nonce = first;
                while !cancelled.load(Ordering::Relaxed) && !done.load(Ordering::Relaxed) {
                    let tag = scratch
                        .tag(&candidate)
                        .inspect_err(|_| done.store(true, Ordering::Relaxed))?;
                    attempts.fetch_add(1, Ordering::Relaxed);
                    count = count.saturating_add(1);
                    if tag <= candidate.target {
                        solved = (!done.swap(true, Ordering::Relaxed)).then_some(candidate);
                        break;
                    }
                    let Some(next) = candidate
                        .nonce
                        .checked_add(u64::from(workers))
                        .filter(|nonce| *nonce <= last_nonce)
                    else {
                        break;
                    };
                    candidate.nonce = next;
                }
                Ok((
                    solved,
                    started.map(|start| WorkerBatch {
                        first,
                        last: last_nonce - (last_nonce - first) % u64::from(workers),
                        stride: workers,
                        attempts: count,
                        elapsed: start.elapsed(),
                    }),
                ))
            });
            match result {
                Ok(handle) => handles.push(handle),
                Err(_) => {
                    done.store(true, Ordering::Relaxed);
                    for handle in handles {
                        let _ = handle.join();
                    }
                    return Err("mining-thread");
                }
            }
        }
        let mut found = None;
        let mut error = None;
        for handle in handles {
            match handle.join().unwrap_or(Err("mining-worker-panic")) {
                Ok((solution, sample)) => {
                    if solution.is_some() {
                        found = solution;
                    }
                    if let (Some(output), Some(sample)) = (reports.as_deref_mut(), sample) {
                        output.push(sample);
                    }
                }
                Err(reason) => {
                    done.store(true, Ordering::Relaxed);
                    error = Some(reason);
                }
            }
        }
        error.map_or_else(
            || Ok(found.filter(|_| !cancelled.load(Ordering::Relaxed))),
            Err,
        )
    })
}

#[cfg(feature = "bench-profile")]
pub fn benchmark_profile(
    memory: u32,
    passes: u32,
    lanes: u32,
    count: u32,
) -> Result<Vec<std::time::Duration>> {
    require(
        [65_536, 131_072, 262_144, 524_288].contains(&memory)
            && (1..=3).contains(&passes)
            && [1, 2, 4].contains(&lanes)
            && (1..=100).contains(&count),
        "benchmark-profile",
    )?;
    let mut scratch = Scratch::allocate(memory, passes, lanes)?;
    let mut header = Header {
        network: Network::Regtest,
        height: 1,
        parent: [1; 64],
        witness_root: [2; 64],
        time: 1_800_000_000,
        target: [0x7f; 64],
        nonce: 0,
    };
    (0..count)
        .map(|nonce| {
            header.nonce = u64::from(nonce);
            let start = std::time::Instant::now();
            std::hint::black_box(scratch.tag(&header)?);
            Ok(start.elapsed())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_worker_counts_final_nonce_and_respects_cancellation() {
        let mut header = crate::ledger::Block::genesis(Network::Regtest).header;
        header.target = [u8::MAX; 64];
        header.nonce = u64::MAX;
        let stop = AtomicBool::new(false);
        let attempts = AtomicU64::new(0);
        let mut stats = Vec::new();
        let solution = mine_batch(
            &header,
            u64::MAX,
            1,
            MEMORY_KIB,
            &stop,
            &attempts,
            Some(&mut stats),
        )
        .unwrap()
        .unwrap();
        assert_eq!(solution, header);
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        assert_eq!(stats.len(), 1);
        let worker = &stats[0];
        assert_eq!(
            (worker.first, worker.last, worker.stride, worker.attempts),
            (u64::MAX, u64::MAX, 1, 1)
        );
        stop.store(true, Ordering::Relaxed);
        stats.clear();
        assert!(
            mine_batch(
                &header,
                u64::MAX,
                1,
                MEMORY_KIB,
                &stop,
                &attempts,
                Some(&mut stats)
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        assert!(stats.is_empty());
    }
}
