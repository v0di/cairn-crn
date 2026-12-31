use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

use redb::{
    CompactionMode, Database, Durability, ReadableDatabase, ReadableTable, ReadableTableMetadata,
    TableDefinition, backends::FileBackend,
};

use crate::{
    Digest, Network,
    chain_index::{ACTIVE, COINS, CONFIRMED, HEADERS, HISTORY, OWNERS, UNDO},
    compact_filter::Filter,
    ledger::{Block, Chain},
    pow::{VerifiedHeader, Verifier},
    wallet_file::{stage, sync_directory},
};

const FORMAT: &[u8] = b"CRNDB002";
const PRUNED_FORMAT: &[u8] = b"CRNDB003";
const META: TableDefinition<u8, &[u8]> = TableDefinition::new("cairn_identity");
const BLOCKS: TableDefinition<u64, &[u8]> = TableDefinition::new("cairn_blocks");
const BLOCK_IDS: TableDefinition<Digest, u64> = TableDefinition::new("cairn_block_ids");
const FILTERS: TableDefinition<Digest, &[u8]> = TableDefinition::new("cairn_block_filters_v1");
const PEERS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("cairn_signed_peers");
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub const MIB: u64 = 1_048_576;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PruneLimit(u64);

impl PruneLimit {
    pub fn from_mib(mib: u64) -> Result<Self> {
        if mib < 2 {
            return Err("The retained block limit must be at least 2 MiB.".into());
        }
        Ok(Self(
            mib.checked_mul(MIB)
                .ok_or("retained block limit overflow")?,
        ))
    }

    pub fn mib(self) -> u64 {
        self.0 / MIB
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrunedStorage {
    pub limit: PruneLimit,
    pub discarded_blocks: u64,
    pub retained_bytes: u64,
}

impl PrunedStorage {
    fn encode(self) -> [u8; 24] {
        let mut bytes = [0; 24];
        bytes[..8].copy_from_slice(&self.limit.0.to_be_bytes());
        bytes[8..16].copy_from_slice(&self.discarded_blocks.to_be_bytes());
        bytes[16..].copy_from_slice(&self.retained_bytes.to_be_bytes());
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let mut read = crate::Reader(bytes);
        let ceiling = u64::from_be_bytes(read.fixed()?);
        let discarded_blocks = u64::from_be_bytes(read.fixed()?);
        let retained_bytes = u64::from_be_bytes(read.fixed()?);
        read.end()?;
        if ceiling % MIB != 0 || ceiling < 2 * MIB || retained_bytes > ceiling {
            return Err("archive-prune-state".into());
        }
        Ok(Self {
            limit: PruneLimit(ceiling),
            discarded_blocks,
            retained_bytes,
        })
    }
}

pub struct Store {
    db: Arc<Database>,
    path: PathBuf,
    chain: Chain,
    next_sequence: u64,
    pruned: Option<PrunedStorage>,
    failed: bool,
}

fn identity(network: Network, pruned: bool) -> Vec<u8> {
    [
        if pruned { PRUNED_FORMAT } else { FORMAT },
        &network.id().to_be_bytes(),
        &Block::genesis(network).header.id(),
    ]
    .concat()
}

fn committed_state(next_sequence: u64, tip: Digest) -> [u8; 72] {
    let mut state = [0; 72];
    state[..8].copy_from_slice(&next_sequence.to_be_bytes());
    state[8..].copy_from_slice(&tip);
    state
}

fn check_identity(read: &redb::ReadTransaction, network: Network) -> Result<bool> {
    let meta = read.open_table(META)?;
    let stored = meta.get(1)?.ok_or("archive-identity")?;
    if stored.value() == identity(network, false) {
        Ok(false)
    } else if stored.value() == identity(network, true) {
        Ok(true)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "incompatible Cairn storage identity",
        )
        .into())
    }
}

impl Store {
    pub(crate) fn archive_path(&self) -> &Path {
        &self.path
    }

