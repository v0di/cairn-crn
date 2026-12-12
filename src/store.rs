use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

use redb::{
    Database, Durability, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    backends::FileBackend,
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
const META: TableDefinition<u8, &[u8]> = TableDefinition::new("cairn_identity");
const BLOCKS: TableDefinition<u64, &[u8]> = TableDefinition::new("cairn_blocks");
const BLOCK_IDS: TableDefinition<Digest, u64> = TableDefinition::new("cairn_block_ids");
const FILTERS: TableDefinition<Digest, &[u8]> = TableDefinition::new("cairn_block_filters_v1");
const PEERS: TableDefinition<&[u8], &[u8]> = TableDefinition::new("cairn_signed_peers");
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub struct Store {
    db: Arc<Database>,
    path: PathBuf,
    chain: Chain,
    next_sequence: u64,
    failed: bool,
}

fn identity(network: Network) -> Vec<u8> {
    [
        FORMAT,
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

fn check_identity(read: &redb::ReadTransaction, network: Network) -> Result<()> {
    let meta = read.open_table(META)?;
    if meta.get(1)?.as_ref().map(|value| value.value()) != Some(identity(network).as_slice()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "incompatible Cairn storage identity",
        )
        .into());
    }
    Ok(())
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
            .find(|network| stored.value() == identity(*network))
            .ok_or_else(|| "archive-identity".into())
    }

    pub fn create(network: Network, path: &Path) -> Result<Self> {
        let parent = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let staged = stage(parent, |_| Ok(()))?;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&staged.0)?;
        drop(Self::initialise(network, &staged.0, file)?);
        fs::hard_link(&staged.0, path)?;
        drop(staged);
        sync_directory(parent)?;
        Self::open_archive(network, path)
    }

    fn initialise(network: Network, path: &Path, file: fs::File) -> Result<Self> {
        let db = Arc::new(
            Database::builder()
                .set_cache_size(8 * 1024 * 1024)
                .create_with_backend(FileBackend::new(file))?,
        );
        let mut write = db.begin_write()?;
        write.set_durability(Durability::Immediate)?;
        let chain = Chain::initialise(network, Arc::clone(&db), &write)?;
        {
            let mut meta = write.open_table(META)?;
            meta.insert(1, identity(network).as_slice())?;
            meta.insert(2, committed_state(0, chain.tip().id()).as_slice())?;
        }
        write.open_table(BLOCKS)?;
        write.open_table(BLOCK_IDS)?;
        write.commit()?;
        Ok(Self {
            db,
            path: path.to_path_buf(),
            chain,
            next_sequence: 0,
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
            Ok(db) => check_identity(&db.begin_read()?, network)?,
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
        verified.verify(clock)?;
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
        check_identity(&read, network)?;
        let (next_sequence, tip) = {
            let meta = read.open_table(META)?;
            let committed = meta.get(2)?.ok_or("archive-committed-state")?;
            let mut fields = crate::Reader(committed.value());
            let count = u64::from_be_bytes(fields.fixed()?);
            let tip = fields.fixed()?;
            fields.end()?;
            let blocks = read.open_table(BLOCKS)?;
            if blocks.len()? != count
                || read.open_table(BLOCK_IDS)?.len()? != count
                || blocks
                    .last()?
                    .map(|(index, _)| index.value().checked_add(1))
                    != count.checked_sub(1).map(|_| Some(count))
            {
                return Err(
                    io::Error::other("Cairn archive does not match its committed state").into(),
                );
            }
            (count, tip)
        };
        drop(read);
        let chain = Chain::open(network, Arc::clone(&db), tip)?;
        Ok(Self {
            db,
            path: path.to_path_buf(),
            chain,
            next_sequence,
            failed: false,
        })
    }

    /// Re-execute all accepted blocks in arrival order against independently rebuilt indexes.
    pub fn verify(&self, clock: u64) -> Result<()> {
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
        let mut rebuilt = Self::initialise(self.chain.network(), &temporary.0, file)?;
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
        if let Err(error) = self.append(id, &raw, &filter, &state, &prepared) {
            self.failed = true;
            return Err(error);
        }
        self.next_sequence = next;
        Ok(self.chain.update_tip(prepared))
    }

    pub fn block_bytes(&self, id: &Digest) -> Result<Option<Vec<u8>>> {
        let read = self.db.begin_read()?;
        let index = read.open_table(BLOCK_IDS)?;
        let Some(sequence) = index.get(id)? else {
            return Ok(None);
        };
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
    ) -> Result<()> {
        let mut write = self.db.begin_write()?;
        write.set_durability(Durability::Immediate)?;
        {
            let mut blocks = write.open_table(BLOCKS)?;
            if blocks.insert(self.next_sequence, raw)?.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Cairn duplicate block sequence",
                )
                .into());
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
        write.open_table(META)?.insert(2, state.as_slice())?;
        write.commit()?;
        Ok(())
    }

    pub fn tip_id(&self) -> Digest {
        self.chain.tip().id()
    }
}
