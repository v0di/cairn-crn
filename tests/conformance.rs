use cairn::Network;
use cairn::{
    MAX_MONEY, crypto,
    ledger::{Block, subsidy, target_for},
    pow::{self, Header, Verifier},
    transaction::Transaction,
    wallet::Recovery,
};
use ml_dsa::{
    EncodedSignature, EncodedVerifyingKey, Keypair, MlDsa87, Signature, SigningKey, VerifyingKey,
};
use num_bigint::BigUint;
use zeroize::Zeroizing;

#[test]
fn rfc9106_argon2d_and_argon2id() {
    use argon2::{Algorithm, Argon2, AssociatedData, Block, ParamsBuilder, Version};
    let mut config = ParamsBuilder::new();
    config.m_cost(32).t_cost(3).p_cost(4).output_len(32);
    config.data(AssociatedData::new(&[4; 12]).unwrap());
    let params = config.build().unwrap();
    for (kind, expected) in [
        (
            Algorithm::Argon2d,
            "512b391b6f1162975371d30919734294f868e3be3984f3c1a13a4db9fabe4acb",
        ),
        (
            Algorithm::Argon2id,
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659",
        ),
    ] {
        let mut tag = [0; 32];
        let mut memory = vec![Block::default(); params.block_count()];
        Argon2::new_with_secret(&[3; 8], kind, Version::V0x13, params.clone())
            .unwrap()
            .hash_password_into_with_memory(&[1; 32], &[2; 16], &mut tag, &mut memory)
            .unwrap();
        assert_eq!(hex::encode(tag), expected);
    }
}

#[test]
fn ten_thousand_os_generated_keys_have_distinct_addresses() {
    let mut owners = std::collections::HashSet::new();
    for _ in 0..10_000 {
        let key = Recovery::generate(Network::Regtest)
            .unwrap()
            .spending_key(0)
            .unwrap();
        assert!(owners.insert(crypto::owner(Network::Regtest, &key.public_key())));
    }
}

#[test]
fn nist_acvp_keygen_and_signature_verification() {
    let mut key_cases = 0;
    for row in include_str!("vectors/mldsa87-keygen.txt").lines() {
        let fields: Vec<_> = row.split('|').collect();
        let [id, seed, expected] = fields[..] else {
            panic!("bad key vector");
        };
        let seed: [u8; 32] = hex::decode(seed).unwrap().try_into().unwrap();
        let key = SigningKey::<MlDsa87>::from_seed(&seed.into());
        assert_eq!(
            key.verifying_key().encode().as_slice(),
            hex::decode(expected).unwrap(),
            "ACVP key {id}"
        );
        key_cases += 1;
    }
    assert_eq!(key_cases, 25);
    let mut verified = 0;
    let mut rejected = 0;
    for row in include_str!("vectors/mldsa87-verify.txt").lines() {
        let fields: Vec<_> = row.split('|').collect();
        let [id, public, message, context, sig, expected] = fields[..] else {
            panic!("bad signature vector");
        };
        let public: [u8; 2592] = hex::decode(public).unwrap().try_into().unwrap();
        let signature: [u8; 4627] = hex::decode(sig).unwrap().try_into().unwrap();
        let key = VerifyingKey::<MlDsa87>::decode(&EncodedVerifyingKey::<MlDsa87>::from(public));
        let valid = Signature::decode(&EncodedSignature::<MlDsa87>::from(signature)).is_some_and(
            |signature| {
                key.verify_with_context(
                    &hex::decode(message).unwrap(),
                    &hex::decode(context).unwrap(),
                    &signature,
                )
            },
        );
        assert_eq!(
            valid,
            expected.parse::<bool>().unwrap(),
            "ACVP signature {id}"
        );
        if valid {
            verified += 1;
        } else {
            rejected += 1;
        }
    }
    assert_eq!(verified + rejected, 15);
    assert!(verified > 0 && rejected > 0);
}

#[test]
fn independent_genesis_matches_and_checks_actual_proof() {
    let block = Block::genesis(Network::Regtest);
    let mut verifier = Verifier::new().unwrap();
    let expected: Vec<_> = include_str!("vectors/genesis.txt").lines().collect();
    assert_eq!(hex::encode(block.header.encode()), expected[0]);
    assert_eq!(hex::encode(block.header.challenge()), expected[1]);
    assert_eq!(hex::encode(block.header.salt()), expected[2]);
    assert_eq!(
        hex::encode(verifier.tag(&block.header).unwrap()),
        expected[3]
    );
    assert_eq!(hex::encode(block.header.id()), expected[4]);
    verifier.verify(&block.header).unwrap();
    let mut earlier = block.header;
    earlier.nonce = 0;
    assert_eq!(verifier.verify(&earlier), Err("proof-of-work"));
}