    /// Identify an existing archive without opening it for writing or repairing it.
    pub fn archive_network(path: &Path) -> Result<Network> {
        let db = Database::builder().open_read_only(path)?;
        let read = db.begin_read()?;
        let meta = read.open_table(META)?;
        let stored = meta.get(1)?.ok_or("archive-identity")?;
        [Network::Mainnet, Network::Testnet, Network::Regtest]
            .into_iter()
            .find(|network| {
                [false, true]
                    .into_iter()
                    .any(|pruned| stored.value() == identity(*network, pruned))
            })
            .ok_or_else(|| "archive-identity".into())
    }

    pub fn create(network: Network, path: &Path) -> Result<Self> {
        Self::create_with_limit(network, path, None)
    }

    pub fn create_with_limit(
        network: Network,
        path: &Path,
        limit: Option<PruneLimit>,
    ) -> Result<Self> {
        let parent = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let staged = stage(parent, |_| Ok(()))?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&staged.0)?;
        drop(Self::initialise(network, &staged.0, file, limit)?);
        fs::hard_link(&staged.0, path)?;
        drop(staged);
        sync_directory(parent)?;
        Self::open_archive(network, path)
    }

    fn initialise(
        network: Network,
        path: &Path,
        file: fs::File,
        limit: Option<PruneLimit>,
    ) -> Result<Self> {
        let db = Arc::new(
            Database::builder()
                .set_cache_size(8 * 1024 * 1024)
                .create_with_backend(FileBackend::new(file))?,
        );
        let mut write = db.begin_write()?;
        write.set_durability(Durability::Immediate)?;
        let chain = Chain::initialise(network, Arc::clone(&db), &write)?;
        let pruned = limit.map(|limit| PrunedStorage {
            limit,
            discarded_blocks: 0,
            retained_bytes: 0,
        });
        {
            let mut meta = write.open_table(META)?;
            meta.insert(1, identity(network, pruned.is_some()).as_slice())?;
            meta.insert(2, committed_state(0, chain.tip().id()).as_slice())?;
            if let Some(pruned) = pruned {
                meta.insert(3, pruned.encode().as_slice())?;
            }
        }
        write.open_table(BLOCKS)?;
        write.open_table(BLOCK_IDS)?;
        write.commit()?;
        Ok(Self {
            db,
            path: path.to_path_buf(),
            chain,
            next_sequence: 0,
            pruned,
            failed: false,
        })
    }

    pub fn open(network: Network, path: &Path, _clock: u64) -> Result<Self> {
        // Check identity through a read-only handle before redb can repair a file.
        {
            let db = match Database::builder().open_read_only(path) {
                Err(redb::DatabaseError::RepairAborted) => {
                    return Err(
                        "Cairn archive was interrupted. Use recover-db to verify a repaired copy."
                            .into(),
                    );
                }
                result => result?,
            };
            check_identity(&db.begin_read()?, network)?;
        }
        Self::open_archive(network, path)
    }

    /// Repair and replay a copy while preserving the input archive.
    pub fn recover(
        network: Network,
        source: &Path,
        destination: &Path,
        clock: u64,
    ) -> Result<Digest> {
        Self::recover_inner(network, source, destination, clock, false)
    }

    pub fn recover_pruned(
        network: Network,
        source: &Path,
        destination: &Path,
        clock: u64,
    ) -> Result<Digest> {
        Self::recover_inner(network, source, destination, clock, true)
    }

    fn recover_inner(
        network: Network,
        source: &Path,
        destination: &Path,
        clock: u64,
        pruned: bool,
    ) -> Result<Digest> {
        match fs::symlink_metadata(destination) {
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Cairn recovery destination already exists",
                )
                .into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        // Read-only preflight refuses a database held by a live exclusive writer.
        match Database::builder().open_read_only(source) {
            Ok(db) => {
                if check_identity(&db.begin_read()?, network)? != pruned {
                    return Err(
                        "Choose recover-db for an archive or recover-pruned-db for pruned storage."
                            .into(),
                    );
                }
            }
            Err(redb::DatabaseError::RepairAborted) => (),
            Err(error) => return Err(error.into()),
        }
        let source = fs::File::open(source)?;
        let size = source.metadata()?.len();
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let staged = stage(parent, |out| {
            if io::copy(&mut source.take(size.saturating_add(1)), out)? != size {
                return Err(io::Error::other(
                    "Cairn archive changed during recovery copy",
                ));
            }
            Ok(())
        })?;
        let verified = Self::open_archive(network, &staged.0)?;
        if verified.pruned.is_some() != pruned {
            return Err(
                "Choose recover-db for an archive or recover-pruned-db for pruned storage.".into(),
            );
        }
        if pruned {
            verified.verify_retained(clock)?;
        } else {
            verified.verify(clock)?;
        }
        let tip = verified.tip_id();
        drop(verified);
        fs::OpenOptions::new()
            .write(true)
            .open(&staged.0)?
            .sync_all()?;
        // The initial check avoids unnecessary replay. The link still refuses
        // any path created by another process while recovery was running.
        fs::hard_link(&staged.0, destination)?;
        drop(staged);
        sync_directory(parent)?;
        Ok(tip)
    }

    fn open_archive(network: Network, path: &Path) -> Result<Self> {
        let db = Arc::new(
            Database::builder()
                .set_cache_size(8 * 1024 * 1024)
                .set_check_integrity_on_open(true)
                .open(path)?,
        );
        let read = db.begin_read()?;
        let is_pruned = check_identity(&read, network)?;
        let (next_sequence, tip, pruned) = {
            let meta = read.open_table(META)?;
            let committed = meta.get(2)?.ok_or("archive-committed-state")?;
            let mut fields = crate::Reader(committed.value());
            let count = u64::from_be_bytes(fields.fixed()?);
            let tip = fields.fixed()?;
            fields.end()?;
            let pruned = meta
                .get(3)?
                .map(|entry| PrunedStorage::decode(entry.value()))
                .transpose()?;
            if is_pruned != pruned.is_some() {
                return Err("archive-prune-mode-mismatch".into());
            }
            let first = pruned.map_or(0, |state| state.discarded_blocks);
            let retained = count.checked_sub(first).ok_or("archive-prune-sequence")?;
            let blocks = read.open_table(BLOCKS)?;
            if blocks.len()? != retained
                || read.open_table(BLOCK_IDS)?.len()? != count
                || blocks.first()?.map(|(index, _)| index.value())
                    != (retained != 0).then_some(first)
                || blocks.last()?.map(|(index, _)| index.value()) != count.checked_sub(1)
                || pruned.is_some_and(|state| (state.retained_bytes == 0) != (retained == 0))
            {
                return Err(
                    io::Error::other("Cairn archive does not match its committed state").into(),
                );
            }
            (count, tip, pruned)
        };
        drop(read);
        let chain = Chain::open(network, Arc::clone(&db), tip)?;
        Ok(Self {
            db,
            path: path.to_path_buf(),
            chain,
            next_sequence,
            pruned,
            failed: false,
        })
    }

    /// Re-execute all accepted blocks in arrival order against independently rebuilt indexes.
    pub fn verify(&self, clock: u64) -> Result<()> {
        if self.pruned.is_some_and(|state| state.discarded_blocks != 0) {
            return Err("Complete replay requires an archival peer. Use check-retained for a local pruned database.".into());
        }
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let temporary = stage(parent, |_| Ok(()))?;
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&temporary.0)?;
        let mut rebuilt = Self::initialise(self.chain.network(), &temporary.0, file, None)?;
        let original = self.db.begin_read()?;
        for record in original.open_table(BLOCKS)?.iter()? {
            let (key, value) = record?;
            if key.value() != rebuilt.next_sequence {
                return Err("archive-sequence-gap".into());
            }
            rebuilt.accept(Block::decode(value.value())?, clock)?;
        }
        if rebuilt.tip_id() != self.tip_id() || rebuilt.next_sequence != self.next_sequence {
            return Err("archive-replay-tip-mismatch".into());
        }
        let other = rebuilt.db.begin_read()?;
        macro_rules! compare {
            ($definition:expr) => {{
                let actual = original.open_table($definition)?;
                let expected = other.open_table($definition)?;
                if actual.len()? != expected.len()? {
                    return Err("archive-index-size-mismatch".into());
                }
                for (actual, expected) in actual.iter()?.zip(expected.iter()?) {
                    let (ak, av) = actual?;
                    let (ek, ev) = expected?;
                    if ak.value() != ek.value() || av.value() != ev.value() {
                        return Err("archive-index-value-mismatch".into());
                    }
                }
            }};
        }
        compare!(HEADERS);
        compare!(ACTIVE);
        compare!(COINS);
        compare!(OWNERS);
        compare!(CONFIRMED);
        compare!(UNDO);
        compare!(HISTORY);
        compare!(BLOCK_IDS);
        // Older databases may lack filters. Any recorded filter must agree
        // exactly with the one rebuilt from the validated archive.
        match original.open_table(FILTERS) {
            Ok(filters) => {
                let rebuilt = other.open_table(FILTERS)?;
                for item in filters.iter()? {
                    let (id, value) = item?;
                    if rebuilt
                        .get(id.value())?
                        .is_none_or(|expected| expected.value() != value.value())
                    {
                        return Err("archive-filter-index-mismatch".into());
                    }
                }
            }
            Err(redb::TableError::TableDoesNotExist(_)) => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    pub fn chain(&self) -> &Chain {
        &self.chain
    }

    pub fn pruned_storage(&self) -> Option<PrunedStorage> {
        self.pruned
    }

    pub fn set_prune_limit(&mut self, limit: PruneLimit) -> Result<()> {
        let mut state = self.pruned.ok_or(
            "This database is archival. Create a separate pruned database and synchronize it from genesis.",
        )?;
        if self.failed {
            return Err("Cairn store must reopen after a write failure".into());
        }
        if limit == state.limit {
            return Ok(());
        }
        state.limit = limit;
        let result = (|| -> Result<()> {
            let mut write = self.db.begin_write()?;
            write.set_durability(Durability::Immediate)?;
            prune_blocks(&mut write.open_table(BLOCKS)?, &mut state)?;
            write
                .open_table(META)?
                .insert(3, state.encode().as_slice())?;
            write.commit()?;
            Ok(())
        })();
        if result.is_ok() {
            self.pruned = Some(state);
        } else {
            self.failed = true;
        }
        result
    }

    /// Validate retained data. This cannot re-execute transactions in discarded blocks.
    pub fn verify_retained(&self, clock: u64) -> Result<()> {
        let Some(state) = self.pruned else {
            return self.verify(clock);
        };
        if state.discarded_blocks == 0 {
            self.verify(clock)?;
        }
        let read = self.db.begin_read()?;
        let view = crate::chain_index::View::open(&read)?;
        let index = read.open_table(BLOCK_IDS)?;
        let blocks = read.open_table(BLOCKS)?;
        if read.open_table(HEADERS)?.len()?
            != self
                .next_sequence
                .checked_add(1)
                .ok_or("archive-sequence")?
            || read.open_table(UNDO)?.len()? != self.next_sequence
        {
            return Err("archive-prune-index-count".into());
        }
        let mut verifier = Verifier::new()?;
        let mut bytes = 0u64;
        for (offset, row) in blocks.iter()?.enumerate() {
            let (sequence, raw) = row?;
            let block = Block::decode(raw.value())?;
            let id = block.header.id();
            block.verify_commitment()?;
            if sequence.value() != state.discarded_blocks + offset as u64
                || index.get(id)?.map(|entry| entry.value()) != Some(sequence.value())
                || view
                    .header(&id)?
                    .is_none_or(|(stored, _)| stored != block.header)
                || block.header.network != self.chain.network()
            {
                return Err("archive-prune-block-index".into());
            }
            view.undo(&id)?;
            verifier.verify(&block.header)?;
            if self.block_filter(&id)? != Some(Filter::for_block(&block)?.encode()) {
                return Err("archive-prune-filter-mismatch".into());
            }
            bytes = bytes
                .checked_add(raw.value().len() as u64)
                .ok_or("archive-prune-size")?;
        }
        if bytes != state.retained_bytes {
            return Err("archive-prune-size".into());
        }
        Ok(())
    }

    pub fn compact_pruned(network: Network, path: &Path, clock: u64) -> Result<bool> {
        let Self {
            db, chain, pruned, ..
        } = Self::open(network, path, clock)?;
        if pruned.is_none() {
            return Err("compact-pruned-db requires a pruned database".into());
        }
        drop(chain);
        let mut db = Arc::try_unwrap(db).map_err(|_| "database has open users")?;
        Ok(db.compact(CompactionMode::Balanced)?)
    }

    pub fn accept(&mut self, block: Block, clock: u64) -> Result<bool> {
        self.accept_inner(block, clock, None)
    }

    pub(crate) fn take_verifier(&mut self) -> Result<Verifier> {
        Ok(self.chain.take_verifier()?)
    }

    pub(crate) fn accept_proven(
        &mut self,
        block: Block,
        clock: u64,
        proof: VerifiedHeader,
    ) -> Result<bool> {
        self.accept_inner(block, clock, Some(proof))
    }

    fn accept_inner(
        &mut self,
        block: Block,
        clock: u64,
        proof: Option<VerifiedHeader>,
    ) -> Result<bool> {
        if self.failed {
            return Err(io::Error::other("Cairn store must reopen after a write failure").into());
        }
        let id = block.header.id();
        let raw = block.encode();
        let filter = Filter::for_block(&block)?.encode();
        let prepared = match proof {
            Some(proof) => self.chain.prepare_proven(block, clock, proof),
            None => self.chain.prepare(block, clock),
        }
        .map_err(io::Error::other)?;
        let next = self
            .next_sequence
            .checked_add(1)
            .ok_or_else(|| io::Error::other("block sequence exhausted"))?;
        let state = committed_state(next, prepared.next_tip(self.tip_id()));
        self.pruned = match self.append(id, &raw, &filter, &state, &prepared) {
            Ok(pruned) => pruned,
            Err(error) => {
                self.failed = true;
                return Err(error);
            }
        };
        self.next_sequence = next;
        Ok(self.chain.update_tip(prepared))
    }

    pub fn block_bytes(&self, id: &Digest) -> Result<Option<Vec<u8>>> {
        self.read_body(id, false)
    }

    pub(crate) fn required_block(&self, id: &Digest) -> Result<Vec<u8>> {
        self.read_body(id, true)?
            .ok_or_else(|| "block-unavailable".into())
    }

    fn read_body(&self, id: &Digest, require_body: bool) -> Result<Option<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let index = read.open_table(BLOCK_IDS)?;
        let Some(sequence) = index.get(id)? else {
            return Ok(None);
        };
        if self
            .pruned
            .is_some_and(|state| sequence.value() < state.discarded_blocks)
        {
            if require_body {
                return Err("block-pruned".into());
            }
            return Ok(None);
        }
        let table = read.open_table(BLOCKS)?;
        let entry = table
            .get(sequence.value())?
            .ok_or_else(|| io::Error::other("missing indexed block"))?;
        Ok(Some(entry.value().to_vec()))
    }

    pub(crate) fn block_filter(&self, id: &Digest) -> Result<Option<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let table = match read.open_table(FILTERS) {
            Ok(table) => table,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let Some(value) = table.get(id)? else {
            return Ok(None);
        };
        let bytes = value.value();
        let (commitment, filter) = bytes.split_at_checked(64).ok_or("archive-filter-length")?;
        if commitment != Filter::commitment(filter, id, &[0; 64]) {
            return Err("archive-filter-checksum".into());
        }
        Filter::decode(filter)?;
        Ok(Some(filter.to_vec()))
    }

    pub(crate) fn peer_records(&self) -> Result<Vec<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let table = match read.open_table(PEERS) {
            Ok(table) => table,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        if table.len()? > crate::discovery::MAX_RECORDS as u64 {
            return Err("peer-table-limit".into());
        }
        let mut raw = Vec::new();
        for entry in table.iter()? {
            let (_, value) = entry?;
            if value.value().len() == crate::discovery::RECORD_BYTES {
                raw.push(value.value().to_vec());
            }
        }
        Ok(raw)
    }

    pub(crate) fn replace_peer_records<'a>(
        &self,
        records: impl Iterator<Item = (&'a Digest, &'a [u8])>,
    ) -> Result<()> {
        let mut transaction = self.db.begin_write()?;
        transaction.set_durability(Durability::Immediate)?;
        {
            let mut table = transaction.open_table(PEERS)?;
            table.retain(|_, _| false)?;
            for (id, raw) in records {
                table.insert(id.as_slice(), raw)?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    fn append(
        &self,
        id: Digest,
        raw: &[u8],
        filter: &[u8],
        state: &[u8; 72],
        prepared: &crate::ledger::PreparedBlock,
    ) -> Result<Option<PrunedStorage>> {
        let mut write = self.db.begin_write()?;
        write.set_durability(Durability::Immediate)?;
        let mut pruned = self.pruned;
        {
            let mut blocks = write.open_table(BLOCKS)?;
            if blocks.insert(self.next_sequence, raw)?.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Cairn duplicate block sequence",
                )
                .into());
            }
            if let Some(state) = &mut pruned {
                state.retained_bytes = state
                    .retained_bytes
                    .checked_add(raw.len() as u64)
                    .ok_or("archive-prune-size")?;
                prune_blocks(&mut blocks, state)?;
            }
        }
        if write
            .open_table(BLOCK_IDS)?
            .insert(id, self.next_sequence)?
            .is_some()
        {
            return Err("archive-duplicate-block-id".into());
        }
        self.chain.write_prepared(&write, prepared)?;
        let commitment = Filter::commitment(filter, &id, &[0; 64]);
        let filter = [&commitment[..], filter].concat();
        if write
            .open_table(FILTERS)?
            .insert(id, filter.as_slice())?
            .is_some()
        {
            return Err("archive-duplicate-filter".into());
        }
        {
            let mut meta = write.open_table(META)?;
            meta.insert(2, state.as_slice())?;
            if let Some(pruned) = pruned {
                meta.insert(3, pruned.encode().as_slice())?;
            }
        }
        write.commit()?;
        Ok(pruned)
    }

    pub fn tip_id(&self) -> Digest {
        self.chain.tip().id()
    }
}

fn prune_blocks(blocks: &mut redb::Table<'_, u64, &[u8]>, state: &mut PrunedStorage) -> Result<()> {
    while state.retained_bytes > state.limit.0 {
        let (sequence, raw) = blocks.pop_first()?.ok_or("archive-prune-sequence")?;
        if sequence.value() != state.discarded_blocks {
            return Err("archive-prune-sequence".into());
        }
        state.retained_bytes = state
            .retained_bytes
            .checked_sub(raw.value().len() as u64)
            .ok_or("archive-prune-size")?;
        state.discarded_blocks = state
            .discarded_blocks
            .checked_add(1)
            .ok_or("archive-prune-sequence")?;
    }
    Ok(())
}
