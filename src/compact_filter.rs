//! Versioned compact block filters. Their hashes are service metadata.

use std::collections::BTreeSet;

use crate::{Digest, Reader, Result, crypto, ledger::Block, require, transaction::Outpoint};

const VERSION: u8 = 1;
const P: u32 = 19;
const M: u64 = 784_931;
const MAX_ELEMENTS: u32 = 16_384;
pub(crate) const MAX_BYTES: usize = 64 * 1024;

fn mapped(block: &Digest, kind: u8, id: &Digest, index: u32, range: u64) -> u64 {
    let digest = crypto::hash(25, &[block, &[kind], id, &index.to_be_bytes()]);
    let mut first = [0; 8];
    first.copy_from_slice(&digest[..8]);
    ((u128::from(u64::from_be_bytes(first)) * u128::from(range)) >> 64) as u64
}

pub struct Filter {
    values: Vec<u64>,
}

impl Filter {
    pub fn for_block(block: &Block) -> Result<Self> {
        let id = block.header.id();
        let mut entries = BTreeSet::new();
        for tx in block.transactions() {
            entries.extend(tx.body().outputs.iter().map(|output| (0, output.owner, 0)));
            entries.extend(
                tx.body()
                    .inputs
                    .iter()
                    .map(|point| (1, point.txid, point.index)),
            );
        }
        require(
            entries.len() <= MAX_ELEMENTS as usize,
            "filter-element-limit",
        )?;
        let range = entries.len() as u64 * M;
        let mut values: Vec<_> = entries
            .into_iter()
            .map(|(kind, identifier, index)| mapped(&id, kind, &identifier, index, range))
            .collect();
        values.sort_unstable();
        Ok(Self { values })
    }

    pub fn matches_owner(&self, block: &Digest, owner: &Digest) -> bool {
        self.matches(block, 0, owner, 0)
    }

    pub fn matches_spend(&self, block: &Digest, point: &Outpoint) -> bool {
        self.matches(block, 1, &point.txid, point.index)
    }

    fn matches(&self, block: &Digest, kind: u8, id: &Digest, index: u32) -> bool {
        let range = self.values.len() as u64 * M;
        self.values
            .binary_search(&mapped(block, kind, id, index, range))
            .is_ok()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![VERSION];
        bytes.extend_from_slice(&(self.values.len() as u32).to_be_bytes());
        let mut cursor = 0;
        let mut previous = 0;
        for &value in &self.values {
            let delta = value - previous;
            for _ in 0..delta >> P {
                write_bit(&mut bytes, &mut cursor, true);
            }
            write_bit(&mut bytes, &mut cursor, false);
            for bit in (0..P).rev() {
                write_bit(&mut bytes, &mut cursor, delta & (1 << bit) != 0);
            }
            previous = value;
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= MAX_BYTES, "filter-length")?;
        let mut input = Reader(bytes);
        require(input.fixed::<1>()? == [VERSION], "filter-version")?;
        let count = u32::from_be_bytes(input.fixed()?);
        require(count <= MAX_ELEMENTS, "filter-element-limit")?;
        require(
            count as usize * (P as usize + 1) <= input.0.len() * 8,
            "filter-truncated",
        )?;
        let limit = u64::from(count) * M;
        let mut bits = Bits {
            bytes: input.0,
            cursor: 0,
        };
        let mut values = Vec::with_capacity(count as usize);
        let mut value = 0;
        for _ in 0..count {
            let mut quotient = 0;
            while bits.next()? {
                quotient += 1;
                require(quotient <= limit >> P, "filter-range")?;
            }
            let mut remainder = 0;
            for _ in 0..P {
                remainder = remainder << 1 | u64::from(bits.next()?);
            }
            value += quotient << P | remainder;
            require(value < limit, "filter-range")?;
            values.push(value);
        }
        require(
            bits.bytes.len() == bits.cursor.div_ceil(8),
            "filter-padding",
        )?;
        while bits.cursor < bits.bytes.len() * 8 {
            require(!bits.next()?, "filter-padding")?;
        }
        Ok(Self { values })
    }

    pub fn commitment(bytes: &[u8], block: &Digest, prior: &Digest) -> Digest {
        crypto::hash(26, &[block, prior, bytes])
    }
}

fn write_bit(bytes: &mut Vec<u8>, cursor: &mut usize, set: bool) {
    let bit = *cursor % 8;
    if bit == 0 {
        bytes.push(0);
    }
    if set && let Some(last) = bytes.last_mut() {
        *last |= 0x80 >> bit;
    }
    *cursor += 1;
}

struct Bits<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl Bits<'_> {
    fn next(&mut self) -> Result<bool> {
        let byte = self.bytes.get(self.cursor / 8).ok_or("filter-truncated")?;
        let set = byte & (0x80 >> (self.cursor % 8)) != 0;
        self.cursor += 1;
        Ok(set)
    }
}
