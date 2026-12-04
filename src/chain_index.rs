use std::{cmp::Reverse, collections::BTreeMap};

use num_bigint::BigUint;
use redb::{ReadOnlyTable, ReadTransaction, ReadableTable, TableDefinition, WriteTransaction};

use crate::{
    Digest, MAX_MONEY, Reader, Result,
    ledger::Coin,
    pow::{HEADER_BYTES, Header},
    require,
    transaction::{MAX_BYTES, Outpoint, Output},
};

type PointKey = [u8; 68];
type OwnerKey = [u8; 132];
type CoinBytes = [u8; 77];
type HeaderBytes = [u8; HEADER_BYTES + 68];
type HistoryKey = [u8; 132];
type HistoryValue = [u8; 17];
pub(crate) type Changes = BTreeMap<Outpoint, (Option<Coin>, Option<Coin>)>;
pub(crate) type Movement = (Digest, Digest, i64, bool);
pub(crate) struct Undo {
    pub(crate) changes: Changes,
    pub(crate) transactions: Vec<Digest>,
    pub(crate) movements: Vec<Movement>,
}

pub(crate) const HEADERS: TableDefinition<Digest, HeaderBytes> = TableDefinition::new("headers_v1");
pub(crate) const ACTIVE: TableDefinition<u32, Digest> = TableDefinition::new("active_v1");
pub(crate) const COINS: TableDefinition<PointKey, CoinBytes> = TableDefinition::new("coins_v1");
pub(crate) const OWNERS: TableDefinition<OwnerKey, CoinBytes> = TableDefinition::new("owners_v1");
pub(crate) const CONFIRMED: TableDefinition<Digest, u32> = TableDefinition::new("confirmed_v1");
pub(crate) const UNDO: TableDefinition<Digest, &[u8]> = TableDefinition::new("undo_v1");
pub(crate) const HISTORY: TableDefinition<HistoryKey, HistoryValue> =
    TableDefinition::new("history_v1");

pub(crate) fn initialise(write: &WriteTransaction, header: &Header, work: &BigUint) -> Result<()> {
    let id = header.id();
    write
        .open_table(HEADERS)
        .map_err(|_| "index-write")?
        .insert(id, header_bytes(header, work)?)
        .map_err(|_| "index-write")?;
    write
        .open_table(ACTIVE)
        .map_err(|_| "index-write")?
        .insert(0, id)
        .map_err(|_| "index-write")?;
    write.open_table(COINS).map_err(|_| "index-write")?;
    write.open_table(OWNERS).map_err(|_| "index-write")?;
    write.open_table(CONFIRMED).map_err(|_| "index-write")?;
    write.open_table(UNDO).map_err(|_| "index-write")?;
    write.open_table(HISTORY).map_err(|_| "index-write")?;
    Ok(())
}

pub(crate) fn header_bytes(header: &Header, work: &BigUint) -> Result<HeaderBytes> {
    let mut result = [0; HEADER_BYTES + 68];
    result[..HEADER_BYTES].copy_from_slice(&header.encode());
    let work = work.to_bytes_be();
    require(work.len() <= 68, "chainwork-size")?;
    let from = result.len() - work.len();
    result[from..].copy_from_slice(&work);
    Ok(result)
}

pub(crate) struct View {
    headers: ReadOnlyTable<Digest, HeaderBytes>,
    active: ReadOnlyTable<u32, Digest>,
    coins: ReadOnlyTable<PointKey, CoinBytes>,
    owners: ReadOnlyTable<OwnerKey, CoinBytes>,
    confirmed: ReadOnlyTable<Digest, u32>,
    undo: ReadOnlyTable<Digest, &'static [u8]>,
    history: ReadOnlyTable<HistoryKey, HistoryValue>,
}

impl View {
    pub(crate) fn open(read: &ReadTransaction) -> Result<Self> {
        Ok(Self {
            headers: read.open_table(HEADERS).map_err(|_| "index-read")?,
            active: read.open_table(ACTIVE).map_err(|_| "index-read")?,
            coins: read.open_table(COINS).map_err(|_| "index-read")?,
            owners: read.open_table(OWNERS).map_err(|_| "index-read")?,
            confirmed: read.open_table(CONFIRMED).map_err(|_| "index-read")?,
            undo: read.open_table(UNDO).map_err(|_| "index-read")?,
            history: read.open_table(HISTORY).map_err(|_| "index-read")?,
        })
    }

    pub(crate) fn header(&self, id: &Digest) -> Result<Option<(Header, BigUint)>> {
        let Some(value) = self.headers.get(id).map_err(|_| "index-read")? else {
            return Ok(None);
        };
        let raw = value.value();
        let header = Header::decode(&raw[..HEADER_BYTES])?;
        require(header.id() == *id, "index-header-id")?;
        Ok(Some((header, BigUint::from_bytes_be(&raw[HEADER_BYTES..]))))
    }

    pub(crate) fn active_id(&self, height: u32) -> Result<Option<Digest>> {
        Ok(self
            .active
            .get(height)
            .map_err(|_| "index-read")?
            .map(|value| value.value()))
    }

