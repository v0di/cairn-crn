use std::cmp::Ordering;

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use num_bigint::BigUint;
use sha2::{Digest, Sha256};

use crate::{
    Result,
    codec::{HEADER_BYTES, Header, Id},
    require,
};

pub const MAX_MONEY: u64 = 3_700_000_000_000_000;
const SUBSIDY_EPOCH: u32 = 370_000;
const SUBSIDY_TAIL_EPOCH: u32 = 33;
const MAINNET_ID: u32 = 6;
const TESTNET_ID: u32 = 7;
const REGTEST_ID: u32 = 8;
pub const GENESIS_TIME: u64 = 1_794_614_400;
pub const MAX_HASHES: u32 = 5_000_000;

#[derive(Clone, Copy)]
pub struct Network {
    pub id: u32,
    interval: i128,
    half_life: i128,
    initial_bits: usize,
    limit_bits: usize,
    pub maturity: u32,
    genesis_nonce: u64,
    genesis_time: u64,
}

impl Network {
    pub fn named(name: &str) -> Result<Self> {
        let (
            id,
            interval,
            half_life,
            initial_bits,
            limit_bits,
            maturity,
            genesis_nonce,
            genesis_time,
        ) = match name {
            "mainnet" => (
                MAINNET_ID,
                300,
                172_800,
                240,
                244,
                100,
                314_230,
                1_795_478_400,
            ),
            "testnet" => (TESTNET_ID, 300, 172_800, 248, 252, 100, 58, 1_795_478_400),
            "regtest" => (REGTEST_ID, 10, 60, 252, 255, 3, 41, GENESIS_TIME),
            _ => return Err("network"),
        };
        Ok(Self {
            id,
            interval,
            half_life,
            initial_bits,
            limit_bits,
            maturity,
            genesis_nonce,
            genesis_time,
        })
    }

    pub fn genesis(self) -> Header {
        Header {
            version: 1,
            network: self.id,
            height: 0,
            parent: [0; 32],
            merkle: merkle(&[]),
            time: self.genesis_time,
            target: limited_target(max_target(self.initial_bits)),
            nonce: self.genesis_nonce,
        }
    }

    pub fn name(self) -> &'static str {
        match self.id {
            MAINNET_ID => "mainnet",
            TESTNET_ID => "testnet",
            _ => "regtest",
        }
    }

    pub fn block_interval_seconds(self) -> u64 {
        self.interval as u64
    }

    pub fn is_regtest(self) -> bool {
        self.id == REGTEST_ID
    }

    pub fn address_prefix(self) -> &'static str {
        match self.id {
            MAINNET_ID => "crn37",
            TESTNET_ID => "tcrn37",
            _ => "rcrn37",
        }
    }

    /// The profile and invitation namespace isolates replacement chains.
    pub fn storage_name(self) -> &'static str {
        match self.id {
            MAINNET_ID => "mainnet-37m",
            TESTNET_ID => "testnet-37m",
            _ => "regtest-37m",
        }
    }

    pub fn port(self) -> u16 {
        match self.id {
            MAINNET_ID => 49_371,
            TESTNET_ID => 59_371,
            _ => 39_371,
        }
    }
}

fn tagged(tag: &[u8]) -> Sha256 {
    let mut digest = Sha256::new();
    digest.update(b"CAIRN/1/");
    digest.update(tag);
    digest.update([0]);
    digest
}

pub fn hash(tag: &[u8], fields: &[&[u8]]) -> Id {
    let mut digest = tagged(tag);
    for bytes in fields {
        digest.update(bytes);
    }
    digest.finalize().into()
}

pub fn block_id(header: &Header) -> Id {
    hash(b"block", &[&header.encode()])
}

pub fn tx_id(raw: &[u8]) -> Id {
    hash(b"tx", &[raw])
}

pub fn merkle(ids: &[Id]) -> Id {
    fn tree(ids: &[Id]) -> Id {
        match ids {
            [] => hash(b"empty", &[]),
            [id] => hash(b"leaf", &[id]),
            _ => {
                let (left, right) = ids.split_at(ids.len().next_power_of_two() / 2);
                hash(b"branch", &[&tree(left), &tree(right)])
            }
        }
    }
    hash(b"merkle", &[&(ids.len() as u32).to_be_bytes(), &tree(ids)])
}

fn max_target(bits: usize) -> BigUint {
    (BigUint::from(1u8) << bits) - 1u8
}

fn limited_target(value: BigUint) -> Id {
    let bytes = value.to_bytes_be();
    let mut result = [0; 32];
    result[32 - bytes.len()..].copy_from_slice(&bytes);
    result
}

