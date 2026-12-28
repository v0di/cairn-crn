use std::collections::{BTreeMap, BTreeSet};

use crate::{
    Digest, Network,
    crypto::{self, SpendingKey},
    node::{AvailableCoin, Client, HISTORY_PAGE, Status},
    transaction::{self, Body, Output, Transaction},
    transport::Result,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Review {
    pub network: Network,
    pub sender: Digest,
    pub recipient: Digest,
    pub amount: u64,
    pub fee: u64,
    pub total: u64,
    pub input_count: usize,
}

pub struct Draft {
    review: Review,
    endpoint: Digest,
    snapshot: Status,
    coins: Vec<AvailableCoin>,
    body: Body,
}

#[derive(Clone, Copy)]
pub enum Price {
    Fee(u64),
    Rate(u64),
}

impl Draft {
    pub fn prepare(
        client: &mut Client,
        sender: Digest,
        recipient: Digest,
        amount: u64,
        fee: u64,
    ) -> Result<Self> {
        Self::prepare_priced(client, sender, recipient, Some(amount), Price::Fee(fee))
    }

    pub fn prepare_priced(
        client: &mut Client,
        sender: Digest,
        recipient: Digest,
        amount: Option<u64>,
        price: Price,
    ) -> Result<Self> {
        Self::prepare_excluding(client, sender, recipient, amount, price, &BTreeSet::new())
    }

    pub(crate) fn prepare_excluding(
        client: &mut Client,
        sender: Digest,
        recipient: Digest,
        amount: Option<u64>,
        price: Price,
        reserved: &BTreeSet<transaction::Outpoint>,
    ) -> Result<Self> {
        let network = client.network();
        let (snapshot, coins) = client.coins(&sender)?;
        let available: Vec<_> = coins
            .iter()
            .filter(|coin| !reserved.contains(&coin.point))
            .cloned()
            .collect();
        let (count, amount, fee, change) = quote(&available, amount, price)?;
        let total = transaction::add_amount(amount, fee)?;
        let selected_coins = &available[..count];
        let inputs: Vec<_> = selected_coins.iter().map(|coin| coin.point).collect();
        let ids: Vec<_> = inputs
            .iter()
            .map(|input| input.txid)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut previous = BTreeMap::new();
        for page in ids.chunks(HISTORY_PAGE) {
            previous.extend(page.iter().copied().zip(client.previous_bodies(page)?));
        }
        for coin in selected_coins {
            let body = previous
                .get(&coin.point.txid)
                .ok_or("previous-transaction-unavailable")?;
            verify_coin(network, &sender, coin, body)?;
        }
        let mut outputs = vec![Output {
            amount,
            owner: recipient,
        }];
        if change > 0 {
            outputs.push(Output {
                amount: change,
                owner: sender,
            });
        }
        // The session policy is one grain per rounded-up KiB of actual signed transaction bytes.
        let body = Body {
            network,
            height: 0,
            extra: 0,
            inputs,
            outputs,
        };
        let size = body.signed_len();
        if fee < size.div_ceil(1024) as u64 {
            return Err("mempool-fee".into());
        }
        let review = Review {
            network,
            sender,
            recipient,
            amount,
            fee,
            total,
            input_count: body.inputs.len(),
        };
        Ok(Self {
            review,
            endpoint: client.endpoint_id(),
            snapshot,
            coins,
            body,
        })
    }

    pub fn review(&self) -> Review {
        self.review
    }

    pub(crate) fn conflicts_with(&self, reserved: &BTreeSet<transaction::Outpoint>) -> bool {
        self.body
            .inputs
            .iter()
            .any(|point| reserved.contains(point))
    }

    pub fn authorize(self, client: &mut Client, key: &SpendingKey) -> Result<Transaction> {
        if self.review.network != client.network()
            || self.endpoint != client.endpoint_id()
            || crypto::owner(self.review.network, &key.public_key()) != self.review.sender
        {
            return Err("payment-context-changed".into());
        }
        if client.coins(&self.review.sender)? != (self.snapshot, self.coins) {
            return Err("payment-inputs-changed".into());
        }
        let keys = vec![key; self.body.inputs.len()];
        Ok(Transaction::authorize(self.body, &keys)?)
    }
}

pub(crate) fn quote(
    coins: &[AvailableCoin],
    requested: Option<u64>,
    price: Price,
) -> Result<(usize, u64, u64, u64)> {
    if requested == Some(0) {
        return Err("zero-payment".into());
    }
    let mut selected = 0;
    let mut best = None;
    for (index, coin) in coins.iter().enumerate() {
        let count = index + 1;
        selected = transaction::add_amount(selected, coin.amount)?;
        let single = quoted_fee(price, count, 1)?;
        if let Some(amount) = requested {
            if selected.checked_sub(amount) == Some(single) {
                return Ok((count, amount, single, 0));
            }
            let change_fee = quoted_fee(price, count, 2)?;
            if let Some(change) = selected
                .checked_sub(amount)
                .and_then(|available| available.checked_sub(change_fee))
            {
                return Ok((count, amount, change_fee, change));
            }
        } else if let Some(amount) = selected.checked_sub(single).filter(|value| *value > 0)
            && best.is_none_or(|(_, old, _, _)| amount > old)
        {
            best = Some((count, amount, single, 0));
        }
    }
    best.ok_or_else(|| "input-limit-or-insufficient-funds".into())
}

pub(crate) fn quoted_fee(price: Price, inputs: usize, outputs: usize) -> Result<u64> {
    let bytes = transaction::signed_len(inputs, outputs) as u64;
    match price {
        Price::Fee(fee) => Ok(fee),
        Price::Rate(rate) if (1..=100_000_000).contains(&rate) => Ok((rate * bytes).div_ceil(1024)),
        Price::Rate(_) => Err("fee-rate-range".into()),
    }
}

fn verify_coin(network: Network, sender: &Digest, coin: &AvailableCoin, body: &Body) -> Result<()> {
    if body.network != network || body.id() != coin.point.txid {
        return Err("previous-transaction-mismatch".into());
    }
    let output = body
        .outputs
        .get(coin.point.index as usize)
        .ok_or("previous-output-index")?;
    if &output.owner != sender || output.amount != coin.amount {
        return Err("previous-output-mismatch".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transaction::Outpoint;

    #[test]
    fn payment_review_checks_previous_amount_owner_and_position() {
        let network = Network::Regtest;
        let sender = [4; 64];
        let body = Body {
            network,
            height: 1,
            extra: 0,
            inputs: vec![],
            outputs: vec![Output {
                amount: 5000,
                owner: sender,
            }],
        };
        let coin = AvailableCoin {
            point: Outpoint {
                txid: body.id(),
                index: 0,
            },
            amount: 5000,
        };
        assert!(verify_coin(network, &sender, &coin, &body).is_ok());
        assert!(
            verify_coin(
                network,
                &sender,
                &AvailableCoin {
                    amount: 4999,
                    ..coin
                },
                &body
            )
            .is_err()
        );
        assert!(verify_coin(network, &[5; 64], &coin, &body).is_err());
        assert!(verify_coin(Network::Testnet, &sender, &coin, &body).is_err());
        let wrong = AvailableCoin {
            point: Outpoint {
                index: 1,
                ..coin.point
            },
            ..coin
        };
        assert!(verify_coin(network, &sender, &wrong, &body).is_err());
    }
}
