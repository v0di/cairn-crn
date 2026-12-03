use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use num_bigint::BigUint;
use redb::{
    Database, Durability, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    WriteTransaction,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    RunResult,
    codec::{Block, HEADER_BYTES, Header, Id, MAX_BLOCK, Outpoint, Output, Tx, encode_block},
    consensus::{Network, asert, block_id, check_header, hash, tx_id, work},
    ledger::{Activity, Change, Coin, Delta, Snapshot, validate_body, validate_transaction},
};

type BytesTable = TableDefinition<'static, &'static [u8], &'static [u8]>;
const META: TableDefinition<&str, &[u8]> = TableDefinition::new("meta");
const HEADERS: BytesTable = TableDefinition::new("headers");
const BODIES: BytesTable = TableDefinition::new("bodies");
const DELTAS: BytesTable = TableDefinition::new("deltas");
const COINS: BytesTable = TableDefinition::new("utxo");
const OWNERS: BytesTable = TableDefinition::new("owners");
const IDS: BytesTable = TableDefinition::new("txids");
const ACTIVE: TableDefinition<u32, &[u8]> = TableDefinition::new("active");
const PEERS: TableDefinition<&str, u8> = TableDefinition::new("peers");
const PROOFS: BytesTable = TableDefinition::new("pruned-proofs");
const HISTORY: BytesTable = TableDefinition::new("history");
const FORMAT: u8 = 2;
const COIN_BYTES: usize = 45;
const ENTRY_BYTES: usize = HEADER_BYTES + 36 + 64;
pub const MAX_GRAPH: u64 = 2_000_000;
pub const DEFAULT_DISK: u64 = 8 * 1024 * 1024 * 1024;
pub(crate) const BLOCKS_PER_LOCATOR: usize = 16;

struct ProfileLease(fs::File);

impl Drop for ProfileLease {
    fn drop(&mut self) {
        // A concurrently spawned process can briefly inherit a Unix file
        // descriptor. Release ownership even if a duplicate remains open.
        let _ = self.0.unlock();
    }
}

pub struct Store {
    // Drop the database before releasing the profile lock.
    db: Database,
    lease: ProfileLease,
    path: PathBuf,
    pub net: Network,
    keep: Option<u32>,
    max_disk: u64,
}

struct Entry {
    header: Header,
    cumulative: BigUint,
    body_hash: Id,
    undo_hash: Id,
}

#[derive(Debug)]
pub struct Admission {
    pub id: Id,
    pub new: bool,
    pub selected: bool,
    pub disconnected: Vec<Id>,
}

pub(crate) fn private_options() -> fs::OpenOptions {
    let options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = options;
        options.mode(0o600);
        options
    }
    #[cfg(not(unix))]
    {
        options
    }
}

pub fn private_directory(path: &Path) -> RunResult<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

pub fn write_new(path: &Path, bytes: &[u8]) -> RunResult<()> {
    publish_private(path, bytes, publish_new_file)
}

/// Publish a staged file without replacing an existing destination.
/// The caller may remove the staging path afterward if it still exists.
pub(crate) fn publish_new_file(staged: &Path, destination: &Path) -> std::io::Result<()> {
    // Android apps may rename their own files, but SELinux denies hard links.
    #[cfg(target_os = "android")]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, staged, CWD, destination, RenameFlags::NOREPLACE)?;
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    fs::hard_link(staged, destination)
}

fn publish_private(
    path: &Path,
    bytes: &[u8],
    publish: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> RunResult<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut entropy = [0; 16];
    getrandom::getrandom(&mut entropy).map_err(|_| "os-randomness")?;
    let temporary = parent.join(format!(".cairn-{}.tmp", hex::encode(entropy)));
    let mut file = private_options()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| publish(&temporary, path));
    let cleanup = fs::remove_file(&temporary);
    result?;
    match cleanup {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        result => result?,
    }
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

/// Replace a local application file using the same durable staging as workspace metadata.
pub fn replace_private(path: &Path, bytes: &[u8]) -> RunResult<()> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or("private-file-parent")?;
    publish_private(path, bytes, |staged, destination| {
        fs::rename(staged, destination)
    })
}

fn coin_bytes(coin: Coin) -> [u8; COIN_BYTES] {
    let mut bytes = [0; COIN_BYTES];
    bytes[..8].copy_from_slice(&coin.output.amount.to_be_bytes());
    bytes[8..40].copy_from_slice(&coin.output.owner);
    bytes[40..44].copy_from_slice(&coin.height.to_be_bytes());
    bytes[44] = u8::from(coin.coinbase);
    bytes
}

fn read_coin(bytes: &[u8]) -> crate::Result<Coin> {
    if bytes.len() != COIN_BYTES || bytes[44] > 1 {
        return Err("corrupt-coin");
    }
    let amount = u64::from_be_bytes(bytes[..8].try_into().map_err(|_| "corrupt-coin")?);
    if amount == 0 || amount > crate::consensus::MAX_MONEY {
        return Err("corrupt-coin");
    }
    Ok(Coin {
        output: Output {
            amount,
            owner: bytes[8..40].try_into().map_err(|_| "corrupt-coin")?,
        },
        height: u32::from_be_bytes(bytes[40..44].try_into().map_err(|_| "corrupt-coin")?),
        coinbase: bytes[44] == 1,
    })
}

fn encode_delta(delta: &Delta) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend((delta.changes.len() as u32).to_be_bytes());
    data.extend((delta.ids.len() as u16).to_be_bytes());
    for change in &delta.changes {
        data.extend(change.point.key());
        data.push(u8::from(change.before.is_some()) | (u8::from(change.after.is_some()) << 1));
        for coin in [change.before, change.after].into_iter().flatten() {
            data.extend(coin_bytes(coin));
        }
    }
    for id in &delta.ids {
        data.extend(id);
    }
    data.extend((delta.activity.len() as u32).to_be_bytes());
    for row in &delta.activity {
        data.extend(row.owner);
        data.extend(row.position.to_be_bytes());
        data.extend(history_value(row));
    }
    data
}

