//! The encrypted wallet cache stores a versioned, bounded snapshot of scan state.

use super::{LocalCoin, Movement, Undo, WalletScan};
use crate::{
    Digest, MAX_MONEY, Network, Reader, RunResult,
    ledger::Block,
    require,
    transaction::{MAX_ITEMS, Outpoint},
    wallet_cache::SCAN_CACHE_LIMIT,
};
use std::collections::BTreeMap;

const FORMAT: &[u8] = b"CRNSCAN1";
const DIGEST_BYTES: usize = size_of::<Digest>();
const COUNT_BYTES: usize = size_of::<u32>();
const POINT_BYTES: usize = DIGEST_BYTES + COUNT_BYTES;
const COIN_BYTES: usize = 12;
const MOVEMENT_BYTES: usize = DIGEST_BYTES + 21;

impl WalletScan {
    pub(crate) fn encode_checkpoint(&self, trusted: Option<Digest>) -> RunResult<Vec<u8>> {
        let mut size = FORMAT.len() + DIGEST_BYTES + 1 + 4 * COUNT_BYTES;
        if trusted.is_some() {
            size += DIGEST_BYTES;
        }
        size = size
            .saturating_add(self.scanned.len().saturating_mul(DIGEST_BYTES))
            .saturating_add(self.coins.len().saturating_mul(POINT_BYTES + COIN_BYTES))
            .saturating_add(self.history.len().saturating_mul(MOVEMENT_BYTES));
        for undo in self.undo.values() {
            size = size.saturating_add(3 * COUNT_BYTES);
            size = undo.coins.values().fold(size, |total, coin| {
                total.saturating_add(POINT_BYTES + 1 + coin.map_or(0, |_| COIN_BYTES))
            });
        }
        require(
            self.owners.len() == 1 && size <= SCAN_CACHE_LIMIT,
            "scan-cache-size",
        )?;
        let owner = self.owners.first().ok_or("scan-cache-owner")?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size)?;
        bytes.extend_from_slice(FORMAT);
        bytes.extend_from_slice(owner);
        bytes.push(u8::from(trusted.is_some()));
        if let Some(id) = trusted {
            bytes.extend_from_slice(&id);
        }
        write_count(&mut bytes, self.scanned.len());
        for id in &self.scanned {
            bytes.extend_from_slice(id);
        }
        write_count(&mut bytes, self.coins.len());
        for (point, coin) in &self.coins {
            write_point(&mut bytes, point);
            write_coin(&mut bytes, coin);
        }
        write_count(&mut bytes, self.history.len());
        for entry in &self.history {
            bytes.extend_from_slice(&entry.id);
            bytes.extend_from_slice(&entry.height.to_be_bytes());
            bytes.extend_from_slice(&entry.timestamp.to_be_bytes());
            bytes.extend_from_slice(&entry.grains.to_be_bytes());
            bytes.push(u8::from(entry.coinbase));
        }
        write_count(&mut bytes, self.undo.len());
        for (height, undo) in &self.undo {
            bytes.extend_from_slice(&height.to_be_bytes());
            write_count(&mut bytes, undo.entries);
            write_count(&mut bytes, undo.coins.len());
            for (point, previous) in &undo.coins {
                write_point(&mut bytes, point);
                bytes.push(u8::from(previous.is_some()));
                if let Some(coin) = previous {
                    write_coin(&mut bytes, coin);
                }
            }
        }
        debug_assert_eq!(bytes.len(), size);
        Ok(bytes)
    }

    pub(crate) fn decode_checkpoint(
        network: Network,
        owner: Digest,
        trusted: Option<Digest>,
        bytes: &[u8],
    ) -> RunResult<Self> {
        require(bytes.len() <= SCAN_CACHE_LIMIT, "scan-cache-size")?;
        let mut reader = Reader(bytes);
        require(reader.take(FORMAT.len())? == FORMAT, "scan-cache-version")?;
        require(reader.fixed::<DIGEST_BYTES>()? == owner, "scan-cache-owner")?;
        let stored_node = read_flag(&mut reader)?
            .then(|| reader.fixed())
            .transpose()?;
        require(stored_node == trusted, "scan-cache-trust")?;

        let count = read_count(&mut reader, DIGEST_BYTES)?;
        let (ids, _) = reader
            .take(count * DIGEST_BYTES)?
            .as_chunks::<DIGEST_BYTES>();
        require(
            ids.first() == Some(&Block::genesis(network).header.id()),
            "scan-cache-genesis",
        )?;
        let scanned = ids.to_vec();
        let tip = (count - 1) as u32;

        let mut coins = BTreeMap::new();
        for _ in 0..read_count(&mut reader, POINT_BYTES + COIN_BYTES)? {
            let point = read_point(&mut reader)?;
            let coin = read_coin(&mut reader, tip.saturating_add(network.maturity()))?;
            require(coins.insert(point, coin).is_none(), "scan-cache-point")?;
        }
        let count = read_count(&mut reader, MOVEMENT_BYTES)?;
        let mut history = Vec::new();
        history.try_reserve_exact(count)?;
        let mut previous_height = 0;
        let mut affected_blocks = 0;
        for _ in 0..count {
            let id = reader.fixed()?;
            let height = u32::from_be_bytes(reader.fixed()?);
            let timestamp = u64::from_be_bytes(reader.fixed()?);
            let grains = i64::from_be_bytes(reader.fixed()?);
            let coinbase = read_flag(&mut reader)?;
            require(
                height > 0
                    && height >= previous_height
                    && height <= tip
                    && grains.unsigned_abs() <= MAX_MONEY,
                "scan-cache-movement",
            )?;
            affected_blocks += usize::from(height != previous_height);
            previous_height = height;
            history.push(Movement {
                id,
                height,
                timestamp,
                grains,
                coinbase,
            });
        }
        let mut undo = BTreeMap::new();
        let count = read_count(&mut reader, 3 * COUNT_BYTES)?;
        require(count == affected_blocks, "scan-cache-undo-count")?;
        for _ in 0..count {
            let height = u32::from_be_bytes(reader.fixed()?);
            let entries = u32::from_be_bytes(reader.fixed()?) as usize;
            require(
                history
                    .get(entries)
                    .is_some_and(|entry| entry.height == height)
                    && (entries == 0 || history[entries - 1].height < height),
                "scan-cache-undo-height",
            )?;
            let count = read_count(&mut reader, POINT_BYTES + 1)?;
            require(count > 0, "scan-cache-undo-empty")?;
            let mut points = BTreeMap::new();
            for _ in 0..count {
                let point = read_point(&mut reader)?;
                let previous = read_flag(&mut reader)?
                    .then(|| read_coin(&mut reader, height.saturating_add(network.maturity())))
                    .transpose()?;
                require(points.insert(point, previous).is_none(), "scan-cache-point")?;
            }
            require(
                undo.insert(
                    height,
                    Undo {
                        coins: points,
                        entries,
                    },
                )
                .is_none(),
                "scan-cache-undo-height",
            )?;
        }
        reader.end()?;
        Ok(Self {
            network,
            owners: [owner].into(),
            scanned,
            coins,
            history,
            undo,
        })
    }
}

