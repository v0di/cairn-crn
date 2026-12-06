use std::{collections::BTreeMap, sync::atomic::AtomicBool};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Digest, Network, RunResult,
    header_chain::HeaderChain,
    light_wallet::{FilterPolicy, LocalDraft, WalletScan},
    node::{Client, Peer, Status},
    service_discovery,
    traffic::Traffic,
    transaction::Transaction,
    transport::Service,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mode {
    #[default]
    Authorized,
    Public,
    Trusted,
}

impl Mode {
    pub(super) fn from_request(value: &Value) -> RunResult<Self> {
        match value.as_str() {
            Some("public") => Ok(Self::Public),
            Some("trusted") => Ok(Self::Trusted),
            Some("authorized") => Ok(Self::Authorized),
            None if value.is_null() => Ok(Self::Authorized),
            _ => Err("wallet-connection-mode".into()),
        }
    }

    pub(super) fn enabled(self) -> bool {
        self != Self::Authorized
    }
}

pub(super) struct PublicWallet {
    mode: Mode,
    peers: Vec<Peer>,
    owner: Digest,
    pub(super) headers: HeaderChain,
    pub(super) scan: WalletScan,
    cursors: BTreeMap<Digest, Digest>,
    pub(super) draft: Option<LocalDraft>,
    ready: bool,
    issue: Option<&'static str>,
}

impl PublicWallet {
    pub(super) fn new(
        network: Network,
        mode: Mode,
        peers: Vec<Peer>,
        owner: Digest,
    ) -> RunResult<Self> {
        Ok(Self {
            mode,
            peers,
            owner,
            headers: HeaderChain::new(network)?,
            scan: WalletScan::new(network, [owner]),
            cursors: BTreeMap::new(),
            draft: None,
            ready: false,
            issue: None,
        })
    }

    pub(super) fn matches(&self, mode: Mode, peers: &[Peer], owner: Digest) -> bool {
        self.mode == mode && self.peers == peers && self.owner == owner
    }

    pub(super) fn sync(&mut self, traffic: &Traffic) -> RunResult<(Peer, Status, Vec<Client>)> {
        self.ready = false;
        self.issue = None;
        let stop = AtomicBool::new(false);
        let sessions = service_discovery::connect_metered(
            self.headers.tip().network,
            &self.peers,
            Service::WalletSync,
            self.mode == Mode::Public,
            &stop,
            Some(traffic),
        )?;
        let mut usable = Vec::new();
        let mut reachable = None;
        let mut reports = Vec::new();
        let mut completed = false;
        // Each refresh validates at most one header page per service connection.
        self.cursors
            .retain(|id, _| sessions.iter().any(|(peer, _)| peer.id == *id));
        for (peer, mut client) in sessions {
            let Ok(remote) = client.status() else {
                continue;
            };
            reachable.get_or_insert((peer, remote));
            let cursor = self.cursors.get(&peer.id).copied();
            let page = if remote.tip == self.headers.tip().id()
                && remote.height == self.headers.tip().height
            {
                Ok(None)
            } else {
                self.headers.synchronize_page(&mut client, cursor, &stop)
            };
            match page {
                Ok(Some(last)) => {
                    self.cursors.insert(peer.id, last);
                }
                Ok(None) => {
                    self.cursors.remove(&peer.id);
                    completed = true;
                }
                Err(_) => {
                    self.cursors.remove(&peer.id);
                    continue;
                }
            }
            reports.push((peer, remote));
            usable.push(client);
        }
        let winning = self.headers.tip();
        let winning_id = winning.id();
        let matches_winner = reports
            .iter()
            .copied()
            .find(|(_, status)| status.height == winning.height && status.tip == winning_id);
        let (peer, remote) = matches_winner
            .or_else(|| reports.first().copied())
            .or(reachable)
            .ok_or("wallet-public-unavailable")?;
        let policy = match self.mode {
            Mode::Trusted => FilterPolicy::TrustConfiguredNode,
            _ => FilterPolicy::RequireTwoNodes,
        };
        // An unfinished branch may still overtake the verified tip. Wait for the
        // next page before using that tip for a newly authorized payment.
        let headers_ready = completed && self.cursors.is_empty();
        if self.mode == Mode::Public && usable.len() < 2 {
            self.issue = Some("wallet-filter-quorum-unavailable");
        } else if headers_ready && matches_winner.is_some() {
            match self
                .scan
                .scan_batch(&self.headers, &mut usable, policy, &stop, 8)
            {
                Ok(()) => self.ready = self.scan.history(&self.headers).is_ok(),
                Err(_) => self.issue = Some("wallet-filter-scan-unavailable"),
            }
        }
        Ok((peer, remote, usable))
    }