pub fn subsidy(height: u32) -> u64 {
    let Some(index) = height.checked_sub(1) else {
        return 0;
    };
    let epoch = index / SUBSIDY_EPOCH;
    if epoch >= SUBSIDY_TAIL_EPOCH {
        let tail_index = index - SUBSIDY_EPOCH * SUBSIDY_TAIL_EPOCH;
        return u64::from(u64::from(tail_index) < (MAX_MONEY >> SUBSIDY_TAIL_EPOCH));
    }
    let remaining = MAX_MONEY >> epoch;
    let budget = remaining - (remaining >> 1);
    let interval = u64::from(SUBSIDY_EPOCH);
    let position = u64::from(index % SUBSIDY_EPOCH);
    // Allocate indivisible grains at the start of the epoch, then pay its quotient.
    budget / interval + u64::from(position < budget % interval)
}

pub fn asert(net: Network, height: u32, time: u64) -> Id {
    let offset =
        i128::from(time) - i128::from(net.genesis_time) - net.interval * i128::from(height);
    let exp = offset * 65_536 / net.half_life;
    let shift = exp >> 16;
    let limit = max_target(net.limit_bits);
    if shift > 256 {
        return limited_target(limit);
    }
    if shift < -512 {
        return limited_target(BigUint::from(1u8));
    }
    let frac = exp - (shift << 16);
    let factor = 65_536
        + ((195_766_423_245_049 * frac
            + 971_821_376 * frac * frac
            + 5_127 * frac * frac * frac
            + (1 << 47))
            >> 48);
    let scaled = max_target(net.initial_bits) * (factor as u32);
    let scaled = if shift < 0 {
        scaled >> (-shift as usize)
    } else {
        scaled << (shift as usize)
    };
    limited_target((scaled >> 16usize).max(BigUint::from(1u8)).min(limit))
}

pub fn work(target: &Id) -> Result<BigUint> {
    require(*target != [0; 32], "target-range")?;
    Ok((BigUint::from(1u8) << 256usize) / (BigUint::from_bytes_be(target) + 1u8))
}

pub fn check_header(
    net: Network,
    header: &Header,
    ancestors: &[&Header],
    clock: u64,
) -> Result<()> {
    let parent = ancestors.last().ok_or("stored-parent")?;
    require(
        header.version == 1 && header.network == net.id,
        "block-identity",
    )?;
    require(
        parent.height.checked_add(1) == Some(header.height) && header.parent == block_id(parent),
        "parent-height",
    )?;
    require(
        header.target == asert(net, parent.height, parent.time),
        "difficulty",
    )?;
    require(block_id(header) <= header.target, "pow")?;
    let mut times: Vec<_> = ancestors
        .iter()
        .rev()
        .take(11)
        .map(|parent| parent.time)
        .collect();
    times.sort_unstable();
    require(
        header.time > times[times.len() / 2] && header.time <= i64::MAX as u64,
        "timestamp",
    )?;
    require(header.time <= clock.saturating_add(120), "future")
}

const FIELD: Id = [
    0xed, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f,
];
const ORDER: Id = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];
const WEAK: [Id; 5] = [
    [0; 32],
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0xec, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x05,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0x7a,
    ],
];

fn little_less(a: &Id, b: &Id) -> bool {
    a.iter().rev().cmp(b.iter().rev()) == Ordering::Less
}

pub fn canonical_point(point: &Id) -> bool {
    let mut y = *point;
    y[31] &= 0x7f;
    little_less(&y, &FIELD) && !WEAK.contains(&y)
}

pub fn verify_signature(pubkey: &Id, message: &[u8], signature: &[u8; 64]) -> bool {
    let (r, s) = signature.split_at(32);
    let (Ok(r), Ok(s)) = (<&Id>::try_from(r), <&Id>::try_from(s)) else {
        return false;
    };
    canonical_point(pubkey)
        && canonical_point(r)
        && little_less(s, &ORDER)
        && VerifyingKey::from_bytes(pubkey).is_ok_and(|key| {
            key.verify(message, &Signature::from_bytes(signature))
                .is_ok()
        })
}

pub struct Scan {
    pub attempts: u32,
    pub solution: Option<(u64, Id)>,
    pub exhausted_nonce: bool,
}

pub fn scan(header: &Header, limit: u32) -> Result<Scan> {
    require(limit > 0 && limit <= MAX_HASHES, "hash-budget")?;
    require(
        matches!(header.network, MAINNET_ID | TESTNET_ID | REGTEST_ID) && header.target != [0; 32],
        "block-identity",
    )?;
    let mut prefix = tagged(b"block");
    prefix.update(&header.encode()[..HEADER_BYTES - 8]);
    for (offset, nonce) in (header.nonce..=u64::MAX).take(limit as usize).enumerate() {
        let mut round = prefix.clone();
        round.update(nonce.to_be_bytes());
        let result: Id = round.finalize().into();
        if result <= header.target {
            return Ok(Scan {
                attempts: (offset + 1) as u32,
                solution: Some((nonce, result)),
                exhausted_nonce: false,
            });
        }
        if nonce == u64::MAX {
            return Ok(Scan {
                attempts: (offset + 1) as u32,
                solution: None,
                exhausted_nonce: true,
            });
        }
    }
    Ok(Scan {
        attempts: limit,
        solution: None,
        exhausted_nonce: false,
    })
}