#[test]
fn mainnet_and_testnet_genesis_match_independent_vectors() {
    let mut verifier = Verifier::new().unwrap();
    for (network, vector, work, period) in [
        (
            Network::Mainnet,
            include_str!("vectors/genesis-mainnet.txt"),
            2048u32,
            300,
        ),
        (
            Network::Testnet,
            include_str!("vectors/genesis-testnet.txt"),
            128u32,
            300,
        ),
    ] {
        let header = Block::genesis(network).header;
        let lines: Vec<_> = vector.lines().collect();
        assert_eq!(hex::encode(header.encode()), lines[0]);
        assert_eq!(hex::encode(header.challenge()), lines[1]);
        assert_eq!(hex::encode(header.salt()), lines[2]);
        assert_eq!(hex::encode(verifier.tag(&header).unwrap()), lines[3]);
        assert_eq!(hex::encode(header.id()), lines[4]);
        verifier.verify(&header).unwrap();
        assert_eq!(pow::work(&header.target).unwrap(), BigUint::from(work));
        assert_eq!(network.block_seconds(), period);
    }
}

#[test]
fn digests_addresses_and_invitations_distinguish_networks() {
    use cairn::node::{Peer, invitation, parse_invitation};
    let mut seen = std::collections::BTreeSet::new();
    for network in [Network::Mainnet, Network::Testnet, Network::Regtest] {
        let seed = Recovery::restore(network, Zeroizing::new([88; 32]));
        let key = seed.spending_key(0).unwrap().public_key();
        let owner = crypto::owner(network, &key);
        assert!(seen.insert(owner));
        let address = crypto::address(network, &owner);
        assert_eq!(crypto::decode_address(network, &address), Ok(owner));
        let peer = Peer {
            network,
            endpoint: "127.0.0.1:1234".parse().unwrap(),
            id: owner,
        };
        let text = invitation(peer);
        assert_eq!(parse_invitation(&text).unwrap(), peer);
        assert!(parse_invitation(&text.replace(":1234", ":4321")).is_err());
        for other in [Network::Mainnet, Network::Testnet, Network::Regtest]
            .into_iter()
            .filter(|item| *item != network)
        {
            assert!(crypto::decode_address(other, &address).is_err());
        }
    }
}

#[test]
fn work_difficulty_and_issuance_bounds() {
    let one = BigUint::from(1u8);
    let mut minimum = [0; 64];
    minimum[63] = 1;
    assert_eq!(pow::work(&minimum).unwrap(), &one << 511usize);
    assert_eq!(pow::work(&[255; 64]).unwrap(), one);
    assert!(pow::work(&[0; 64]).is_err());
    let genesis = Block::genesis(Network::Regtest).header;
    assert_eq!(pow::work(&genesis.target).unwrap(), BigUint::from(2u8));
    let mut doubled = [255; 64];
    doubled[63] = 254;
    assert_eq!(target_for(Network::Regtest, 0, genesis.time + 60), doubled);
    assert_eq!(target_for(Network::Regtest, u32::MAX, 0), minimum);
    assert_eq!(target_for(Network::Regtest, 0, u64::MAX), [255; 64]);
    let mut observed_supply = 0u128;
    let mut prior = u64::MAX;
    for height in 1..=12_640_737 {
        let reward = subsidy(height);
        assert!(reward <= prior);
        observed_supply += u128::from(reward);
        prior = reward;
    }
    assert_eq!(observed_supply, 37_000_000u128 * 100_000_000);
    assert_eq!(observed_supply, u128::from(MAX_MONEY));
    assert_eq!(subsidy(0), 0);
    assert_eq!(subsidy(1), 5_000_000_000);
    assert_eq!(subsidy(370_000), 5_000_000_000);
    assert_eq!(subsidy(370_001), 2_500_000_000);
    assert_eq!(subsidy(12_640_736), 1);
    assert_eq!(subsidy(12_640_737), 0);
    assert_eq!(subsidy(u32::MAX), 0);
}

#[test]
fn asert_fractional_rounding_matches_independent_vectors() {
    for vector in include_str!("vectors/asert.txt").lines() {
        let fields: Vec<_> = vector.split_ascii_whitespace().collect();
        let [network, height, time, target, work] = fields.as_slice() else {
            panic!("invalid ASERT fixture: {vector}");
        };
        let observed = target_for(
            Network::named(network).unwrap(),
            height.parse().unwrap(),
            time.parse().unwrap(),
        );
        assert_eq!(hex::encode(observed), *target, "{vector}");
        assert_eq!(pow::work(&observed).unwrap().to_string(), *work, "{vector}");
    }
}

