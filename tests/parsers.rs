use std::time::Instant;

use cairn::{
    Network,
    compact_filter::Filter,
    crypto,
    ledger::Block,
    node::{Peer, invitation, parse_invitation},
    pow::Header,
    release::{Manifest, Platform},
    transaction::{Body, Output, Transaction},
};

struct Sequence(u64);

impl Sequence {
    fn next(&mut self) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 as u32) as usize
    }
}

fn campaign(seed: Vec<u8>, mut check: impl FnMut(&[u8])) {
    let mut sequence = Sequence(0xa3e8_70b1_4693_2c5d);
    check(&seed);
    for length in 0..seed.len() {
        check(&seed[..length]);
    }
    for index in 0..4096 {
        let mut input = seed.clone();
        match index % 4 {
            0 => {
                let offset = sequence.next() % input.len();
                input[offset] ^= 1 << (sequence.next() % 8);
            }
            1 => {
                input.push(sequence.next() as u8);
                input.push(sequence.next() as u8);
            }
            2 => {
                let length = sequence.next() % 1024;
                input.resize(length, 0);
                for byte in &mut input {
                    *byte = sequence.next() as u8;
                }
            }
            _ => {
                let offset = sequence.next() % input.len();
                input[offset..].fill(255);
            }
        }
        check(&input);
    }
}

#[test]
fn structured_and_arbitrary_inputs_preserve_canonical_roundtrips() {
    let start = Instant::now();
    let network = Network::Regtest;
    let genesis = Block::genesis(network);
    let tx = Transaction::authorize(
        Body {
            network,
            height: 1,
            extra: 0,
            inputs: vec![],
            outputs: vec![Output {
                amount: 1,
                owner: [7; 64],
            }],
        },
        &[],
    )
    .unwrap();
    let manifest = Manifest {
        root_version: 1,
        sequence: 1,
        issued: 1,
        expires: 2,
        platform: Platform::LinuxX86_64,
        version: "0.9.0".into(),
        filename: "cairn".into(),
        length: 123,
        digest: [0; 64],
    };
    let invitation_text = invitation(Peer {
        network,
        endpoint: "127.0.0.1:39701".parse().unwrap(),
        id: [4; 64],
    });
    let filter_block = Block::assemble(genesis.header.clone(), vec![tx.clone()]).unwrap();
    let filter = Filter::for_block(&filter_block).unwrap();
    assert!(filter.matches_owner(&filter_block.header.id(), &[7; 64]));
    campaign(filter.encode(), |input| {
        if let Ok(decoded) = Filter::decode(input) {
            assert_eq!(decoded.encode(), input);
        }
    });
    campaign(genesis.encode(), |input| {
        if let Ok(decoded) = Block::decode(input) {
            assert_eq!(decoded.encode(), input);
        }
    });
    campaign(genesis.header.encode().to_vec(), |input| {
        if let Ok(decoded) = Header::decode(input) {
            assert_eq!(decoded.encode(), input);
        }
    });
    campaign(tx.encode(), |input| {
        if let Ok(decoded) = Transaction::decode(input) {
            assert_eq!(decoded.encode(), input);
        }
    });
    campaign(manifest.encode().unwrap(), |input| {
        if let Ok(decoded) = Manifest::decode(input) {
            assert_eq!(decoded.encode().unwrap(), input);
        }
    });
    campaign(invitation_text.into_bytes(), |input| {
        if let Ok(text) = std::str::from_utf8(input)
            && let Ok(peer) = parse_invitation(text)
        {
            assert_eq!(invitation(peer), text);
        }
    });
    campaign(crypto::address(network, &[9; 64]).into_bytes(), |input| {
        if let Ok(text) = std::str::from_utf8(input)
            && let Ok(owner) = crypto::decode_address(network, text)
        {
            assert_eq!(crypto::address(network, &owner), text);
        }
    });
    let oversized = vec![0; cairn::transaction::MAX_BYTES + 1];
    assert!(Block::decode(&oversized).is_err());
    assert!(Transaction::decode(&oversized).is_err());
    assert!(Manifest::decode(&oversized).is_err());
    assert!(Filter::decode(&oversized).is_err());
    eprintln!(
        "28672 deterministic mutations, all seed truncations and four oversized checks in {:.3}s",
        start.elapsed().as_secs_f64()
    );
}