fn fees_from_undo(undo: &[u8], expected: Id) -> RunResult<BTreeMap<u16, (Id, u64)>> {
    if undo.len() > 6 * MAX_BLOCK || hash(b"storage-undo", &[undo]) != expected {
        return Err("corrupt-fee-history".into());
    }
    let mut positions = BTreeMap::<u16, (Id, i128)>::new();
    for row in decode_delta(undo)?
        .activity
        .into_iter()
        .filter(|row| row.position != 0)
    {
        let (id, net) = positions.entry(row.position).or_insert((row.id, 0));
        if *id != row.id {
            return Err("corrupt-fee-history".into());
        }
        *net += i128::from(row.debit) - i128::from(row.credit);
    }
    positions
        .into_iter()
        .map(|(position, (id, net))| {
            let fee = u64::try_from(net)?;
            if fee > crate::consensus::MAX_MONEY {
                return Err("corrupt-fee-history".into());
            }
            Ok((position, (id, fee)))
        })
        .collect()
}

fn take<'a>(data: &mut &'a [u8], count: usize) -> crate::Result<&'a [u8]> {
    let (prefix, rest) = data.split_at_checked(count).ok_or("corrupt-record")?;
    *data = rest;
    Ok(prefix)
}

fn decode_delta(mut data: &[u8]) -> crate::Result<Delta> {
    let count = u32::from_be_bytes(
        take(&mut data, 4)?
            .try_into()
            .map_err(|_| "corrupt-delta")?,
    ) as usize;
    let ids = u16::from_be_bytes(
        take(&mut data, 2)?
            .try_into()
            .map_err(|_| "corrupt-delta")?,
    ) as usize;
    if count > MAX_BLOCK / 40 || ids > 1024 || data.len() < count * 82 + ids * 32 {
        return Err("corrupt-delta-size");
    }
    let mut delta = Delta {
        changes: Vec::with_capacity(count),
        ids: BTreeSet::new(),
        activity: Vec::new(),
    };
    for _ in 0..count {
        let point = Outpoint::from_key(take(&mut data, 36)?)?;
        let flags = take(&mut data, 1)?[0];
        if flags == 0 || flags > 3 || delta.changes.last().is_some_and(|c| c.point >= point) {
            return Err("corrupt-delta-entry");
        }
        let mut read = |bit| {
            if flags & bit == 0 {
                Ok(None)
            } else {
                read_coin(take(&mut data, COIN_BYTES)?).map(Some)
            }
        };
        delta.changes.push(Change {
            point,
            before: read(1)?,
            after: read(2)?,
        });
    }
    for _ in 0..ids {
        let id: Id = take(&mut data, 32)?
            .try_into()
            .map_err(|_| "corrupt-delta")?;
        if delta.ids.last().is_some_and(|last| *last >= id) {
            return Err("corrupt-delta-id");
        }
        delta.ids.insert(id);
    }
    let rows = u32::from_be_bytes(
        take(&mut data, 4)?
            .try_into()
            .map_err(|_| "corrupt-activity")?,
    ) as usize;
    if rows > MAX_BLOCK / 40 || data.len() != rows * 82 {
        return Err("corrupt-activity-size");
    }
    delta.activity.reserve(rows);
    for _ in 0..rows {
        let owner = id_from(take(&mut data, 32)?)?;
        let position = u16::from_be_bytes(
            take(&mut data, 2)?
                .try_into()
                .map_err(|_| "corrupt-activity")?,
        );
        let (id, credit, debit) = read_history(take(&mut data, 48)?)?;
        if position >= 1024
            || !delta.ids.contains(&id)
            || delta
                .activity
                .last()
                .is_some_and(|previous| (previous.position, previous.owner) >= (position, owner))
        {
            return Err("corrupt-activity-order");
        }
        delta.activity.push(Activity {
            owner,
            id,
            position,
            credit,
            debit,
        });
    }
    Ok(delta)
}

fn history_key(owner: Id, height: u32, position: u16) -> [u8; 38] {
    let mut bytes = [0; 38];
    bytes[..32].copy_from_slice(&owner);
    bytes[32..36].copy_from_slice(&(!height).to_be_bytes());
    bytes[36..].copy_from_slice(&(!position).to_be_bytes());
    bytes
}

fn history_value(row: &Activity) -> [u8; 48] {
    let mut bytes = [0; 48];
    bytes[..32].copy_from_slice(&row.id);
    bytes[32..40].copy_from_slice(&row.credit.to_be_bytes());
    bytes[40..].copy_from_slice(&row.debit.to_be_bytes());
    bytes
}

fn read_history(mut data: &[u8]) -> crate::Result<(Id, u64, u64)> {
    let id = id_from(take(&mut data, 32)?)?;
    let credit = u64::from_be_bytes(
        take(&mut data, 8)?
            .try_into()
            .map_err(|_| "corrupt-history")?,
    );
    let debit = u64::from_be_bytes(data.try_into().map_err(|_| "corrupt-history")?);
    if credit.max(debit) > crate::consensus::MAX_MONEY || (credit == 0 && debit == 0) {
        return Err("corrupt-history-amount");
    }
    Ok((id, credit, debit))
}

fn owner_key(owner: Id, key: [u8; 36]) -> [u8; 68] {
    let mut bytes = [0; 68];
    bytes[..32].copy_from_slice(&owner);
    bytes[32..].copy_from_slice(&key);
    bytes
}

fn id_from(raw: &[u8]) -> crate::Result<Id> {
    raw.try_into().map_err(|_| "corrupt-id")
}

