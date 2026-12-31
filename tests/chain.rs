use cairn::Network;
use std::{
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::Duration,
};

use cairn::{
    crypto,
    header_chain::HeaderChain,
    ledger::{Block, Chain, subsidy},
    pow,
    store::Store,
    transaction::{Body, Outpoint, Output, Transaction},
    wallet::Recovery,
    wallet_file,
};
use zeroize::Zeroizing;

static RUNNING: AtomicBool = AtomicBool::new(false);

fn mine(block: &mut Block) {
    block.header = pow::mine(&block.header, 1024, 1, pow::MEMORY_KIB, &RUNNING)
        .unwrap()
        .expect("bounded test mining");
}

struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::getrandom(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!("cairn-test-{}", hex::encode(random)));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        for file in [
            "chain.redb",
            "recovered.redb",
            "staged-block.bin",
            "wallet.cpw",
            "wallet.cpw.lock",
            "backup.cpw",
        ] {
            let _ = std::fs::remove_file(self.0.join(file));
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[test]
fn near_two_mib_block_survives_filtering_and_replay() {
    let network = Network::Regtest;
    let temp = Temporary::new();
    let path = temp.0.join("chain.redb");
    let mut store = Store::create(network, &path).unwrap();
    let key = Recovery::restore(network, Zeroizing::new([71; 32]))
        .spending_key(0)
        .unwrap();
    let owner = crypto::owner(network, &key.public_key());
    let mut rewards = Vec::new();
    let mut inputs = Vec::new();
    for height in 1..=5 {
        let mut payments = Vec::new();
        if height >= 4 {
            let count = if height == 4 { 128 } else { 5 };
            let split = Transaction::authorize(
                Body {
                    network,
                    height: 0,
                    extra: 0,
                    inputs: vec![Outpoint {
                        txid: rewards[height - 4],
                        index: 0,
                    }],
                    outputs: vec![
                        Output {
                            owner,
                            amount: 1_000_000
                        };
                        count
                    ],
                },
                &[&key],
            )
            .unwrap();
            inputs.extend((0..count as u32).map(|index| Outpoint {
                txid: split.id(),
                index,
            }));
            payments.push(split);
        }
        let mut block = store
            .chain()
            .template(
                &store.tip_id(),
                store.chain().tip().time + 10,
                height as u64,
                owner,
                payments,
            )
            .unwrap();
        mine(&mut block);
        rewards.push(block.transactions()[0].id());
        store.accept(block, cairn::now()).unwrap();
    }

    // 321 block overhead + 133 × 7314 bytes + 15612 × 72 bytes.
    let mut payments = Vec::new();
    let mut recipient = 0u32;
    for (i, point) in inputs.into_iter().enumerate() {
        let count = if i < 51 { 118 } else { 117 };
        let outputs = (0..count)
            .map(|_| {
                recipient += 1;
                let mut destination = [0; 64];
                destination[..4].copy_from_slice(&recipient.to_be_bytes());
                Output {
                    owner: destination,
                    amount: 1000,
                }
            })
            .collect();
        payments.push(
            Transaction::authorize(
                Body {
                    network,
                    height: 0,
                    extra: 0,
                    inputs: vec![point],
                    outputs,
                },
                &[&key],
            )
            .unwrap(),
        );
    }
    assert_eq!(recipient, 15_612);
    let parent = store.tip_id();
    let time = store.chain().tip().time + 10;
    let mut block = store
        .chain()
        .template(&parent, time, 6, owner, payments.clone())
        .unwrap();
    assert_eq!(block.encode().len(), 2_097_147);
    let mut oversized = payments.pop().unwrap().body().clone();
    oversized.outputs.push(Output { owner, amount: 1 });
    payments.push(Transaction::authorize(oversized, &[&key]).unwrap());
    assert_eq!(
        store
            .chain()
            .template(&parent, time, 6, owner, payments)
            .err(),
        Some("block-size")
    );
    assert_eq!(store.tip_id(), parent);

    mine(&mut block);
    let id = block.header.id();
    let bytes = block.encode();
    let filter = cairn::compact_filter::Filter::for_block(&block)
        .unwrap()
        .encode();
    let decoded = cairn::compact_filter::Filter::decode(&filter).unwrap();
    for tx in &block.transactions()[1..] {
        assert!(decoded.matches_spend(&id, &tx.body().inputs[0]));
        for output in &tx.body().outputs {
            assert!(decoded.matches_owner(&id, &output.owner));
        }
    }
    let last = block
        .transactions()
        .last()
        .unwrap()
        .body()
        .outputs
        .last()
        .unwrap()
        .owner;
    assert!(
        store
            .accept(Block::decode(&bytes).unwrap(), cairn::now())
            .unwrap()
    );
    drop(store);
    let reopened = Store::open(network, &path, cairn::now()).unwrap();
    assert_eq!(reopened.tip_id(), id);
    assert_eq!(reopened.chain().balance(&last).unwrap(), (1000, 0));
    assert_eq!(reopened.block_bytes(&id).unwrap(), Some(bytes));
    reopened.verify(cairn::now()).unwrap();
}

#[test]
fn wallet_file_round_trip_has_no_overwrite_path() {
    let temp = Temporary::new();
    let active = temp.0.join("wallet.cpw");
    let backup = temp.0.join("backup.cpw");
    let key = Recovery::generate(Network::Regtest).unwrap();
    let password = b"disposable development test password";
    wallet_file::create(&active, &key, password).unwrap();
    assert!(
        wallet_file::copy_verified(Network::Regtest, &active, &backup, b"wrong-password").is_err()
    );
    assert!(!backup.exists());
    wallet_file::copy_verified(Network::Regtest, &active, &backup, password).unwrap();
    assert_eq!(
        wallet_file::create(&active, &key, password)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        wallet_file::copy_verified(Network::Regtest, &active, &backup, password)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 2);
    assert!(wallet_file::load(Network::Testnet, &active, password).is_err());
    assert_eq!(
        std::fs::read(&active).unwrap(),
        std::fs::read(&backup).unwrap()
    );
    let decoded = wallet_file::load(Network::Regtest, &backup, password).unwrap();
    assert_eq!(
        key.spending_key(0).unwrap().public_key(),
        decoded.spending_key(0).unwrap().public_key()
    );
    let lock_path = temp.0.join("wallet.cpw.lock");
    let lock = std::fs::File::create_new(lock_path).unwrap();
    let next_password = b"new disposable test password";
    lock.try_lock().unwrap();
    assert!(
        wallet_file::change_password(Network::Regtest, &active, password, next_password).is_err()
    );
    drop(lock);
    let original = std::fs::read(&active).unwrap();
    assert!(
        wallet_file::change_password(Network::Regtest, &active, b"wrong", next_password).is_err()
    );
    assert_eq!(std::fs::read(&active).unwrap(), original);
    wallet_file::change_password(Network::Regtest, &active, password, next_password).unwrap();
    assert!(wallet_file::load(Network::Regtest, &active, password).is_err());
    let changed = wallet_file::load(Network::Regtest, &active, next_password).unwrap();
    assert_eq!(
        key.spending_key(u32::MAX).unwrap().public_key(),
        changed.spending_key(u32::MAX).unwrap().public_key()
    );
    assert_eq!(std::fs::read(&backup).unwrap(), original);
}

#[test]
fn profiles_reject_another_chain_and_archive_metadata() {
    for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
        let temp = Temporary::new();
        let path = temp.0.join("chain.redb");
        let clock = Block::genesis(network).header.time + 10;
        let created = Store::create(network, &path).unwrap().tip_id();
        let before = std::fs::read(&path).unwrap();
        for other in [Network::Mainnet, Network::Testnet, Network::Regtest]
            .into_iter()
            .filter(|item| *item != network)
        {
            assert!(Store::open(other, &path, clock).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        let store = Store::open(network, &path, clock).unwrap();
        assert_eq!(store.tip_id(), created);
    }
}

#[test]
fn coinbase_claim_is_bounded_to_the_grain_and_underclaim_stays_unissued() {
    const FIRST_REWARD: u64 = 5_000_000_000;
    let temp = Temporary::new();
    let archive = temp.0.join("chain.redb");
    let network = Network::Regtest;
    let owner = [19; 64];
    let mut store = Store::create(network, &archive).unwrap();
    let genesis = store.tip_id();
    let clock = store.chain().tip().time + 10;
    let header = store
        .chain()
        .template(&genesis, clock, 0, owner, vec![])
        .unwrap()
        .header;
    let candidate = |amount| {
        let reward = Transaction::authorize(
            Body {
                network,
                height: 1,
                extra: 0,
                inputs: vec![],
                outputs: vec![Output { owner, amount }],
            },
            &[],
        )
        .unwrap();
        let mut block = Block::assemble(header.clone(), vec![reward]).unwrap();
        mine(&mut block);
        block
    };
    assert_eq!(
        store
            .accept(candidate(FIRST_REWARD + 1), clock)
            .unwrap_err()
            .to_string(),
        "coinbase-reward"
    );
    assert_eq!(store.tip_id(), genesis);
    assert_eq!(store.chain().balance(&owner).unwrap(), (0, 0));
    store.verify(clock).unwrap();
    drop(store);

    let mut store = Store::open(network, &archive, clock).unwrap();
    assert_eq!(store.tip_id(), genesis);
    assert_eq!(store.chain().balance(&owner).unwrap(), (0, 0));
    store.verify(clock).unwrap();

    let paid = candidate(FIRST_REWARD - 1);
    let expected = paid.header.id();
    assert!(store.accept(paid, clock).unwrap());
    store.verify(clock).unwrap();
    assert_eq!(
        store.chain().balance(&owner).unwrap(),
        (0, FIRST_REWARD - 1)
    );
    drop(store);
    let reopened = Store::open(network, &archive, clock).unwrap();
    assert_eq!(reopened.tip_id(), expected);
    assert_eq!(
        reopened.chain().balance(&owner).unwrap(),
        (0, FIRST_REWARD - 1)
    );
}

#[test]
fn replay_detects_a_missing_tail_even_in_an_intact_database() {
    let temp = Temporary::new();
    let archive = temp.0.join("chain.redb");
    let mut store = Store::create(Network::Regtest, &archive).unwrap();
    let clock = store.chain().tip().time + 1;
    let mut block = store
        .chain()
        .template(&store.tip_id(), clock, 4, [9; 64], vec![])
        .unwrap();
    mine(&mut block);
    assert!(store.accept(block, clock).unwrap());
    drop(store);

    let db = redb::Database::open(&archive).unwrap();
    let tx = db.begin_write().unwrap();
    let table = redb::TableDefinition::<u64, &[u8]>::new("cairn_blocks");
    assert!(tx.open_table(table).unwrap().remove(0).unwrap().is_some());
    tx.commit().unwrap();
    drop(db);

    match Store::open(Network::Regtest, &archive, clock) {
        Ok(_) => panic!("missing committed block silently accepted"),
        Err(error) => assert!(error.to_string().contains("committed state")),
    }
}

#[test]
fn replay_detects_an_incorrect_activity_index() {
    let temp = Temporary::new();
    let archive = temp.0.join("chain.redb");
    let mut store = Store::create(Network::Regtest, &archive).unwrap();
    let clock = store.chain().tip().time + 10;
    let owner = [9; 64];
    let mut block = store
        .chain()
        .template(&store.tip_id(), clock, 4, owner, vec![])
        .unwrap();
    mine(&mut block);
    let coinbase = block.transactions()[0].id();
    assert!(store.accept(block, clock).unwrap());
    store.verify(clock).unwrap();
    drop(store);

    let mut key = [0; 132];
    key[..64].copy_from_slice(&owner);
    key[64..68].copy_from_slice(&(u32::MAX - 1).to_be_bytes());
    key[68..].copy_from_slice(&coinbase);
    let db = redb::Database::open(&archive).unwrap();
    let write = db.begin_write().unwrap();
    let history = redb::TableDefinition::<[u8; 132], [u8; 17]>::new("history_v1");
    let mut value = [0; 17];
    value[..8].copy_from_slice(&clock.to_be_bytes());
    value[8..16].copy_from_slice(&4_999_999_999_i64.to_be_bytes());
    value[16] = 1;
    assert!(
        write
            .open_table(history)
            .unwrap()
            .insert(key, value)
            .unwrap()
            .is_some()
    );
    write.commit().unwrap();
    drop(db);

    let store = Store::open(Network::Regtest, &archive, clock).unwrap();
    assert_eq!(
        store.verify(clock).unwrap_err().to_string(),
        "archive-index-value-mismatch"
    );
}

#[test]
fn mine_mature_sign_validate_confirm_and_reopen() {
    let key = Recovery::restore(Network::Regtest, Zeroizing::new([1; 32]))
        .spending_key(0)
        .unwrap();
    let recipient_key = Recovery::restore(Network::Regtest, Zeroizing::new([2; 32]))
        .spending_key(0)
        .unwrap();
    let owner = crypto::owner(Network::Regtest, &key.public_key());
    let recipient = crypto::owner(Network::Regtest, &recipient_key.public_key());
    let temp = Temporary::new();
    let path = temp.0.join("chain.redb");
    let mut node = Store::create(Network::Regtest, &path).unwrap();
    let genesis = node.chain().tip().time;
    let mut spend = None;
    let mut first = None;
    for height in 1u32..=3 {
        let time = genesis + 10 * u64::from(height);
        let mut block = node
            .chain()
            .template(&node.tip_id(), time, 11, owner, vec![])
            .unwrap();
        mine(&mut block);
        if height == 1 {
            let point = Outpoint {
                txid: block.transactions()[0].id(),
                index: 0,
            };
            first = Some(point);
            spend = Some(
                Transaction::authorize(
                    Body {
                        network: Network::Regtest,
                        height: 0,
                        extra: 0,
                        inputs: vec![point],
                        outputs: vec![Output {
                            amount: 4_999_999_987,
                            owner: recipient,
                        }],
                    },
                    &[&key],
                )
                .unwrap(),
            );
        }
        node.accept(Block::decode(&block.encode()).unwrap(), time)
            .unwrap();
        if height < 3 {
            assert_eq!(
                node.chain().balance(&owner).unwrap(),
                (0, 5_000_000_000 * u64::from(height))
            );
            assert_eq!(
                node.chain()
                    .template(
                        &node.tip_id(),
                        time + 10,
                        11,
                        owner,
                        vec![spend.clone().unwrap()]
                    )
                    .err(),
                Some("immature-coinbase")
            );
        }
    }
    let time = genesis + 40;
    let spend = spend.unwrap();
    let previous_id = node.tip_id();
    let mut changed = spend.encode();
    changed[98] ^= 1;
    let changed = Transaction::decode(&changed).unwrap();
    assert_eq!(
        node.chain()
            .template(&previous_id, time, 11, owner, vec![changed])
            .err(),
        Some("invalid-signature")
    );
    assert!(
        node.chain()
            .template(
                &previous_id,
                time,
                11,
                owner,
                vec![spend.clone(), spend.clone()]
            )
            .is_err()
    );
    let mut valid = node
        .chain()
        .template(&previous_id, time, 11, owner, vec![spend.clone()])
        .unwrap();
    let mut invalid_coinbase = valid.transactions()[0].body().clone();
    invalid_coinbase.outputs[0].amount += 1;
    let mut invalid = Block::assemble(
        valid.header.clone(),
        vec![
            Transaction::authorize(invalid_coinbase, &[]).unwrap(),
            spend,
        ],
    )
    .unwrap();
    mine(&mut invalid);
    assert_eq!(
        node.accept(invalid, time).unwrap_err().to_string(),
        "coinbase-reward"
    );
    assert_eq!(node.tip_id(), previous_id);
    mine(&mut valid);
    assert!(node.accept(valid, time).unwrap());
    assert!(node.chain().unspent(&first.unwrap()).unwrap().is_none());
    assert_eq!(
        node.chain().balance(&recipient).unwrap(),
        (4_999_999_987, 0)
    );
    assert_eq!(
        node.chain().balance(&owner).unwrap(),
        (5_000_000_000, 10_000_000_013)
    );
    assert!(Store::create(Network::Regtest, &path).is_err());
    assert!(Store::open(Network::Regtest, &path, time).is_err());
    let tip = node.tip_id();
    let work = node.chain().chainwork().clone();
    drop(node);
    let replayed = Store::open(Network::Regtest, &path, time).unwrap();
    assert_eq!(replayed.tip_id(), tip);
    assert_eq!(replayed.chain().chainwork(), &work);
    assert_eq!(
        replayed.chain().balance(&owner).unwrap(),
        (5_000_000_000, 10_000_000_013)
    );
    assert_eq!(
        replayed.chain().balance(&recipient).unwrap(),
        (4_999_999_987, 0)
    );
}

#[test]
fn shorter_chain_wins_by_work_and_reverses_outputs() {
    let network = Network::Regtest;
    let mut chain = Chain::new(network).unwrap();
    let mut light = HeaderChain::new(network).unwrap();
    let genesis = chain.tip().clone();
    let mut left = genesis.id();
    let mut detached = Vec::new();
    for index in 0..4 {
        let time = genesis.time + 130 + index * 10;
        let mut block = chain.template(&left, time, index, [1; 64], vec![]).unwrap();
        mine(&mut block);
        assert!(light.accept(block.header.clone(), time).unwrap());
        left = block.header.id();
        let reward = block.transactions()[0].id();
        detached.push(reward);
        assert!(chain.accept(block, time).unwrap());
        assert_eq!(
            chain.confirmed_height(&reward).unwrap(),
            Some(1 + index as u32)
        );
    }
    assert_eq!(chain.tip().height, 4);
    assert_eq!(chain.chainwork().to_string(), "7");
    let mut right = genesis.id();
    let mut right_blocks = Vec::new();
    for index in 1..=3 {
        let time = genesis.time + index;
        let mut block = chain
            .template(&right, time, index, [2; 64], vec![])
            .unwrap();
        mine(&mut block);
        assert_eq!(
            light.accept(block.header.clone(), time).unwrap(),
            index == 3
        );
        right = block.header.id();
        right_blocks.push(block.clone());
        assert_eq!(chain.accept(block, time).unwrap(), index == 3);
    }
    assert_eq!(chain.tip().height, 3);
    assert_eq!(chain.tip().id(), right);
    assert_eq!(light.tip(), chain.tip());
    assert!(light.head(4).is_none());
    assert_eq!(chain.chainwork().to_string(), "8");
    assert_eq!(chain.balance(&[1; 64]).unwrap(), (0, 0));
    assert_eq!(chain.spendable(&[1; 64]).unwrap().count(), 0);
    for reward in detached {
        assert_eq!(chain.confirmed_height(&reward).unwrap(), None);
    }
    assert_eq!(
        chain.balance(&[2; 64]).unwrap(),
        (subsidy(1), subsidy(2) + subsidy(3))
    );
    let mut replay = Chain::new(Network::Regtest).unwrap();
    for (height, block) in (1..).zip(right_blocks) {
        assert_eq!(
            chain
                .confirmed_height(&block.transactions()[0].id())
                .unwrap(),
            Some(height)
        );
        assert_eq!(chain.active_id(height).unwrap(), Some(block.header.id()));
        assert!(replay.accept(block, genesis.time + 3).unwrap());
    }
    assert_eq!(replay.chainwork(), chain.chainwork());
    assert_eq!(replay.balance(&[2; 64]), chain.balance(&[2; 64]));
}

#[test]
fn future_blocks_can_be_reconsidered_and_equal_work_keeps_the_tip() {
    let network = Network::Regtest;
    let mut chain = Chain::new(network).unwrap();
    let mut headers = HeaderChain::new(network).unwrap();
    let genesis = chain.tip().clone();
    let timestamp = genesis.time + 121;
    let parent = genesis.id();
    let mut first = chain
        .template(&parent, timestamp, 1, [10; 64], vec![])
        .unwrap();
    let mut second = chain
        .template(&parent, timestamp, 2, [20; 64], vec![])
        .unwrap();
    mine(&mut first);
    mine(&mut second);
    assert_ne!(first.header.id(), second.header.id());

    assert_eq!(
        chain.accept(first.clone(), genesis.time),
        Err("future-block")
    );
    assert_eq!(
        headers.accept(first.header.clone(), genesis.time),
        Err("future-block")
    );
    assert_eq!(chain.tip(), &genesis);
    assert_eq!(headers.tip(), &genesis);
    assert!(!chain.knows(&first.header.id()).unwrap());
    assert!(!headers.contains(&first.header.id()));

    let clock = genesis.time + 1;
    assert!(chain.accept(first.clone(), clock).unwrap());
    assert!(headers.accept(first.header.clone(), clock).unwrap());
    assert!(!chain.accept(second.clone(), clock).unwrap());
    assert!(!headers.accept(second.header, clock).unwrap());
    assert_eq!(chain.tip(), &first.header);
    assert_eq!(headers.tip(), &first.header);
    assert_eq!(chain.chainwork().to_string(), "4");
    assert_eq!(chain.balance(&[10; 64]).unwrap(), (0, 5_000_000_000));
    assert_eq!(chain.balance(&[20; 64]).unwrap(), (0, 0));
}

#[test]
fn mining_checks_bounds_and_cancellation() {
    let cancelled = AtomicBool::new(true);
    let mut header = Block::genesis(Network::Regtest).header;
    header.target = [255; 64];
    header.nonce = u64::MAX;
    assert_eq!(
        pow::mine(&header, u64::MAX, 1, 0, &cancelled),
        Err("mining-memory-budget")
    );
    assert_eq!(
        pow::mine(&header, u64::MAX, 1, pow::MEMORY_KIB, &cancelled),
        Ok(None)
    );
    assert_eq!(
        pow::mine(&header, u64::MAX, 1, pow::MEMORY_KIB, &RUNNING)
            .unwrap()
            .unwrap()
            .nonce,
        u64::MAX
    );
}

#[test]
fn foreign_archive_is_left_unchanged() {
    let temp = Temporary::new();
    let path = temp.0.join("chain.redb");
    {
        let db = redb::Database::create(&path).unwrap();
        let write = db.begin_write().unwrap();
        write
            .open_table(redb::TableDefinition::<u8, u8>::new("other_chain"))
            .unwrap()
            .insert(1, 2)
            .unwrap();
        write.commit().unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    assert!(
        Store::open(
            Network::Regtest,
            &path,
            Block::genesis(Network::Regtest).header.time
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn recovery_rejects_existing_destinations_before_opening_the_source() {
    let temp = Temporary::new();
    let source = temp.0.join("chain.redb");
    let destination = temp.0.join("recovered.redb");
    let clock = Block::genesis(Network::Regtest).header.time;
    std::fs::write(&destination, b"an existing archive placeholder").unwrap();

    let error = Store::recover(Network::Regtest, &source, &destination, clock).unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        std::fs::read(&destination).unwrap(),
        b"an existing archive placeholder"
    );
    assert!(!source.exists());
}

#[test]
fn recovery_refuses_a_live_archive_and_replays_the_stopped_copy() {
    let temp = Temporary::new();
    let source = temp.0.join("chain.redb");
    let destination = temp.0.join("recovered.redb");
    let network = Network::Regtest;
    let clock = Block::genesis(network).header.time;
    let writer = Store::create(network, &source).unwrap();
    let tip = writer.tip_id();
    assert!(Store::recover(network, &source, &destination, clock).is_err());
    assert!(!destination.exists());

    drop(writer);
    let original = std::fs::read(&source).unwrap();
    assert_eq!(
        Store::recover(network, &source, &destination, clock).unwrap(),
        tip
    );
    assert_eq!(std::fs::read(&source).unwrap(), original);
    let recovered = Store::open(network, &destination, clock).unwrap();
    assert_eq!(recovered.tip_id(), tip);
    recovered.verify(clock).unwrap();
}

#[test]
fn archive_interrupt_worker() {
    let Some(root) = std::env::var_os("CAIRN_TEST_ARCHIVE_INTERRUPT") else {
        return;
    };
    let root = PathBuf::from(root);
    let source = root.join("chain.redb");
    let block_path = root.join("staged-block.bin");
    let wait_for_parent = || {
        println!("CAIRN_ARCHIVE_WRITE_READY");
        let _ = std::io::stdin().read(&mut [0]);
    };
    if block_path.exists() {
        let block = Block::decode(&std::fs::read(block_path).unwrap()).unwrap();
        let clock = block.header.time;
        let mut store = Store::open(Network::Regtest, &source, clock).unwrap();
        assert!(store.accept(block, clock).unwrap());
        wait_for_parent();
        drop(store);
    } else {
        let db = redb::Database::open(&source).unwrap();
        let mut write = db.begin_write().unwrap();
        write.set_durability(redb::Durability::Immediate).unwrap();
        let blocks = redb::TableDefinition::<u64, &[u8]>::new("cairn_blocks");
        let ids = redb::TableDefinition::<cairn::Digest, u64>::new("cairn_block_ids");
        let raw = write
            .open_table(blocks)
            .unwrap()
            .remove(0)
            .unwrap()
            .unwrap()
            .value()
            .to_vec();
        let id = Block::decode(&raw).unwrap().header.id();
        assert!(write.open_table(ids).unwrap().remove(id).unwrap().is_some());
        wait_for_parent();
        write.abort().unwrap();
    }
}

#[test]
fn archive_recovers_only_committed_writes_after_process_exit() {
    let network = Network::Regtest;
    let reward = [7; 64];
    let subsidy = 5_000_000_000;
    for committed in [false, true] {
        let temp = Temporary::new();
        let source = temp.0.join("chain.redb");
        let destination = temp.0.join("recovered.redb");
        let mut store = Store::create(network, &source).unwrap();
        let time = store.chain().tip().time + 10;
        let mut first = store
            .chain()
            .template(&store.tip_id(), time, 1, reward, vec![])
            .unwrap();
        mine(&mut first);
        let first_id = first.header.id();
        assert!(store.accept(first, time).unwrap());
        let clock = time + 10;
        let expected = if committed {
            let mut second = store
                .chain()
                .template(&first_id, clock, 2, reward, vec![])
                .unwrap();
            mine(&mut second);
            std::fs::write(temp.0.join("staged-block.bin"), second.encode()).unwrap();
            second.header.id()
        } else {
            first_id
        };
        drop(store);

        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "archive_interrupt_worker", "--nocapture"])
            .env("CAIRN_TEST_ARCHIVE_INTERRUPT", &temp.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (ready, signal) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if line.contains("CAIRN_ARCHIVE_WRITE_READY") {
                    let _ = ready.send(());
                }
            }
        });
        let observed = signal.recv_timeout(Duration::from_secs(30));
        let killed = child.kill();
        let exit = child.wait().unwrap();
        reader.join().unwrap();
        observed.unwrap();
        killed.unwrap();
        assert!(!exit.success());

        let bytes = std::fs::read(&source).unwrap();
        assert_eq!(
            Store::recover(network, &source, &destination, clock).unwrap(),
            expected
        );
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        let recovered = Store::open(network, &destination, clock).unwrap();
        assert_eq!(recovered.tip_id(), expected);
        assert_eq!(
            recovered.chain().balance(&reward).unwrap(),
            (0, subsidy * if committed { 2 } else { 1 })
        );
        recovered.verify(clock).unwrap();
    }
}
