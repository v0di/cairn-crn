use cairn_rust::{
    codec::encode_block,
    consensus::{MAX_MONEY, Network, block_id, subsidy},
    ledger::Ledger,
};

#[test]
fn the_wide_integer_oracle_accounts_for_every_grain_and_boundary() {
    const CAP: u128 = 37_000_000 * 100_000_000;
    const BLOCKS: u32 = 370_000;
    assert_eq!(u128::from(MAX_MONEY), CAP);
    assert_eq!(subsidy(0), 0);

    let mut remaining = CAP;
    let mut issued = 0u128;
    let mut height = 1u32;
    let mut previous = u64::MAX;
    let mut verify = |expected: u128| {
        let actual = subsidy(height);
        assert_eq!(u128::from(actual), expected, "height {height}");
        assert!(actual > 0 && actual <= previous, "height {height}");
        previous = actual;
        issued += u128::from(actual);
        assert!(issued <= CAP);
        height += 1;
    };

    loop {
        let next_remaining = remaining / 2;
        let budget = remaining - next_remaining;
        if budget <= u128::from(BLOCKS) {
            for _ in 0..remaining {
                verify(1);
            }
            break;
        }
        // Re-budget the remaining grains evenly at each successive payment.
        // The ceiling gives an extra grain only as long as one remains to allocate.
        let mut epoch_left = budget;
        for slots in (1..=BLOCKS).rev().map(u128::from) {
            let payment = epoch_left.div_ceil(slots);
            verify(payment);
            epoch_left -= payment;
        }
        assert_eq!(epoch_left, 0);
        remaining = next_remaining;
    }
    assert_eq!(issued, CAP);
    assert_eq!(height, 12_640_737);
    assert_eq!(subsidy(height), 0);
    assert_eq!(subsidy(u32::MAX), 0);
}

#[test]
fn published_reward_vectors_cover_rounding_and_the_tail() {
    for (height, reward) in [
        (0, 0),
        (1, 5_000_000_000),
        (370_000, 5_000_000_000),
        (370_001, 2_500_000_000),
        (11_840_000, 2),
        (11_840_001, 2),
        (11_900_736, 2),
        (11_900_737, 1),
        (12_210_000, 1),
        (12_210_001, 1),
        (12_640_736, 1),
        (12_640_737, 0),
        (u32::MAX, 0),
    ] {
        assert_eq!(subsidy(height), reward, "height {height}");
    }
}

#[test]
fn all_three_replacement_networks_reject_their_exact_legacy_genesis() {
    for (name, id, interval, old_id, old_nonce, old_hash) in [
        (
            "mainnet",
            6,
            300,
            4,
            50_672,
            "00003ee44d5647d42587e5dca56a6c2da51656c6d019b8c2b6047203c92d5cff",
        ),
        (
            "testnet",
            7,
            300,
            5,
            133,
            "00909da5c90a06a5e672d3caf90bcdffee6b26baf949fdeb25841e3d27389f5b",
        ),
        (
            "regtest",
            8,
            10,
            3,
            21,
            "09658fb01b4949f8a2c6e799689fc683efaebc3610691a4fd6d8d54648b47b95",
        ),
    ] {
        let net = Network::named(name).unwrap();
        let mut ledger = Ledger::new(net).unwrap();
        let mut old = net.genesis();
        old.network = old_id;
        old.nonce = old_nonce;
        assert_eq!(hex::encode(block_id(&old)), old_hash);
        assert!(matches!(
            ledger.add(&encode_block(&old, &[]).unwrap(), u64::MAX),
            Err("genesis-corrupt")
        ));
        assert_eq!(net.id, id);
        assert_eq!(net.block_interval_seconds(), interval);
    }
}
