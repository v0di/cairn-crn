//! Reward-independent CPU work templates.

use crate::{
    Digest, MAX_MONEY, Reader, Result, crypto,
    ledger::{self, Block},
    pow::{HEADER_BYTES, Header},
    require,
    transaction::{Body, MAX_BYTES, Output, Transaction},
};

const VERSION: u8 = 1;
const MAX_TRANSACTIONS: usize = 128;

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

    /// Build independent subsidy-only work when transaction validity is unverified.
    pub fn subsidy_only(&self, reward: Digest, extra: u64) -> Result<Block> {
        let height = self.header.height;
        let coinbase = Transaction::authorize(
            Body {
                network: self.header.network,
                height,
                extra,
                inputs: Vec::new(),
                outputs: vec![Output {
                    owner: reward,
                    amount: ledger::subsidy(height),
                }],
            },
            &[],
        )?;
        Block::assemble(self.header.clone(), vec![coinbase])
    }
}