    pub(crate) fn confirmed(&self, id: &Digest) -> Result<Option<u32>> {
        Ok(self
            .confirmed
            .get(id)
            .map_err(|_| "index-read")?
            .map(|value| value.value()))
    }

    pub(crate) fn coin(&self, point: &Outpoint) -> Result<Option<Coin>> {
        self.coins
            .get(point_key(point))
            .map_err(|_| "index-read")?
            .map(|value| decode_coin(value.value()))
            .transpose()
    }

    pub(crate) fn visit_owner(
        &self,
        owner: &Digest,
        mut visitor: impl FnMut(Outpoint, Coin) -> Result<()>,
    ) -> Result<()> {
        let mut start = [0; 132];
        let mut end = [255; 132];
        start[..64].copy_from_slice(owner);
        end[..64].copy_from_slice(owner);
        for entry in self.owners.range(start..=end).map_err(|_| "index-read")? {
            let (key, bytes) = entry.map_err(|_| "index-read")?;
            let point = decode_point(key.value()[64..].try_into().map_err(|_| "index-owner")?);
            let coin = decode_coin(bytes.value())?;
            require(coin.output.owner == *owner, "index-owner")?;
            visitor(point, coin)?;
        }
        Ok(())
    }

    pub(crate) fn undo(&self, id: &Digest) -> Result<Undo> {
        let raw = self
            .undo
            .get(id)
            .map_err(|_| "index-read")?
            .ok_or("index-undo-missing")?;
        decode_undo(raw.value())
    }

    pub(crate) fn history(
        &self,
        owner: &Digest,
        cursor: Option<(u32, Digest)>,
        limit: usize,
    ) -> Result<Vec<crate::ledger::Activity>> {
        use std::ops::Bound::{Excluded, Included};
        let start = cursor.map_or_else(
            || Included(history_key(owner, u32::MAX, &[0; 64])),
            |(height, id)| Excluded(history_key(owner, height, &id)),
        );
        let end = Included(history_key(owner, 0, &[255; 64]));
        let mut rows = Vec::new();
        for entry in self
            .history
            .range((start, end))
            .map_err(|_| "index-read")?
            .take(limit)
        {
            let (key, value) = entry.map_err(|_| "index-read")?;
            let mut key = Reader(&key.value());
            key.take(64)?;
            let height = u32::MAX - u32::from_be_bytes(key.fixed()?);
            let id = key.fixed()?;
            let mut value = Reader(&value.value());
            let timestamp = u64::from_be_bytes(value.fixed()?);
            let net = i64::from_be_bytes(value.fixed()?);
            let [flag] = value.fixed()?;
            require(
                flag <= 1 && net.unsigned_abs() <= MAX_MONEY,
                "index-history",
            )?;
            rows.push(crate::ledger::Activity {
                id,
                net,
                height,
                timestamp,
                coinbase: flag == 1,
            });
        }
        Ok(rows)
    }
}

fn history_key(owner: &Digest, height: u32, id: &Digest) -> HistoryKey {
    let mut key = [0; 132];
    key[..64].copy_from_slice(owner);
    key[64..68].copy_from_slice(&(u32::MAX - height).to_be_bytes());
    key[68..].copy_from_slice(id);
    key
}

pub(crate) fn update_history(
    write: &WriteTransaction,
    height: u32,
    timestamp: u64,
    movements: &[Movement],
    remove: bool,
) -> Result<()> {
    let mut table = write.open_table(HISTORY).map_err(|_| "index-write")?;
    for (owner, id, net, coinbase) in movements {
        let key = history_key(owner, height, id);
        if remove {
            table.remove(key).map_err(|_| "index-write")?;
        } else {
            let mut value = [0; 17];
            value[..8].copy_from_slice(&timestamp.to_be_bytes());
            value[8..16].copy_from_slice(&net.to_be_bytes());
            value[16] = u8::from(*coinbase);
            table.insert(key, value).map_err(|_| "index-write")?;
        }
    }
    Ok(())
}

fn point_key(point: &Outpoint) -> PointKey {
    let mut bytes = [0; 68];
    bytes[..64].copy_from_slice(&point.txid);
    bytes[64..].copy_from_slice(&point.index.to_be_bytes());
    bytes
}

fn decode_point(bytes: PointKey) -> Outpoint {
    Outpoint {
        txid: std::array::from_fn(|index| bytes[index]),
        index: u32::from_be_bytes([bytes[64], bytes[65], bytes[66], bytes[67]]),
    }
}

fn owner_key(point: &Outpoint, owner: &Digest) -> OwnerKey {
    let mut bytes = [0; 132];
    bytes[..64].copy_from_slice(owner);
    bytes[64..].copy_from_slice(&point_key(point));
    bytes
}

fn coin_bytes(coin: Coin) -> CoinBytes {
    let mut bytes = [0; 77];
    bytes[..64].copy_from_slice(&coin.output.owner);
    bytes[64..72].copy_from_slice(&coin.output.amount.to_be_bytes());
    bytes[72..76].copy_from_slice(&coin.height.to_be_bytes());
    bytes[76] = u8::from(coin.coinbase);
    bytes
}