fn entry(
    headers: &impl ReadableTable<&'static [u8], &'static [u8]>,
    id: &Id,
) -> RunResult<Option<Entry>> {
    let Some(record) = headers.get(id.as_slice())? else {
        return Ok(None);
    };
    let mut bytes = record.value();
    if bytes.len() != ENTRY_BYTES {
        return Err("corrupt-entry".into());
    }
    let header = Header::decode(take(&mut bytes, HEADER_BYTES)?)?;
    if block_id(&header) != *id {
        return Err("corrupt-header-id".into());
    }
    Ok(Some(Entry {
        header,
        cumulative: BigUint::from_bytes_be(take(&mut bytes, 36)?),
        body_hash: id_from(take(&mut bytes, 32)?)?,
        undo_hash: id_from(bytes)?,
    }))
}

fn insert_block(
    write: &WriteTransaction,
    header: &Header,
    id: Id,
    cumulative: &BigUint,
    raw: &[u8],
    delta: &Delta,
) -> RunResult<()> {
    let undo = encode_delta(delta);
    let encoded = cumulative.to_bytes_be();
    if encoded.len() > 36 {
        return Err("work-overflow".into());
    }
    let mut record = Vec::with_capacity(ENTRY_BYTES);
    record.extend(header.encode());
    record.resize(HEADER_BYTES + 36 - encoded.len(), 0);
    record.extend(encoded);
    record.extend(hash(b"storage-body", &[raw]));
    record.extend(hash(b"storage-undo", &[&undo]));
    write
        .open_table(HEADERS)?
        .insert(id.as_slice(), record.as_slice())?;
    write.open_table(BODIES)?.insert(id.as_slice(), raw)?;
    write
        .open_table(DELTAS)?
        .insert(id.as_slice(), undo.as_slice())?;
    Ok(())
}

struct Tables<'a, C, T> {
    coins: &'a C,
    ids: &'a T,
}

impl<C, T> Snapshot for Tables<'_, C, T>
where
    C: ReadableTable<&'static [u8], &'static [u8]>,
    T: ReadableTable<&'static [u8], &'static [u8]>,
{
    fn coin(&self, point: &Outpoint) -> crate::Result<Option<Coin>> {
        self.coins
            .get(point.key().as_slice())
            .map_err(|_| "local-storage")?
            .map(|entry| read_coin(entry.value()))
            .transpose()
    }
    fn contains_tx(&self, id: &Id) -> crate::Result<bool> {
        Ok(self
            .ids
            .get(id.as_slice())
            .map_err(|_| "local-storage")?
            .is_some())
    }
}

fn apply(
    write: &WriteTransaction,
    id: Id,
    height: u32,
    delta: &Delta,
    forward: bool,
) -> RunResult<()> {
    let mut coins = write.open_table(COINS)?;
    let mut owners = write.open_table(OWNERS)?;
    let mut ids = write.open_table(IDS)?;
    let mut active = write.open_table(ACTIVE)?;
    let mut history = write.open_table(HISTORY)?;
    for change in &delta.changes {
        let (expected, next) = if forward {
            (change.before, change.after)
        } else {
            (change.after, change.before)
        };
        let key = change.point.key();
        let current = coins
            .get(key.as_slice())?
            .map(|item| read_coin(item.value()))
            .transpose()?;
        if current != expected {
            return Err("corrupt-undo-state".into());
        }
        if let Some(coin) = expected
            && owners
                .remove(owner_key(coin.output.owner, key).as_slice())?
                .is_none_or(|stored| stored.value() != coin_bytes(coin))
        {
            return Err("corrupt-owner-index".into());
        }
        if let Some(coin) = next {
            coins.insert(key.as_slice(), coin_bytes(coin).as_slice())?;
            if owners
                .insert(
                    owner_key(coin.output.owner, key).as_slice(),
                    coin_bytes(coin).as_slice(),
                )?
                .is_some()
            {
                return Err("corrupt-owner-index".into());
            }
        } else {
            coins.remove(key.as_slice())?;
        }
    }
    for tx in &delta.ids {
        if forward {
            if ids.insert(tx.as_slice(), id.as_slice())?.is_some() {
                return Err("corrupt-undo-id".into());
            }
        } else if ids
            .remove(tx.as_slice())?
            .is_none_or(|old| old.value() != id)
        {
            return Err("corrupt-undo-id".into());
        }
    }
    for row in &delta.activity {
        let key = history_key(row.owner, height, row.position);
        let value = history_value(row);
        if forward {
            if history.insert(key.as_slice(), value.as_slice())?.is_some() {
                return Err("corrupt-history-conflict".into());
            }
        } else if history
            .remove(key.as_slice())?
            .is_none_or(|old| old.value() != value)
        {
            return Err("corrupt-history-undo".into());
        }
    }
    if forward {
        if active.insert(height, id.as_slice())?.is_some() {
            return Err("corrupt-active".into());
        }
    } else if active.remove(height)?.is_none_or(|old| old.value() != id) {
        return Err("corrupt-active".into());
    }
    Ok(())
}

fn transition(write: &WriteTransaction, id: Id, record: &Entry, forward: bool) -> RunResult<()> {
    let table = write.open_table(DELTAS)?;
    let undo = table.get(id.as_slice())?.ok_or("corrupt-undo-missing")?;
    if undo.value().len() > 6 * MAX_BLOCK
        || hash(b"storage-undo", &[undo.value()]) != record.undo_hash
    {
        return Err("corrupt-undo-bytes".into());
    }
    let delta = decode_delta(undo.value())?;
    apply(write, id, record.header.height, &delta, forward)
}

