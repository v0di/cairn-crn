use cairn_rust::{
    codec::{Block, Header},
    consensus::{Network, asert, block_id, scan, verify_signature, work},
    ledger::Ledger,
};
use num_bigint::BigUint;

#[test]
fn published_genesis_commitments_and_canonical_bytes() {
    for (name, id) in [
        (
            "mainnet",
            "000029f94f31c35473f1723653db942e80a7e3d3014d24057bd9d7cecd568892",
        ),
        (
            "testnet",
            "0073ff32d0e75056f37c574a3d096e05726003ff069c383a1a97a6510495d072",
        ),
        (
            "regtest",
            "0351f11ba90440e4089662147f5e62a4a2d86d6297a1a1deb748809add9a941b",
        ),
    ] {
        let net = Network::named(name).unwrap();
        let genesis = net.genesis();
        assert_eq!(hex::encode(block_id(&genesis)), id);
        assert_eq!(Header::decode(&genesis.encode()).unwrap(), genesis);
        let mut bytes = genesis.encode().to_vec();
        bytes.extend([0, 0]);
        let mut ledger = Ledger::new(net).unwrap();
        assert_eq!(
            ledger.add(&bytes, u64::MAX).unwrap(),
            (block_id(&genesis), false)
        );
        for i in 0..bytes.len() {
            assert!(Block::decode(&bytes[..i]).is_err());
        }
        bytes.push(0);
        assert!(matches!(Block::decode(&bytes), Err("trailing")));
    }
}

#[test]
fn genesis_mining_and_bounded_nonce_preimages() {
    let net = Network::named("regtest").unwrap();
    let mut header = net.genesis();
    let nonce = header.nonce;
    header.nonce = 0;
    assert!(scan(&header, nonce as u32).unwrap().solution.is_none());
    assert_eq!(
        scan(&header, nonce as u32 + 1).unwrap().solution,
        Some((nonce, block_id(&net.genesis())))
    );
    header.nonce = u64::MAX;
    header.target = [0; 32];
    header.target[31] = 1;
    assert!(scan(&header, 1).unwrap().exhausted_nonce);
    assert!(matches!(scan(&header, 5_000_001), Err("hash-budget")));
    for previous_network in 3..=5 {
        header.network = previous_network;
        assert!(matches!(scan(&header, 1), Err("block-identity")));
    }
}

#[test]
fn network_start_and_maximum_targets_imply_distinct_hash_budgets() {
    for (name, initial, easiest) in [
        ("mainnet", 65_536u64, 4_096u64),
        ("testnet", 256, 16),
        ("regtest", 16, 2),
    ] {
        let net = Network::named(name).unwrap();
        assert_eq!(
            work(&asert(net, 0, net.genesis().time)).unwrap(),
            BigUint::from(initial)
        );
        assert_eq!(
            work(&asert(net, 1, u64::MAX)).unwrap(),
            BigUint::from(easiest)
        );
    }
}

#[test]
fn new_chains_follow_the_five_minute_asert_schedule() {
    for (name, id, port) in [("mainnet", 6, 49_371), ("testnet", 7, 59_371)] {
        let net = Network::named(name).unwrap();
        let genesis = net.genesis();
        let scheduled = genesis.time + 300 * 600;
        assert_eq!(net.id, id);
        assert_eq!(net.port(), port);
        assert_eq!(asert(net, 600, scheduled), genesis.target);
        assert!(asert(net, 600, genesis.time + 120 * 600) < genesis.target);
        let work_at_schedule = work(&genesis.target).unwrap();
        let work_when_ahead = work(&asert(net, 600, scheduled - 172_800)).unwrap();
        assert_eq!(work_when_ahead, &work_at_schedule * 2u8);
        let mut template = genesis.clone();
        template.nonce = 0;
        assert!(
            scan(&template, genesis.nonce as u32)
                .unwrap()
                .solution
                .is_none()
        );
        assert_eq!(
            scan(&template, genesis.nonce as u32 + 1).unwrap().solution,
            Some((genesis.nonce, block_id(&genesis)))
        );
    }
}

#[test]
fn target_boundaries() {
    let net = Network::named("mainnet").unwrap();
    let genesis = net.genesis();
    assert_eq!(asert(net, 0, genesis.time), genesis.target);
    assert_eq!(hex::encode(asert(net, u32::MAX, 0)), format!("{:064x}", 1));
    assert_eq!(work(&genesis.target).unwrap().to_string(), "65536");
}

#[test]
fn rfc8032_vector_one_and_noncanonical_scalar() {
    let pubkey: [u8; 32] =
        hex::decode("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
            .unwrap()
            .try_into()
            .unwrap();
    let mut proof: [u8; 64] = hex::decode(concat!(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
        "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    ))
    .unwrap()
    .try_into()
    .unwrap();
    assert!(verify_signature(&pubkey, b"", &proof));
    assert!(!verify_signature(&pubkey, b"altered", &proof));
    proof[32..].fill(0xff);
    assert!(!verify_signature(&pubkey, b"", &proof));
}