#[test]
fn subsidy_rounding_transitions_match_independent_epoch_budgets() {
    const CAP: u128 = 37_000_000 * 100_000_000;
    const BLOCKS: u128 = 370_000;
    let mut remaining = CAP;
    let mut height = 1u32;
    for _ in 0..33 {
        let next = remaining / 2;
        let budget = remaining - next;
        let low = u64::try_from(budget / BLOCKS).unwrap();
        let remainder = u32::try_from(budget % BLOCKS).unwrap();
        if remainder > 0 {
            assert_eq!(subsidy(height), low + 1);
            assert_eq!(subsidy(height + remainder - 1), low + 1);
        }
        assert_eq!(subsidy(height + remainder), low);
        assert_eq!(subsidy(height + u32::try_from(BLOCKS).unwrap() - 1), low);
        height += u32::try_from(BLOCKS).unwrap();
        remaining = next;
    }
    let tail = u32::try_from(remaining).unwrap();
    assert_eq!(subsidy(height), 1);
    assert_eq!(subsidy(height + tail - 1), 1);
    assert_eq!(subsidy(height + tail), 0);
}

#[test]
fn wallets_enforce_format_password_and_address() {
    let password = "Cairn test — café".as_bytes();
    let recovery = Recovery::generate(Network::Regtest).unwrap();
    let envelope = recovery.seal(password).unwrap();
    let backup = recovery.seal(password).unwrap();
    assert_ne!(envelope, backup);
    let restored = Recovery::open(Network::Regtest, &envelope, password).unwrap();
    for index in [0, 1, u32::MAX] {
        assert_eq!(
            restored.spending_key(index).unwrap().public_key(),
            recovery.spending_key(index).unwrap().public_key()
        );
    }
    assert_ne!(
        restored.spending_key(0).unwrap().public_key(),
        restored.spending_key(1).unwrap().public_key()
    );
    let entropy = restored.backup_entropy();
    let recovered = Recovery::restore(Network::Regtest, entropy);
    let owner = crypto::owner(
        Network::Regtest,
        &recovered.spending_key(0).unwrap().public_key(),
    );
    let address = crypto::address(Network::Regtest, &owner);
    assert_eq!(
        crypto::decode_address(Network::Regtest, &address),
        Ok(owner)
    );
    for invalid in [
        address.to_uppercase(),
        format!(" {address}"),
        format!("{}x", &address[..141]),
        format!("t{address}"),
    ] {
        assert!(crypto::decode_address(Network::Regtest, &invalid).is_err());
    }
    assert_eq!(
        Recovery::open(
            Network::Regtest,
            &envelope,
            "Cairn test — cafe\u{301}".as_bytes()
        )
        .err(),
        Some("wallet-authentication")
    );
    assert_eq!(
        Recovery::open(Network::Regtest, &envelope, &[]).err(),
        Some("wallet-password-length")
    );
    assert_eq!(
        Recovery::open(Network::Regtest, &envelope, &[b'a'; 1025]).err(),
        Some("wallet-password-length")
    );
    assert!(Recovery::open(Network::Regtest, &envelope[..104], password).is_err());
    for index in [0, 8, 10, 14, 15, 16, 17, 21, 25, 29, 45, 57, 104] {
        let mut tampered = envelope;
        tampered[index] ^= 1;
        assert!(
            Recovery::open(Network::Regtest, &tampered, password).is_err(),
            "changed byte {index}"
        );
    }
    assert!(
        Recovery::restore(Network::Regtest, Zeroizing::new([0x24; 32]))
            .spending_key(0)
            .is_ok()
    );
}

#[test]
fn deterministic_parser_inputs_never_relax_canonicality() {
    let mut seed = 0x14_37_a9_c3u32;
    for _ in 0..10_000 {
        let mut input = vec![0; seed as usize % 768];
        for byte in &mut input {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *byte = seed as u8;
        }
        if let Ok(header) = Header::decode(&input) {
            assert_eq!(header.encode().as_slice(), input);
        }
        if let Ok(block) = Block::decode(&input) {
            assert_eq!(block.encode(), input);
        }
        if let Ok(transaction) = Transaction::decode(&input) {
            assert_eq!(transaction.encode(), input);
        }
        seed = seed.wrapping_add(1);
    }
}