fn paths(write: &WriteTransaction, mut from: Id, mut to: Id) -> RunResult<(Vec<Id>, Vec<Id>)> {
    let table = write.open_table(HEADERS)?;
    let mut left = entry(&table, &from)?.ok_or("corrupt-tip")?;
    let mut right = entry(&table, &to)?.ok_or("orphan")?;
    let mut disconnect = Vec::new();
    let mut connect = Vec::new();
    while from != to {
        let ascend = left.header.height >= right.header.height;
        let (id, item, path) = if ascend {
            (&mut from, &mut left, &mut disconnect)
        } else {
            (&mut to, &mut right, &mut connect)
        };
        path.push(*id);
        let parent = entry(&table, &item.header.parent)?.ok_or("corrupt-parent")?;
        if parent.header.height.checked_add(1) != Some(item.header.height) {
            return Err("corrupt-height".into());
        }
        *id = item.header.parent;
        *item = parent;
    }
    Ok((disconnect, connect))
}

fn apply_paths(
    write: &WriteTransaction,
    disconnect: impl Iterator<Item = Id>,
    connect: impl Iterator<Item = Id>,
) -> RunResult<()> {
    for (id, forward) in disconnect
        .map(|id| (id, false))
        .chain(connect.map(|id| (id, true)))
    {
        let headers = write.open_table(HEADERS)?;
        let record = entry(&headers, &id)?.ok_or("corrupt-path")?;
        drop(headers);
        transition(write, id, &record, forward)?;
    }
    Ok(())
}

fn ancestors(
    headers: &impl ReadableTable<&'static [u8], &'static [u8]>,
    mut start: Id,
) -> RunResult<Vec<Header>> {
    let mut list = Vec::with_capacity(11);
    while list.len() < 11 {
        let header = entry(headers, &start)?.ok_or("corrupt-parent")?.header;
        start = header.parent;
        let is_genesis = header.height == 0;
        list.push(header);
        if is_genesis {
            break;
        }
    }
    list.reverse();
    Ok(list)
}

impl Store {
    /// Identify a local profile without starting its node or opening the database for writes.
    pub fn profile_network(dir: &Path) -> RunResult<Network> {
        let path = dir.join("chain.redb");
        if !path.is_file() {
            return Err("node-profile-missing".into());
        }
        let _lease = match crate::rpc::idle_profile(dir) {
            Ok(Some(lease)) => Some(lease),
            Ok(None) => {
                return crate::rpc::profile_network(dir).map_err(|_| "node-profile-busy".into());
            }
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|source| source.kind() == std::io::ErrorKind::NotFound) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        let database = redb::ReadOnlyDatabase::open(&path).map_err(|_| "node-profile-format")?;
        let read = database.begin_read()?;
        let meta = read.open_table(META)?;
        let format = meta.get("format")?.ok_or("node-profile-format")?;
        ["mainnet", "testnet", "regtest"]
            .into_iter()
            .filter_map(|name| Network::named(name).ok())
            .find(|network| format.value() == [FORMAT, network.id as u8])
            .ok_or_else(|| "node-profile-format".into())
    }

    pub fn open(dir: &Path, net: Network, keep: Option<u32>, max_disk: u64) -> RunResult<Self> {
        if keep.is_some_and(|value| value < 8) || max_disk < 16 * 1024 * 1024 {
            return Err("resource-policy".into());
        }
        private_directory(dir)?;
        let lock_path = dir.join("rust-profile.lock");
        let path = dir.join("chain.redb");
        let lease = private_options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        match lease.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err("profile-in-use".into()),
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        let lease = ProfileLease(lease);
        let mut builder = Database::builder();
        builder.set_cache_size(8 * 1024 * 1024);
        let existing = path.try_exists()?;
        if !existing && (lease.0.metadata()?.len() > 0 || dir.join("chain.sqlite").try_exists()?) {
            return Err("existing-history-use-new-profile".into());
        }
        let db = if existing {
            builder.open(&path)?
        } else {
            private_options().write(true).create_new(true).open(&path)?;
            builder.create(&path)?
        };
        let store = Self {
            db,
            lease,
            path,
            net,
            keep,
            max_disk,
        };
        if existing {
            let read = store.db.begin_read()?;
            let meta = read.open_table(META)?;
            if meta
                .get("format")?
                .is_none_or(|format| format.value() != [FORMAT, net.id as u8])
                || meta
                    .get("keep")?
                    .is_none_or(|old| old.value() != keep.unwrap_or(0).to_be_bytes())
            {
                return Err("database-network-format-or-policy".into());
            }
            let headers = read.open_table(HEADERS)?;
            let id = tip_id(&meta)?;
            let tip = entry(&headers, &id)?.ok_or("corrupt-tip")?;
            let active = read.open_table(ACTIVE)?;
            if active
                .get(tip.header.height)?
                .is_none_or(|found| found.value() != id)
                || active
                    .get(0)?
                    .is_none_or(|found| found.value() != block_id(&net.genesis()))
            {
                return Err("corrupt-active".into());
            }
        } else {
            let mut write = store.db.begin_write()?;
            write.set_durability(Durability::Immediate)?;
            let header = net.genesis();
            let id = block_id(&header);
            let genesis = encode_block(&header, &[])?;
            let delta = Delta::default();
            insert_block(
                &write,
                &header,
                id,
                &work(&header.target)?,
                &genesis,
                &delta,
            )?;
            apply(&write, id, 0, &delta, true)?;
            {
                let mut meta = write.open_table(META)?;
                meta.insert("tip", id.as_slice())?;
                meta.insert("format", [FORMAT, net.id as u8].as_slice())?;
                meta.insert("keep", keep.unwrap_or(0).to_be_bytes().as_slice())?;
                meta.insert("prune", 0u32.to_be_bytes().as_slice())?;
                write.open_table(PEERS)?;
                write.open_table(PROOFS)?;
            }
            write.commit()?;
        }
        store.lease.0.set_len(1)?;
        store.lease.0.sync_all()?;
        Ok(store)
    }

