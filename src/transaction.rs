use std::collections::BTreeSet;

use crate::{
    Digest, MAX_MONEY, Network, Reader, Result,
    crypto::{self, PublicKey, SignatureBytes, SpendingKey},
    require,
};

pub const MAX_BYTES: usize = 2_097_152;
pub const MAX_ITEMS: usize = 256;
pub const MAX_OUTPUTS: usize = 128;
pub(crate) const MAX_BODY_BYTES: usize = 23 + MAX_ITEMS * 68 + MAX_OUTPUTS * 72;

pub(crate) fn signed_len(inputs: usize, outputs: usize) -> usize {
    23 + (68 + 2592 + 4627) * inputs + 72 * outputs
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Outpoint {
    pub txid: Digest,
    pub index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    pub amount: u64,
    pub owner: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    pub network: Network,
    pub height: u32,
    pub extra: u64,
    pub inputs: Vec<Outpoint>,
    pub outputs: Vec<Output>,
}

impl Body {
    pub(crate) fn signed_len(&self) -> usize {
        signed_len(self.inputs.len(), self.outputs.len())
    }

    pub fn is_coinbase(&self) -> bool {
        self.inputs.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        require(
            self.inputs.len() <= MAX_ITEMS && (1..=MAX_OUTPUTS).contains(&self.outputs.len()),
            "transaction-count",
        )?;
        if self.is_coinbase() {
            require(self.height > 0 && self.outputs.len() == 1, "coinbase-shape")?;
        } else {
            require(self.height == 0 && self.extra == 0, "transaction-shape")?;
            require(
                self.inputs.iter().collect::<BTreeSet<_>>().len() == self.inputs.len(),
                "duplicate-input",
            )?;
            require(
                self.outputs.iter().all(|output| output.amount != 0),
                "zero-output",
            )?;
        }
        self.total_output().map(drop)
    }

    pub fn total_output(&self) -> Result<u64> {
        self.outputs
            .iter()
            .try_fold(0, |sum, output| add_amount(sum, output.amount))
    }

    pub(crate) fn id(&self) -> Digest {
        crypto::hash(2, &[&self.encode()])
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(23 + 68 * self.inputs.len() + 72 * self.outputs.len());
        bytes.extend_from_slice(&1u16.to_be_bytes());
        bytes.extend_from_slice(&self.network.id().to_be_bytes());
        bytes.push(u8::from(self.is_coinbase()));
        bytes.extend_from_slice(&self.height.to_be_bytes());
        bytes.extend_from_slice(&self.extra.to_be_bytes());
        bytes.extend_from_slice(&(self.inputs.len() as u16).to_be_bytes());
        for input in &self.inputs {
            bytes.extend_from_slice(&input.txid);
            bytes.extend_from_slice(&input.index.to_be_bytes());
        }
        bytes.extend_from_slice(&(self.outputs.len() as u16).to_be_bytes());
        for output in &self.outputs {
            bytes.extend_from_slice(&output.amount.to_be_bytes());
            bytes.extend_from_slice(&output.owner);
        }
        bytes
    }

    pub(crate) fn decode_canonical(raw: &[u8]) -> Result<Self> {
        require(raw.len() <= MAX_BODY_BYTES, "body-size")?;
        let mut bytes = Reader(raw);
        let body = Self::decode_prefix(&mut bytes)?;
        bytes.end()?;
        Ok(body)
    }

    fn decode_prefix(bytes: &mut Reader<'_>) -> Result<Self> {
        require(
            u16::from_be_bytes(bytes.fixed()?) == 1,
            "transaction-version",
        )?;
        let network = Network::from_id(u32::from_be_bytes(bytes.fixed()?))?;
        let [kind] = bytes.fixed()?;
        let height = u32::from_be_bytes(bytes.fixed()?);
        let extra = u64::from_be_bytes(bytes.fixed()?);
        let count = usize::from(u16::from_be_bytes(bytes.fixed()?));
        require(count <= MAX_ITEMS, "input-count")?;
        require(kind == u8::from(count == 0), "transaction-kind")?;
        let mut inputs = Vec::with_capacity(count);
        for _ in 0..count {
            inputs.push(Outpoint {
                txid: bytes.fixed()?,
                index: u32::from_be_bytes(bytes.fixed()?),
            });
        }
        let count = usize::from(u16::from_be_bytes(bytes.fixed()?));
        require((1..=MAX_OUTPUTS).contains(&count), "output-count")?;
        let mut outputs = Vec::with_capacity(count);
        for _ in 0..count {
            outputs.push(Output {
                amount: u64::from_be_bytes(bytes.fixed()?),
                owner: bytes.fixed()?,
            });
        }
        let body = Self {
            network,
            height,
            extra,
            inputs,
            outputs,
        };
        body.validate()?;
        Ok(body)
    }
}

#[derive(Clone)]
struct Witness {
    key: PublicKey,
    signature: SignatureBytes,
}

#[derive(Clone)]
pub struct Transaction {
    body: Body,
    witnesses: Vec<Witness>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Sender {
    Address(Digest),
    Multiple,
    Reward,
}

impl Transaction {
    // Call only for validated transactions or after verifying the witnesses.
    pub(crate) fn sender(&self) -> Sender {
        let mut owners = self
            .witnesses
            .iter()
            .map(|w| crypto::owner(self.body.network, &w.key));
        let Some(first) = owners.next() else {
            return Sender::Reward;
        };
        if owners.all(|owner| owner == first) {
            Sender::Address(first)
        } else {
            Sender::Multiple
        }
    }

    pub fn authorize(body: Body, keys: &[&SpendingKey]) -> Result<Self> {
        body.validate()?;
        require(keys.len() == body.inputs.len(), "witness-count")?;
        let mut message = body.encode();
        let length = message.len();
        message.extend_from_slice(&[0; 4]);
        let mut witnesses = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            message[length..].copy_from_slice(&(index as u32).to_be_bytes());
            witnesses.push(Witness {
                key: key.public_key(),
                signature: key.sign(&message)?,
            });
        }
        Ok(Self { body, witnesses })
    }

    pub fn body(&self) -> &Body {
        &self.body
    }

    pub fn id(&self) -> Digest {
        self.body.id()
    }

    pub fn witness_id(&self) -> Digest {
        crypto::hash(3, &[&self.encode()])
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = self.body.encode();
        bytes.reserve_exact(self.witnesses.len() * (2592 + 4627));
        for witness in &self.witnesses {
            bytes.extend_from_slice(&witness.key);
            bytes.extend_from_slice(&witness.signature);
        }
        bytes
    }

    pub(crate) fn encoded_len(&self) -> usize {
        self.body.signed_len()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= MAX_BYTES, "transaction-size")?;
        let mut bytes = Reader(bytes);
        let body = Body::decode_prefix(&mut bytes)?;
        require(
            bytes.0.len() == body.inputs.len() * (2592 + 4627),
            "witness-length",
        )?;
        let mut witnesses = Vec::with_capacity(body.inputs.len());
        for _ in &body.inputs {
            witnesses.push(Witness {
                key: bytes.fixed()?,
                signature: bytes.fixed()?,
            });
        }
        bytes.end()?;
        Ok(Self { body, witnesses })
    }

    pub(crate) fn verify(&self, owners: &[Digest]) -> Result<()> {
        require(owners.len() == self.witnesses.len(), "witness-count")?;
        let mut message = self.body.encode();
        let length = message.len();
        message.extend_from_slice(&[0; 4]);
        for (index, (owner, witness)) in owners.iter().zip(&self.witnesses).enumerate() {
            message[length..].copy_from_slice(&(index as u32).to_be_bytes());
            self.verify_witness(owner, witness, &message)?;
        }
        Ok(())
    }

    /// A header-only miner can check the signatures against the supplied keys.
    /// Only a full node can also bind those keys to the unspent inputs.
    pub(crate) fn verify_template_signatures(&self) -> Result<()> {
        let owners: Vec<_> = self
            .witnesses
            .iter()
            .map(|witness| crypto::owner(self.body.network, &witness.key))
            .collect();
        self.verify(&owners)
    }

    pub(crate) fn verify_input(&self, index: usize, owner: &Digest) -> Result<()> {
        let witness = self.witnesses.get(index).ok_or("witness-count")?;
        let mut message = self.body.encode();
        message.extend_from_slice(&(index as u32).to_be_bytes());
        self.verify_witness(owner, witness, &message)
    }

    fn verify_witness(&self, owner: &Digest, witness: &Witness, message: &[u8]) -> Result<()> {
        require(
            *owner == crypto::owner(self.body.network, &witness.key),
            "wrong-owner",
        )?;
        require(
            crypto::verify(&witness.key, message, &witness.signature),
            "invalid-signature",
        )
    }
}