fn write_count(bytes: &mut Vec<u8>, count: usize) {
    // The encoded size is checked before writing, so every count fits a u32.
    bytes.extend_from_slice(&(count as u32).to_be_bytes());
}

fn read_count(reader: &mut Reader<'_>, minimum_size: usize) -> crate::Result<usize> {
    let count = u32::from_be_bytes(reader.fixed()?) as usize;
    require(count <= reader.0.len() / minimum_size, "scan-cache-count")?;
    Ok(count)
}

fn read_flag(reader: &mut Reader<'_>) -> crate::Result<bool> {
    match reader.fixed()? {
        [0] => Ok(false),
        [1] => Ok(true),
        _ => Err("scan-cache-flag"),
    }
}

fn write_point(bytes: &mut Vec<u8>, point: &Outpoint) {
    bytes.extend_from_slice(&point.txid);
    bytes.extend_from_slice(&point.index.to_be_bytes());
}

fn read_point(reader: &mut Reader<'_>) -> crate::Result<Outpoint> {
    let txid = reader.fixed()?;
    let index = u32::from_be_bytes(reader.fixed()?);
    require((index as usize) < MAX_ITEMS, "scan-cache-output-index")?;
    Ok(Outpoint { txid, index })
}

fn write_coin(bytes: &mut Vec<u8>, coin: &LocalCoin) {
    bytes.extend_from_slice(&coin.amount.to_be_bytes());
    bytes.extend_from_slice(&coin.maturity.to_be_bytes());
}

fn read_coin(reader: &mut Reader<'_>, max_maturity: u32) -> crate::Result<LocalCoin> {
    let amount = u64::from_be_bytes(reader.fixed()?);
    let maturity = u32::from_be_bytes(reader.fixed()?);
    require(
        (1..=MAX_MONEY).contains(&amount) && (1..=max_maturity).contains(&maturity),
        "scan-cache-coin",
    )?;
    Ok(LocalCoin { amount, maturity })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_rejects_truncation_invalid_lengths_and_wrong_context() {
        let network = Network::Regtest;
        let owner = [1; 64];
        let peer = Some([2; 64]);
        let scan = WalletScan::new(network, [owner]);
        let bytes = scan.encode_checkpoint(peer).unwrap();
        for end in 0..bytes.len() {
            assert!(WalletScan::decode_checkpoint(network, owner, peer, &bytes[..end]).is_err());
        }
        for (net, address, trust) in [
            (Network::Testnet, owner, peer),
            (network, [3; 64], peer),
            (network, owner, None),
            (network, owner, Some([4; 64])),
        ] {
            assert!(WalletScan::decode_checkpoint(net, address, trust, &bytes).is_err());
        }
        let mut oversized = bytes.clone();
        let count = FORMAT.len() + 2 * DIGEST_BYTES + 1;
        oversized[count..count + COUNT_BYTES].fill(0xff);
        assert!(WalletScan::decode_checkpoint(network, owner, peer, &oversized).is_err());
        let restored = WalletScan::decode_checkpoint(network, owner, peer, &bytes).unwrap();
        assert_eq!(restored.encode_checkpoint(peer).unwrap(), bytes);
    }
}