    pub fn add(&self, raw: &[u8], clock: u64) -> RunResult<Admission> {
        let block = Block::decode(raw)?;
        let id = block_id(&block.header);
        let mut write = self.db.begin_write()?;
        write.set_durability(Durability::Immediate)?;
        let (tip, parent, selected, cumulative) = {
            let headers = write.open_table(HEADERS)?;
            if let Some(existing) = entry(&headers, &id)? {
                if block.header.height == 0 && raw != encode_block(&self.net.genesis(), &[])? {
                    return Err("corrupt-genesis".into());
                }
                if hash(b"storage-body", &[raw]) != existing.body_hash {
                    return Err("duplicate-block-body".into());
                }
                return Ok(Admission {
                    id,
                    new: false,
                    selected: false,
                    disconnected: Vec::new(),
                });
            }
            if block.header.network != self.net.id {
                return Err("block-identity".into());
            }
            let parent = entry(&headers, &block.header.parent)?.ok_or("orphan")?;
            let lineage = ancestors(&headers, block.header.parent)?;
            let references = lineage.iter().collect::<Vec<_>>();
            check_header(self.net, &block.header, &references, clock)?;
            let tip = tip_id(&write.open_table(META)?)?;
            let cumulative = &parent.cumulative + work(&block.header.target)?;
            let selected = cumulative > entry(&headers, &tip)?.ok_or("corrupt-tip")?.cumulative;
            if headers.len()? >= MAX_GRAPH || self.path.metadata()?.len() >= self.max_disk {
                return Err("local-capacity".into());
            }
            (tip, block.header.parent, selected, cumulative)
        };
        let (disconnect, connect) = if tip == parent {
            (Vec::new(), Vec::new())
        } else {
            paths(&write, tip, parent)?
        };
        apply_paths(
            &write,
            disconnect.iter().copied(),
            connect.iter().rev().copied(),
        )?;
        let delta = {
            let coins = write.open_table(COINS)?;
            let ids = write.open_table(IDS)?;
            validate_body(
                self.net,
                &block,
                &Tables {
                    coins: &coins,
                    ids: &ids,
                },
            )?
        };
        if selected {
            apply(&write, id, block.header.height, &delta, true)?;
            write.open_table(META)?.insert("tip", id.as_slice())?;
        } else {
            apply_paths(
                &write,
                connect.iter().copied(),
                disconnect.iter().rev().copied(),
            )?;
        }
        insert_block(&write, &block.header, id, &cumulative, raw, &delta)?;
        if selected {
            self.prune(&write, block.header.height)?;
        }
        write.commit()?;
        Ok(Admission {
            id,
            new: true,
            selected,
            disconnected: if selected { disconnect } else { Vec::new() },
        })
    }

    fn prune(&self, write: &WriteTransaction, height: u32) -> RunResult<()> {
        let Some(keep) = self.keep else { return Ok(()) };
        let cut = height.saturating_sub(keep);
        let mut meta = write.open_table(META)?;
        let old = meta
            .get("prune")?
            .ok_or("corrupt-prune")?
            .value()
            .try_into()?;
        let previous = u32::from_be_bytes(old);
        if cut <= previous {
            return Ok(());
        }
        let active = write.open_table(ACTIVE)?;
        let mut bodies = write.open_table(BODIES)?;
        let coins = write.open_table(COINS)?;
        let mut proofs = write.open_table(PROOFS)?;
        for item in active.range(previous + 1..=cut)?.take(256) {
            let (height, id) = item?;
            if let Some(raw) = bodies.remove(id.value())? {
                let block = Block::decode(raw.value())?;
                for tx in block.txs {
                    let txid = tx_id(tx.raw);
                    for index in 0..tx.outputs.len() {
                        let point = Outpoint {
                            id: txid,
                            index: index as u32,
                        };
                        if coins.get(point.key().as_slice())?.is_some() {
                            proofs.insert(txid.as_slice(), tx.raw)?;
                            break;
                        }
                    }
                }
            }
            meta.insert("prune", height.value().to_be_bytes().as_slice())?;
        }
        Ok(())
    }

    pub fn tip(&self) -> RunResult<(Id, Header)> {
        let read = self.db.begin_read()?;
        let id = tip_id(&read.open_table(META)?)?;
        let data = entry(&read.open_table(HEADERS)?, &id)?.ok_or("corrupt-tip")?;
        Ok((id, data.header))
    }

    pub fn status(&self) -> RunResult<Value> {
        let read = self.db.begin_read()?;
        let id = tip_id(&read.open_table(META)?)?;
        let headers = read.open_table(HEADERS)?;
        let data = entry(&headers, &id)?.ok_or("corrupt-tip")?;
        let next_target = asert(self.net, data.header.height, data.header.time);
        Ok(json!({
            "network": self.net.name(), "height": data.header.height, "tip": hex::encode(id),
            "work": data.cumulative.to_string(), "blocks": headers.len()?,
            "nextTarget": hex::encode(next_target), "nextBlockWork": work(&next_target)?.to_string(),
            "utxos": read.open_table(COINS)?.len()?, "transactions": read.open_table(IDS)?.len()?,
            "bytes": self.path.metadata()?.len(), "pruneKeep": self.keep,
            "bodyCount": read.open_table(BODIES)?.len()?
        }))
    }

    pub fn contains(&self, id: &Id) -> RunResult<bool> {
        Ok(self
            .db
            .begin_read()?
            .open_table(HEADERS)?
            .get(id.as_slice())?
            .is_some())
    }