    pub(super) fn ready(&self) -> RunResult<()> {
        if self.ready {
            Ok(())
        } else {
            Err("wallet-scan-incomplete".into())
        }
    }

    pub(super) fn progress(&self) -> Value {
        json!({"verifiedHeight":self.headers.tip().height,"scannedHeight":self.scan.scanned_height(),"complete":self.ready,"problem":self.issue})
    }

    pub(super) fn view(&self, address: &str, pending: Option<&Transaction>) -> RunResult<Value> {
        self.ready()?;
        let balance = self.scan.balance(&self.headers)?;
        let history = self.history(None, pending)?;
        let reserved = pending
            .map(|tx| self.scan.reserved_by(&self.headers, tx))
            .transpose()?
            .unwrap_or(0);
        let spendable = balance
            .spendable
            .checked_sub(reserved)
            .ok_or("wallet-reservation-range")?;
        let confirmed = crate::transaction::add_amount(balance.spendable, balance.immature)?;
        Ok(
            json!({"address":address,"height":balance.status.height,"tip":hex::encode(balance.status.tip),"history":history,
            "balance":{"spendable":spendable.to_string(),"immature":balance.immature.to_string(),"reserved":reserved.to_string(),"unconfirmed":null,"confirmed":confirmed.to_string()}}),
        )
    }

    pub(super) fn history(
        &self,
        cursor: Option<(u32, Digest)>,
        pending: Option<&Transaction>,
    ) -> RunResult<Value> {
        self.ready()?;
        const PAGE: usize = 32;
        let history = self.scan.history(&self.headers)?;
        let from = if let Some((height, id)) = cursor {
            history
                .iter()
                .rposition(|row| row.id == id && row.height == height)
                .ok_or("activity-cursor")?
        } else {
            history.len()
        };
        let height = self.headers.tip().height;
        let mut rows = Vec::with_capacity(PAGE);
        if cursor.is_none()
            && let Some(tx) = pending
            && !history.iter().any(|row| row.id == tx.id())
            && let Some(debit) = self.scan.pending_debit(tx, self.owner)?
        {
            rows.push(
                json!({"txid":hex::encode(tx.id()),"net":(-debit).to_string(),
                "time":null,"height":0,"confirmations":0,"coinbase":false,"status":"pending"}),
            );
        }
        let count = (PAGE - rows.len()).min(from);
        for row in history[..from].iter().rev().take(count) {
            let confirmations = height - row.height + 1;
            let status = if row.coinbase && confirmations < self.headers.tip().network.maturity() {
                "immature"
            } else {
                "confirmed"
            };
            rows.push(json!({"txid":hex::encode(row.id),"net":row.grains.to_string(),"time":row.timestamp,
                "height":row.height,"confirmations":confirmations,"coinbase":row.coinbase,"status":status}));
        }
        let next = (from > count).then(|| {
            let row = &history[from - count];
            format!("{}:{}", row.height, hex::encode(row.id))
        });
        Ok(
            json!({"entries":rows,"tip":hex::encode(self.headers.tip().id()),"cursor":next,"pendingKnown":false}),
        )
    }
}
