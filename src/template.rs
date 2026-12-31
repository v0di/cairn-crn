//! Reward-independent CPU work templates.

use crate::{
    Digest, MAX_MONEY, Reader, Result, crypto,
    ledger::{self, Block},
    pow::{HEADER_BYTES, Header},
    require,
    transaction::{Body, MAX_BYTES, Output, Transaction, add_amount},
};

const VERSION: u8 = 1;
const MAX_TRANSACTIONS: usize = crate::transaction::MAX_ITEMS;

pub struct MiningTemplate {
    pub header: Header,
    pub advertised_fees: u64,
    transactions: Vec<Transaction>,
}

impl MiningTemplate {
    pub(crate) fn from_block(block: Block) -> Result<Self> {
        let mut header = block.header.clone();
        header.witness_root = [0; 64];
        let (reward, transactions) = block
            .transactions()
            .split_first()
            .ok_or("template-coinbase")?;
        let advertised_fees = reward
            .body()
            .total_output()?
            .checked_sub(ledger::subsidy(header.height))
            .ok_or("template-fees")?;
        Ok(Self {
            header,
            advertised_fees,
            transactions: transactions.to_vec(),
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![VERSION];
        bytes.extend_from_slice(&self.header.encode());
        bytes.extend_from_slice(&self.advertised_fees.to_be_bytes());
        bytes.extend_from_slice(&(self.transactions.len() as u16).to_be_bytes());
        for transaction in &self.transactions {
            bytes.extend_from_slice(&(transaction.encoded_len() as u32).to_be_bytes());
            bytes.extend_from_slice(&transaction.encode());
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        require(bytes.len() <= MAX_BYTES, "template-size")?;
        let mut input = Reader(bytes);
        require(input.fixed::<1>()? == [VERSION], "template-version")?;
        let header = Header::decode(input.take(HEADER_BYTES)?)?;
        require(
            header.height > 0 && header.nonce == 0 && header.witness_root == [0; 64],
            "template-header",
        )?;
        let advertised_fees = u64::from_be_bytes(input.fixed()?);
        require(
            advertised_fees <= MAX_MONEY - ledger::subsidy(header.height),
            "template-fees",
        )?;
        let count = u16::from_be_bytes(input.fixed()?) as usize;
        require(count <= MAX_TRANSACTIONS, "template-transaction-count")?;
        let mut transactions = Vec::with_capacity(count);
        let mut inputs = std::collections::BTreeSet::new();
        for _ in 0..count {
            let length = u32::from_be_bytes(input.fixed()?) as usize;
            let transaction = Transaction::decode(input.take(length)?)?;
            require(
                !transaction.body().is_coinbase() && transaction.body().network == header.network,
                "template-transaction",
            )?;
            require(
                transaction
                    .body()
                    .inputs
                    .iter()
                    .all(|point| inputs.insert(*point)),
                "template-conflicting-input",
            )?;
            require(inputs.len() <= MAX_TRANSACTIONS, "template-input-count")?;
            transactions.push(transaction);
        }
        input.end()?;
        require(count != 0 || advertised_fees == 0, "template-fees")?;
        Ok(Self {
            header,
            advertised_fees,
            transactions,
        })
    }

    pub fn id(&self) -> Digest {
        crypto::hash(27, &[&self.encode()])
    }

    pub fn transactions(&self) -> &[Transaction] {
        &self.transactions
    }

    /// Build the reward locally. The provider checks inputs and computes fees
    /// when constructing the template. Submission still requires full validation.
    pub(crate) fn candidate(self, reward: Digest, extra: u64) -> Result<Block> {
        for transaction in &self.transactions {
            transaction.verify_template_signatures()?;
        }
        let amount = add_amount(ledger::subsidy(self.header.height), self.advertised_fees)?;
        let coinbase = self.coinbase(reward, extra, amount)?;
        let mut transactions = self.transactions;
        transactions.insert(0, coinbase);
        Block::assemble(self.header, transactions)
    }

    /// Explicit empty-block construction for callers without a usable template.
    pub fn subsidy_only(&self, reward: Digest, extra: u64) -> Result<Block> {
        let coinbase = self.coinbase(reward, extra, ledger::subsidy(self.header.height))?;
        Block::assemble(self.header.clone(), vec![coinbase])
    }

    fn coinbase(&self, reward: Digest, extra: u64, amount: u64) -> Result<Transaction> {
        let height = self.header.height;
        Transaction::authorize(
            Body {
                network: self.header.network,
                height,
                extra,
                inputs: Vec::new(),
                outputs: vec![Output {
                    owner: reward,
                    amount,
                }],
            },
            &[],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Network, transaction::Outpoint, wallet::Recovery};

    #[test]
    fn candidate_rejects_corrupt_signatures_and_excessive_rewards() {
        let network = Network::Regtest;
        let key = Recovery::generate(network)
            .unwrap()
            .spending_key(0)
            .unwrap();
        let tx = Transaction::authorize(
            Body {
                network,
                height: 0,
                extra: 0,
                inputs: vec![Outpoint {
                    txid: [1; 64],
                    index: 0,
                }],
                outputs: vec![Output {
                    owner: [2; 64],
                    amount: 100,
                }],
            },
            &[&key],
        )
        .unwrap();
        let mut header = Block::genesis(network).header;
        header.height = 1;
        header.nonce = 0;
        header.witness_root = [0; 64];
        let template = MiningTemplate {
            header,
            advertised_fees: 10,
            transactions: vec![tx],
        };
        let mut bytes = template.encode();
        let candidate = MiningTemplate::decode(&bytes)
            .unwrap()
            .candidate([3; 64], 7)
            .unwrap();
        candidate.verify_commitment().unwrap();
        assert_eq!(
            candidate.transactions()[0].body().outputs[0].amount,
            5_000_000_010
        );
        assert_eq!(candidate.transactions()[0].body().outputs[0].owner, [3; 64]);
        assert_eq!(candidate.transactions()[0].body().extra, 7);
        assert_eq!(
            candidate.transactions()[1].witness_id(),
            template.transactions()[0].witness_id()
        );
        *bytes.last_mut().unwrap() ^= 1;
        let changed = MiningTemplate::decode(&bytes).unwrap();
        assert!(changed.candidate([3; 64], 7).is_err());
        let mut excessive = template;
        excessive.advertised_fees = MAX_MONEY;
        assert!(excessive.candidate([3; 64], 7).is_err());
    }
}