    pub fn body(&self, id: &Id) -> RunResult<Option<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let bodies = read.open_table(BODIES)?;
        let Some(body) = bodies.get(id.as_slice())? else {
            return Ok(None);
        };
        let entry = entry(&read.open_table(HEADERS)?, id)?.ok_or("corrupt-body-header")?;
        if body.value().len() > MAX_BLOCK
            || hash(b"storage-body", &[body.value()]) != entry.body_hash
        {
            return Err("corrupt-body".into());
        }
        Ok(Some(body.value().to_vec()))
    }

    pub fn recent_headers(&self) -> RunResult<Vec<Header>> {
        let read = self.db.begin_read()?;
        let tip = tip_id(&read.open_table(META)?)?;
        ancestors(&read.open_table(HEADERS)?, tip)
    }

    pub(crate) fn recent_fee_floors(&self, tip: Id) -> RunResult<Vec<u64>> {
        let read = self.db.begin_read()?;
        if tip_id(&read.open_table(META)?)? != tip {
            return Err("tip-changed-retry".into());
        }
        let headers = read.open_table(HEADERS)?;
        let active = read.open_table(ACTIVE)?;
        let bodies = read.open_table(BODIES)?;
        let deltas = read.open_table(DELTAS)?;
        let height = entry(&headers, &tip)?.ok_or("corrupt-tip")?.header.height;
        let mut floors = Vec::new();
        for row in active.range(height.saturating_sub(11)..=height)? {
            let (_, id) = row?;
            let id = id_from(id.value())?;
            let Some(raw) = bodies.get(id.as_slice())? else {
                continue;
            };
            let block = Block::decode(raw.value())?;
            if raw.value().len() < MAX_BLOCK / 2 && block.txs.len() < 512 {
                continue;
            }
            let record = entry(&headers, &id)?.ok_or("corrupt-active")?;
            let undo = deltas.get(id.as_slice())?.ok_or("corrupt-undo-missing")?;
            if hash(b"storage-body", &[raw.value()]) != record.body_hash {
                return Err("corrupt-fee-history".into());
            }
            let totals = fees_from_undo(undo.value(), record.undo_hash)?;
            let rows = block
                .txs
                .iter()
                .enumerate()
                .skip(1)
                .map(|(position, tx)| {
                    let (id, fee) = totals
                        .get(&(position as u16))
                        .ok_or("corrupt-fee-history")?;
                    if *id != tx_id(tx.raw) {
                        return Err("corrupt-fee-history".into());
                    }
                    Ok((*fee, tx.raw.len()))
                })
                .collect::<RunResult<Vec<_>>>()?;
            if let Some(floor) = crate::fees::historical_floor(&crate::fees::samples(rows)) {
                floors.push(floor);
            }
        }
        Ok(floors)
    }

    pub fn block_fees(&self, id: Id) -> RunResult<Value> {
        let read = self.db.begin_read()?;
        let headers = read.open_table(HEADERS)?;
        let record = entry(&headers, &id)?.ok_or("unknown-block")?;
        let deltas = read.open_table(DELTAS)?;
        let undo = deltas.get(id.as_slice())?.ok_or("corrupt-undo-missing")?;
        let fees = fees_from_undo(undo.value(), record.undo_hash)?;
        let bodies = read.open_table(BODIES)?;
        let body = bodies.get(id.as_slice())?;
        let decoded = if let Some(raw) = &body {
            if hash(b"storage-body", &[raw.value()]) != record.body_hash {
                return Err("corrupt-fee-history".into());
            }
            Some(Block::decode(raw.value())?)
        } else {
            None
        };
        let mut total = 0u64;
        let mut rows = Vec::with_capacity(fees.len());
        for (position, (transaction, fee)) in fees {
            total = total.checked_add(fee).ok_or("fee-overflow")?;
            let bytes = decoded
                .as_ref()
                .and_then(|block| block.txs.get(usize::from(position)))
                .map(|tx| tx.raw.len());
            rows.push(
                json!({"txid":hex::encode(transaction),"fee":fee.to_string(),"bytes":bytes,
                "feeRate":bytes.map(|size| crate::fees::effective_rate(fee, size).to_string())}),
            );
        }
        let active = read.open_table(ACTIVE)?;
        let selected = active
            .get(record.header.height)?
            .is_some_and(|row| row.value() == id);
        Ok(
            json!({"block":hex::encode(id),"height":record.header.height,"selected":selected,
            "fees":total.to_string(),"transactions":rows,"unit":crate::fees::RATE_UNIT}),
        )
    }

    pub fn locator(&self, cursor: Option<Id>) -> RunResult<Vec<Id>> {
        let read = self.db.begin_read()?;
        let tip = tip_id(&read.open_table(META)?)?;
        let headers = read.open_table(HEADERS)?;
        let active = read.open_table(ACTIVE)?;
        let mut height = entry(&headers, &tip)?.ok_or("corrupt-tip")?.header.height;
        let mut result = Vec::with_capacity(50);
        if let Some(cursor) = cursor.filter(|id| *id != tip) {
            result.push(cursor);
        }
        let mut step = 1u32;
        loop {
            let id = id_from(active.get(height)?.ok_or("corrupt-active")?.value())?;
            if !result.contains(&id) {
                result.push(id);
            }
            if height == 0 {
                break;
            }
            height = height.saturating_sub(step);
            if result.len() > 10 {
                step = step.saturating_mul(2);
            }
        }
        Ok(result)
    }

    pub fn next_ids(&self, locator: &[Id]) -> RunResult<Vec<Id>> {
        let read = self.db.begin_read()?;
        let headers = read.open_table(HEADERS)?;
        let active = read.open_table(ACTIVE)?;
        let bodies = read.open_table(BODIES)?;
        for id in locator {
            if let Some(record) = entry(&headers, id)?
                && active
                    .get(record.header.height)?
                    .is_some_and(|at| at.value() == *id)
            {
                let mut result = Vec::new();
                for item in active
                    .range((record.header.height.saturating_add(1))..)?
                    .take(BLOCKS_PER_LOCATOR)
                {
                    let (_, key) = item?;
                    if bodies.get(key.value())?.is_none() {
                        break;
                    }
                    result.push(id_from(key.value())?);
                }
                return Ok(result);
            }
        }
        Ok(Vec::new())
    }

    pub fn validate_pending(&self, tx: &Tx<'_>) -> RunResult<u64> {
        Ok(self.pending_accounting(tx)?.0)
    }

    pub(crate) fn pending_accounting(&self, tx: &Tx<'_>) -> RunResult<(u64, BTreeMap<Id, u64>)> {
        let read = self.db.begin_read()?;
        let tip = tip_id(&read.open_table(META)?)?;
        let height = entry(&read.open_table(HEADERS)?, &tip)?
            .ok_or("corrupt-tip")?
            .header
            .height;
        let coins = read.open_table(COINS)?;
        let ids = read.open_table(IDS)?;
        let mut spending = BTreeMap::new();
        let fee = validate_transaction(
            self.net,
            tx,
            height.checked_add(1).ok_or("height-limit")?,
            &Tables {
                coins: &coins,
                ids: &ids,
            },
            |coin| *spending.entry(coin.output.owner).or_default() += coin.output.amount,
        )?;
        Ok((fee, spending))
    }

    pub fn confirmed(&self, tx: &Id) -> RunResult<Option<Id>> {
        let read = self.db.begin_read()?;
        let table = read.open_table(IDS)?;
        table
            .get(tx.as_slice())?
            .map(|id| id_from(id.value()).map_err(Into::into))
            .transpose()
    }

    pub fn proof(&self, tx: &Id) -> RunResult<Option<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let proofs = read.open_table(PROOFS)?;
        let Some(record) = proofs.get(tx.as_slice())? else {
            return Ok(None);
        };
        let bytes = record.value();
        Tx::decode(bytes)?;
        if tx_id(bytes) != *tx {
            return Err("corrupt-pruned-proof".into());
        }
        Ok(Some(bytes.to_vec()))
    }

    pub fn height_of(&self, id: &Id) -> RunResult<u32> {
        let read = self.db.begin_read()?;
        Ok(entry(&read.open_table(HEADERS)?, id)?
            .ok_or("unknown-header")?
            .header
            .height)
    }

    pub fn owner_coins(
        &self,
        owner: Id,
        offset: usize,
        limit: usize,
    ) -> RunResult<Vec<(Outpoint, Coin)>> {
        let read = self.db.begin_read()?;
        let owners = read.open_table(OWNERS)?;
        let coins = read.open_table(COINS)?;
        let low = owner_key(owner, [0; 36]);
        let high = owner_key(owner, [255; 36]);
        let mut result = Vec::new();
        for item in owners
            .range(low.as_slice()..=high.as_slice())?
            .skip(offset)
            .take(limit)
        {
            let (key, coin) = item?;
            let raw = key.value().get(32..).ok_or("corrupt-owner-key")?;
            if coins
                .get(raw)?
                .is_none_or(|stored| stored.value() != coin.value())
            {
                return Err("corrupt-owner-index".into());
            }
            let coin = read_coin(coin.value())?;
            if coin.output.owner != owner {
                return Err("corrupt-owner".into());
            }
            result.push((Outpoint::from_key(raw)?, coin));
        }
        Ok(result)
    }

    pub fn owner_history(
        &self,
        owner: Id,
        cursor: Option<[u8; 6]>,
        expected: Option<Id>,
    ) -> RunResult<Value> {
        use std::ops::Bound::{Excluded, Included};
        let read = self.db.begin_read()?;
        let tip = tip_id(&read.open_table(META)?)?;
        if expected.is_some_and(|previous| previous != tip) {
            return Err("tip-changed-retry".into());
        }
        let headers = read.open_table(HEADERS)?;
        let active = read.open_table(ACTIVE)?;
        let height = entry(&headers, &tip)?.ok_or("corrupt-tip")?.header.height;
        let history = read.open_table(HISTORY)?;
        let mut lower = history_key(owner, u32::MAX, u16::MAX);
        let upper = history_key(owner, 0, 0);
        if let Some(cursor) = cursor {
            lower[32..].copy_from_slice(&cursor);
        }
        let bound = if cursor.is_some() {
            Excluded(lower.as_slice())
        } else {
            Included(lower.as_slice())
        };
        let mut messages = Vec::new();
        let mut resume = None;
        let mut last = None;
        let mut last_block = None;
        for row in history.range((bound, Included(upper.as_slice())))?.take(51) {
            let (key, value) = row?;
            if messages.len() == 50 {
                resume = last;
                break;
            }
            let key: [u8; 38] = key.value().try_into()?;
            let row_height = !u32::from_be_bytes(key[32..36].try_into()?);
            let position = !u16::from_be_bytes(key[36..].try_into()?);
            let (id, credit, debit) = read_history(value.value())?;
            let timestamp = match last_block {
                Some((block_height, time)) if block_height == row_height => time,
                _ => {
                    let hash = id_from(
                        active
                            .get(row_height)?
                            .ok_or("corrupt-history-height")?
                            .value(),
                    )?;
                    let time = entry(&headers, &hash)?
                        .ok_or("corrupt-history-header")?
                        .header
                        .time;
                    last_block = Some((row_height, time));
                    time
                }
            };
            let confirmations = height
                .checked_sub(row_height)
                .and_then(|age| age.checked_add(1))
                .ok_or("corrupt-history-height")?;
            let status = if position == 0 && confirmations < self.net.maturity {
                "immature"
            } else {
                "confirmed"
            };
            messages.push(json!({
                "txid": hex::encode(id), "height": row_height, "time": timestamp, "position": position, "confirmations": confirmations,
                "coinbase": position == 0, "status":status, "received": credit.to_string(), "spent": debit.to_string(),
                "net": (i128::from(credit) - i128::from(debit)).to_string()
            }));
            last = Some(hex::encode(&key[32..]));
        }
        Ok(json!({"tip":hex::encode(tip),"entries":messages,"cursor":resume}))
    }

    pub fn remember_peers(&self, addresses: &[String]) -> RunResult<()> {
        if addresses.is_empty() {
            return Ok(());
        }
        let write = self.db.begin_write()?;
        {
            let mut table = write.open_table(PEERS)?;
            for address in addresses {
                if table.len()? >= 256 {
                    break;
                }
                table.insert(address.as_str(), 1)?;
            }
        }
        write.commit()?;
        Ok(())
    }

    pub fn peers(&self) -> RunResult<Vec<String>> {
        let txn = self.db.begin_read()?;
        let table = txn.open_table(PEERS)?;
        table
            .iter()?
            .take(256)
            .map(|item| Ok(item?.0.value().to_owned()))
            .collect()
    }

    pub fn export(&self, output: &Path) -> RunResult<u64> {
        let read = self.db.begin_read()?;
        let headers = read.open_table(HEADERS)?;
        if headers.len()? != read.open_table(BODIES)?.len()? {
            return Err("pruned-history-requires-archive".into());
        }
        fs::create_dir(output)?;
        for item in headers.iter()? {
            let (key, _) = item?;
            let id = id_from(key.value())?;
            let bytes = self.body(&id)?.ok_or("missing-export-body")?;
            write_new(&output.join(format!("{}.block", hex::encode(id))), &bytes)?;
        }
        Ok(headers.len()?)
    }

    pub fn check_integrity(&mut self) -> RunResult<()> {
        if !self.db.check_integrity()? {
            return Err("database-repair-detected".into());
        }
        Ok(())
    }

    pub fn select_equal(&self, id: Id) -> RunResult<()> {
        let write = self.db.begin_write()?;
        let (tip, height) = {
            let meta = write.open_table(META)?;
            let tip = tip_id(&meta)?;
            if tip == id {
                return Ok(());
            }
            let headers = write.open_table(HEADERS)?;
            let current = entry(&headers, &tip)?.ok_or("corrupt-tip")?;
            let requested = entry(&headers, &id)?.ok_or("incumbent-missing")?;
            if current.cumulative != requested.cumulative {
                return Err("incumbent-work".into());
            }
            (tip, requested.header.height)
        };
        let (disconnect, connect) = paths(&write, tip, id)?;
        apply_paths(&write, disconnect.into_iter(), connect.into_iter().rev())?;
        write.open_table(META)?.insert("tip", id.as_slice())?;
        self.prune(&write, height)?;
        write.commit()?;
        Ok(())
    }

    pub fn integrity_digest(&self) -> RunResult<Id> {
        let read = self.db.begin_read()?;
        let mut digest = Sha256::new();
        for def in [HEADERS, DELTAS, COINS, OWNERS, IDS, HISTORY] {
            let table = read.open_table(def)?;
            for item in table.iter()? {
                let (key, value) = item?;
                let key = key.value();
                let value = value.value();
                digest.update((key.len() as u64).to_be_bytes());
                digest.update(key);
                digest.update((value.len() as u64).to_be_bytes());
                digest.update(value);
            }
            digest.update([0xff]);
        }
        for item in read.open_table(ACTIVE)?.iter()? {
            let (height, id) = item?;
            digest.update(height.value().to_be_bytes());
            digest.update(id.value());
        }
        digest.update(tip_id(&read.open_table(META)?)?);
        Ok(digest.finalize().into())
    }
}

