//! Shared local-wallet session for interactive clients.

use std::{collections::BTreeSet, path::Path};

use crate::{
    Digest, Network,
    crypto::{self, SpendingKey},
    node::{Balance, Client},
    payment::{Draft, Price, Review},
    transaction::{Outpoint, Transaction},
    transport::Result,
    wallet_file,
};

pub struct WalletSession {
    network: Network,
    owner: Digest,
    key: SpendingKey,
    pending_review: Option<Draft>,
}

impl WalletSession {
    pub fn unlock(network: Network, path: &Path, password: &[u8], index: u32) -> Result<Self> {
        let recovery = wallet_file::load(network, path, password)?;
        Self::from_recovery(network, &recovery, index)
    }

    pub(crate) fn from_recovery(
        network: Network,
        recovery: &crate::wallet::Recovery,
        index: u32,
    ) -> Result<Self> {
        let key = recovery.spending_key(index)?;
        Ok(Self {
            network,
            owner: crypto::owner(network, &key.public_key()),
            key,
            pending_review: None,
        })
    }

    pub fn address(&self) -> String {
        crypto::address(self.network, &self.owner)
    }

    pub(crate) fn owner(&self) -> Digest {
        self.owner
    }

    pub fn balance(&self, client: &mut Client) -> Result<Balance> {
        self.check_network(client)?;
        client.balance(&self.owner)
    }

    pub fn review_payment(
        &mut self,
        client: &mut Client,
        destination: &str,
        amount: u64,
        fee: u64,
    ) -> Result<Review> {
        self.review_priced(client, destination, Some(amount), Price::Fee(fee))
    }

    pub fn review_priced(
        &mut self,
        client: &mut Client,
        destination: &str,
        amount: Option<u64>,
        price: Price,
    ) -> Result<Review> {
        let recipient = crypto::decode_address(self.network, destination)?;
        self.review_excluding(
            client,
            crate::payment::Plan::single(recipient, amount),
            price,
            &BTreeSet::new(),
        )
    }

    pub(crate) fn review_excluding(
        &mut self,
        client: &mut Client,
        plan: crate::payment::Plan,
        price: Price,
        reserved: &BTreeSet<Outpoint>,
    ) -> Result<Review> {
        self.cancel_review();
        self.check_network(client)?;
        let draft = Draft::prepare_excluding(client, self.owner, plan, price, reserved)?;
        let review = draft.review();
        self.pending_review = Some(draft);
        Ok(review)
    }

    pub fn cancel_review(&mut self) {
        self.pending_review = None;
    }

    pub(crate) fn authorize_local(
        &self,
        draft: crate::light_wallet::LocalDraft,
        headers: &crate::header_chain::HeaderChain,
    ) -> crate::RunResult<Transaction> {
        draft.sign(headers, &self.key)
    }

    /// Consume the reviewed operation and publish the exact signed bytes before submission.
    /// An existing outbox file is preserved and never silently overwritten.
    pub fn authorize_payment(&mut self, client: &mut Client, outbox: &Path) -> Result<Transaction> {
        let tx = self.sign_payment(client, &BTreeSet::new())?;
        wallet_file::publish(outbox, &tx.encode())?;
        Ok(tx)
    }

    pub(crate) fn sign_payment(
        &mut self,
        client: &mut Client,
        reserved: &BTreeSet<Outpoint>,
    ) -> Result<Transaction> {
        let draft = self
            .pending_review
            .take()
            .ok_or("payment-review-required")?;
        self.check_network(client)?;
        if draft.conflicts_with(reserved) {
            return Err("payment-inputs-changed".into());
        }
        draft.authorize(client, &self.key)
    }

    fn check_network(&self, client: &Client) -> Result<()> {
        if self.network != client.network() {
            return Err("wallet-connection-network".into());
        }
        Ok(())
    }
}