fn decode_coin(bytes: CoinBytes) -> Result<Coin> {
    let mut raw = Reader(&bytes);
    let owner = raw.fixed()?;
    let amount = u64::from_be_bytes(raw.fixed()?);
    let height = u32::from_be_bytes(raw.fixed()?);
    let [flag] = raw.fixed()?;
    require(
        (1..=MAX_MONEY).contains(&amount) && flag <= 1 && height > 0,
        "index-coin",
    )?;
    Ok(Coin {
        output: Output { owner, amount },
        height,
        coinbase: flag == 1,
    })
}

pub(crate) fn encode_undo(
    changes: &Changes,
    transactions: &[Digest],
    movements: &[Movement],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(changes.len() as u32).to_be_bytes());
    for (point, (before, after)) in changes {
        out.extend_from_slice(&point_key(point));
        for coin in [before, after] {
            out.push(u8::from(coin.is_some()));
            if let Some(coin) = coin {
                out.extend_from_slice(&coin_bytes(*coin));
            }
        }
    }
    out.extend_from_slice(&(transactions.len() as u16).to_be_bytes());
    for tx in transactions {
        out.extend_from_slice(tx);
    }
    out.extend_from_slice(&(movements.len() as u32).to_be_bytes());
    for (owner, id, amount, coinbase) in movements {
        out.extend_from_slice(owner);
        out.extend_from_slice(id);
        out.extend_from_slice(&amount.to_be_bytes());
        out.push(u8::from(*coinbase));
    }
    out
}

fn decode_undo(raw: &[u8]) -> Result<Undo> {
    let mut bytes = Reader(raw);
    let count = u32::from_be_bytes(bytes.fixed()?) as usize;
    require(count <= MAX_BYTES / 68, "index-undo-count")?;
    let mut changes = Changes::new();
    for _ in 0..count {
        let point = decode_point(bytes.fixed()?);
        let [before, after] = [
            read_optional_coin(&mut bytes)?,
            read_optional_coin(&mut bytes)?,
        ];
        require(
            changes.insert(point, (before, after)).is_none(),
            "index-undo-duplicate",
        )?;
    }
    let count = usize::from(u16::from_be_bytes(bytes.fixed()?));
    require(count <= 1024, "index-undo-transactions")?;
    let mut transactions = Vec::with_capacity(count);
    for _ in 0..count {
        transactions.push(bytes.fixed()?);
    }
    let count = u32::from_be_bytes(bytes.fixed()?) as usize;
    require(
        count <= MAX_BYTES / 68 && bytes.0.len() == count * 137,
        "index-undo-movements",
    )?;
    let mut movements = Vec::with_capacity(count);
    for _ in 0..count {
        let owner = bytes.fixed()?;
        let id = bytes.fixed()?;
        let amount = i64::from_be_bytes(bytes.fixed()?);
        let [flag] = bytes.fixed()?;
        require(
            flag <= 1 && amount.unsigned_abs() <= MAX_MONEY,
            "index-undo-movement",
        )?;
        movements.push((owner, id, amount, flag == 1));
    }
    bytes.end()?;
    Ok(Undo {
        changes,
        transactions,
        movements,
    })
}

fn read_optional_coin(bytes: &mut Reader<'_>) -> Result<Option<Coin>> {
    match bytes.fixed::<1>()? {
        [0] => Ok(None),
        [1] => Ok(Some(decode_coin(bytes.fixed()?)?)),
        _ => Err("index-undo-flag"),
    }
}

pub(crate) fn update_coins(write: &WriteTransaction, changes: &Changes) -> Result<()> {
    let mut coins = write.open_table(COINS).map_err(|_| "index-write")?;
    let mut owners = write.open_table(OWNERS).map_err(|_| "index-write")?;
    for (point, (before, after)) in changes {
        if let Some(coin) = before {
            owners
                .remove(owner_key(point, &coin.output.owner))
                .map_err(|_| "index-write")?;
        }
        if let Some(coin) = after {
            let bytes = coin_bytes(*coin);
            coins
                .insert(point_key(point), bytes)
                .map_err(|_| "index-write")?;
            owners
                .insert(owner_key(point, &coin.output.owner), bytes)
                .map_err(|_| "index-write")?;
        } else {
            coins.remove(point_key(point)).map_err(|_| "index-write")?;
        }
    }
    Ok(())
}

pub(crate) fn largest(
    view: &View,
    owner: &Digest,
    limit: usize,
    mut eligible: impl FnMut(Outpoint, Coin) -> bool,
) -> Result<Vec<(Outpoint, Coin)>> {
    let mut best = BTreeMap::new();
    view.visit_owner(owner, |point, coin| {
        if eligible(point, coin) {
            best.insert((Reverse(coin.output.amount), point), coin);
            if best.len() > limit {
                best.pop_last();
            }
        }
        Ok(())
    })?;
    Ok(best
        .into_iter()
        .map(|((_, point), coin)| (point, coin))
        .collect())
}