fn tip_id(meta: &impl ReadableTable<&'static str, &'static [u8]>) -> RunResult<Id> {
    Ok(id_from(meta.get("tip")?.ok_or("missing-tip")?.value())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_recovery_preserves_both_files_on_conflict() -> RunResult<()> {
        let dir = std::env::temp_dir().join(format!(
            "cairn-publish-{}",
            hex::encode(crate::wallet::random::<12>()?)
        ));
        private_directory(&dir)?;
        let staged = dir.join("pending");
        let destination = dir.join("wallet");
        write_new(&staged, b"staged wallet bytes")?;
        write_new(&destination, b"existing wallet bytes")?;
        assert_eq!(
            publish_new_file(&staged, &destination).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&staged)?, b"staged wallet bytes");
        assert_eq!(fs::read(&destination)?, b"existing wallet bytes");

        fs::remove_file(&destination)?;
        publish_new_file(&staged, &destination)?;
        assert_eq!(fs::read(&destination)?, b"staged wallet bytes");
        if staged.exists() {
            fs::remove_file(&staged)?;
        }
        fs::remove_file(&destination)?;
        fs::remove_dir(&dir)?;
        Ok(())
    }

    #[test]
    fn profile_lease_releases_when_another_descriptor_is_still_open() -> RunResult<()> {
        let dir = std::env::temp_dir().join(format!(
            "cairn-profile-lease-{}",
            hex::encode(crate::wallet::random::<12>()?)
        ));
        let net = Network::named("regtest")?;
        let store = Store::open(&dir, net, None, DEFAULT_DISK)?;
        let duplicate = store.lease.0.try_clone()?;
        let contender = || Store::open(&dir, net, None, DEFAULT_DISK);
        assert_eq!(
            contender().err().ok_or("profile-opened-twice")?.to_string(),
            "profile-in-use"
        );
        let digest = store.integrity_digest()?;
        drop(store);
        assert_eq!(contender()?.integrity_digest()?, digest);
        drop(duplicate);
        fs::remove_file(dir.join("chain.redb"))?;
        fs::remove_file(dir.join("rust-profile.lock"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