pub(crate) fn add_amount(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .filter(|sum| *sum <= MAX_MONEY)
        .ok_or("amount-range")
}

pub(crate) fn witness_root(transactions: &[Transaction]) -> Digest {
    fn tree(ids: &[Digest]) -> Digest {
        match ids {
            [] => crypto::hash(4, &[]),
            [id] => crypto::hash(5, &[id]),
            _ => {
                let (left, right) = ids.split_at(ids.len().next_power_of_two() / 2);
                crypto::hash(6, &[&tree(left), &tree(right)])
            }
        }
    }
    let ids: Vec<_> = transactions.iter().map(Transaction::witness_id).collect();
    crypto::hash(7, &[&(ids.len() as u32).to_be_bytes(), &tree(&ids)])
}

#[cfg(test)]
mod sender_tests {
    use super::*;
    #[test]
    fn capacity_boundaries_apply_to_transactions_blocks_and_templates() {
        use crate::{ledger::Block, template::MiningTemplate};
        let network = Network::Regtest;
        let key = SpendingKey::from_seed(&zeroize::Zeroizing::new([1; 32].into()));
        let owner = crypto::owner(network, &key.public_key());
        let mut body = Body {
            network,
            height: 0,
            extra: 0,
            inputs: (0..256)
                .map(|index| Outpoint {
                    txid: [7; 64],
                    index,
                })
                .collect(),
            outputs: vec![Output { owner, amount: 1 }; 128],
        };
        let tx = Transaction::authorize(body.clone(), &vec![&key; 256]).unwrap();
        assert_eq!(tx.encode().len(), 23 + 256 * 7287 + 128 * 72);
        Transaction::decode(&tx.encode())
            .unwrap()
            .verify(&[owner; 256])
            .unwrap();
        let mut header = Block::genesis(network).header;
        header.height = 1;
        header.nonce = 0;
        let reward = Transaction::authorize(
            Body {
                network,
                height: 1,
                extra: 0,
                inputs: vec![],
                outputs: vec![Output {
                    owner,
                    amount: crate::ledger::subsidy(1),
                }],
            },
            &[],
        )
        .unwrap();
        let block = Block::assemble(header.clone(), vec![reward.clone(), tx.clone()]).unwrap();
        assert!(block.encode().len() > 1_048_576);
        assert!(Block::decode(&block.encode()).is_ok());
        let template = MiningTemplate::from_block(block).unwrap();
        assert!(MiningTemplate::decode(&template.encode()).is_ok());
        body.inputs.push(Outpoint {
            txid: [8; 64],
            index: 0,
        });
        assert!(body.validate().is_err());
        body.inputs = vec![Outpoint {
            txid: [8; 64],
            index: 0,
        }];
        let other = Transaction::authorize(body.clone(), &[&key]).unwrap();
        assert_eq!(
            Block::assemble(header, vec![reward, tx, other]).err(),
            Some("block-signature-count")
        );
        body.outputs.push(Output { owner, amount: 1 });
        assert!(body.validate().is_err());
        assert_eq!(Block::decode(&vec![0; 2_097_153]).err(), Some("block-size"));
        assert!(Network::from_id(0x5051_0003).is_err());
        assert!(Network::from_id(0x5051_0001).is_err());
        assert!(Network::from_id(0x5051_0002).is_err());
    }
    #[test]
    fn one_address_across_multiple_inputs_and_distinct_signers() {
        let network = Network::Regtest;
        let key = |byte| SpendingKey::from_seed(&zeroize::Zeroizing::new([byte; 32].into()));
        let a = key(1);
        let b = key(2);
        let owner = crypto::owner(network, &a.public_key());
        let mut body = Body {
            network,
            height: 0,
            extra: 0,
            inputs: vec![
                Outpoint {
                    txid: [1; 64],
                    index: 0,
                },
                Outpoint {
                    txid: [2; 64],
                    index: 0,
                },
            ],
            outputs: vec![Output { amount: 1, owner }],
        };
        let transaction = Transaction::authorize(body.clone(), &[&a, &a]).unwrap();
        transaction.verify_template_signatures().unwrap();
        assert!(transaction.sender() == Sender::Address(owner));
        let other = Transaction::authorize(body.clone(), &[&a, &b]).unwrap();
        other.verify_template_signatures().unwrap();
        assert!(other.sender() == Sender::Multiple);
        body.height = 1;
        body.inputs.clear();
        assert!(Transaction::authorize(body, &[]).unwrap().sender() == Sender::Reward);
    }
}
