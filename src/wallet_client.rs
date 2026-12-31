//! Shared application operations. Callers run this state on a dedicated worker.
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Digest, Network, RunResult, address_connection, crypto,
    node::{self, Balance, Client, HistoryPage, Peer, Status, TransactionStatus},
    now,
    payment::{self, Price, Review},
    traffic::{Reading, Sampler, Traffic},
    transaction::{self, Transaction},
    transport::{Identity, Service},
    wallet::{Recovery, wallet_network},
    wallet_cache::WalletCache,
    wallet_file,
    wallet_session::WalletSession,
};

#[path = "wallet_outbox.rs"]
mod outbox;
#[path = "wallet_public.rs"]
mod public;
use outbox::{Outbox, Pending};
use public::{Mode, PublicWallet, ScanIdentity};

const MAX_CATALOG: usize = 128;
const MAX_SETTINGS: u64 = 128 * 1024;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Preferences {
    names: BTreeMap<String, WalletLabel>,
    nodes: BTreeMap<String, SavedNode>,
    wallet: Option<String>,
    node: Option<String>,
    directory: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sync_all_wallets: Option<bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    recipients: BTreeMap<String, String>,
}

impl Preferences {
    fn recipients(&self) -> Value {
        let mut rows: Vec<_> = self.recipients.iter().collect();
        rows.sort_by_key(|(_, name)| *name);
        Value::Array(
            rows.into_iter()
                .map(|(address, name)| json!({"address":address,"name":name}))
                .collect(),
        )
    }

    fn sync_all(&self) -> bool {
        self.sync_all_wallets.unwrap_or(true)
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct WalletLabel {
    name: String,
    address: String,
    reference: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct SavedNode {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    endpoint: Option<std::net::SocketAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<String>,
    #[serde(default)]
    mode: Mode,
}

impl SavedNode {
    fn peer(&self, network: Network) -> RunResult<Peer> {
        match (&self.code, self.endpoint, &self.fingerprint) {
            (Some(code), None, None) => address_connection::target(network, code),
            (None, Some(endpoint), Some(pin)) => {
                let endpoint = address_connection::endpoint(network, &endpoint.to_string())?;
                Ok(Peer {
                    network,
                    endpoint,
                    id: digest(pin)?,
                })
            }
            _ => Err("invalid-saved-node".into()),
        }
    }

    fn new(name: String, peer: Peer, mode: Mode) -> Self {
        Self {
            name,
            code: None,
            endpoint: Some(peer.endpoint),
            fingerprint: Some(hex::encode(peer.id)),
            mode,
        }
    }
}

struct Selected {
    id: String,
    reference: String,
    wallet: WalletSession,
    cache: WalletCache,
}

#[derive(Clone, Copy)]
struct AuthorizedSource {
    preferred: Peer,
    actual: Peer,
    height: u32,
}

pub struct Workspace {
    base: PathBuf,
    root: PathBuf,
    network: Network,
    identity: Option<Arc<Identity>>,
    selected: Option<Selected>,
    local_peer: Option<(Peer, Arc<Identity>)>,
    review: Option<(String, Instant)>,
    last_contact: Option<u64>,
    public_wallet: Option<PublicWallet>,
    authorized_source: Option<AuthorizedSource>,
    notice_cursor: Option<(Peer, String, String, u32)>,
    fallback_cursor: usize,
    traffic_scope: Option<(Peer, Mode)>,
    traffic: Traffic,
    rates: Sampler,
    trust_review: Option<(Peer, Option<Digest>, Mode, Instant)>,
}

impl Workspace {
    pub fn open(base: &Path, network: &str) -> RunResult<Self> {
        let network = Network::named(network)?;
        let root = base.join("wallet-workspace-v2").join(network.name());
        fs::create_dir_all(&root)?;
        fs::create_dir_all(root.join("wallets"))?;
        let workspace = Self {
            base: base.to_path_buf(),
            root,
            network,
            identity: None,
            selected: None,
            local_peer: None,
            review: None,
            last_contact: None,
            public_wallet: None,
            authorized_source: None,
            notice_cursor: None,
            fallback_cursor: 0,
            traffic_scope: None,
            traffic: Traffic::default(),
            rates: Sampler::default(),
            trust_review: None,
        };
        workspace.preferences()?;
        Ok(workspace)
    }

    pub fn network(&self) -> Network {
        self.network
    }

    /// An embedded operator supplies a separately authenticated local connection.
    pub fn local_connection(&mut self, peer: Peer, identity: Arc<Identity>) -> RunResult<()> {
        if peer.network != self.network || !peer.endpoint.ip().is_loopback() {
            return Err("local-node-network".into());
        }
        Client::connect(peer, &identity, Service::Wallet)?.status()?;
        self.cancel_review();
        self.close_public_scan();
        self.local_peer = Some((peer, identity));
        self.last_contact = Some(now());
        Ok(())
    }

    pub fn detach_local(&mut self) {
        if self.local_peer.take().is_some() {
            self.last_contact = None;
            self.cancel_review();
        }
    }

    pub fn export_backup(&self, id: &str, destination: &Path, password: &[u8]) -> RunResult<()> {
        let prefs = self.preferences()?;
        let bytes = self.read_wallet(&prefs, id)?;
        drop(Recovery::open(self.network, &bytes, password)?);
        Ok(wallet_file::publish(destination, &bytes)?)
    }

    pub fn execute(&mut self, request: Value, password: &[u8]) -> RunResult<Value> {
        if password.len() > 1024 {
            return Err("wallet-password-size".into());
        }
        let op = text(&request, "op")?;
        let prefs = self.preferences()?;
        let scope = self.peer(&prefs).ok().map(|peer| (peer, self.mode(&prefs)));
        if self.traffic_scope != scope {
            self.traffic_scope = scope;
            self.authorized_source = None;
            self.notice_cursor = None;
            self.fallback_cursor = 0;
            self.traffic = Traffic::default();
            self.rates.sample(&self.traffic);
        }
        if self.selected.as_ref().is_some_and(|session| {
            prefs.wallet.as_ref() != Some(&session.id)
                || self
                    .read_wallet(&prefs, &session.id)
                    .map_or(true, |bytes| reference(&bytes) != session.reference)
        }) {
            self.lock();
        }
        match op {
            "workspace" => self.profile(&prefs),
            "save-recipient" | "rename-recipient" | "remove-recipient" => {
                self.selected.as_ref().ok_or("wallet-locked")?;
                let address = text(&request, "address")?;
                crypto::decode_address(self.network, address)?;
                let exists = prefs.recipients.contains_key(address);
                if exists && op == "save-recipient" {
                    return Err("recipient-already-saved".into());
                }
                if !exists && op != "save-recipient" {
                    return Err("recipient-not-found".into());
                }
                self.edit(&prefs, |next| {
                    if op == "remove-recipient" {
                        next.recipients.remove(address);
                    } else {
                        let name = recipient_label(text(&request, "name")?)?;
                        next.recipients.insert(address.to_owned(), name);
                    }
                    Ok(())
                })?;
                Ok(json!({"recipients":self.preferences()?.recipients()}))
            }
            "transaction-sender" => {
                self.selected.as_ref().ok_or("wallet-locked")?;
                let id = digest(text(&request, "txid")?)?;
                let height = u32::try_from(request["height"].as_u64().ok_or("activity-height")?)?;
                let sender = if height == 0
                    && let Some(payment) = self.pending()?.get(&id)
                {
                    payment.tx.sender()
                } else if self.mode(&prefs).enabled() {
                    self.public_wallet
                        .as_mut()
                        .ok_or("wallet-scan-incomplete")?
                        .sender(id, height)?
                } else {
                    self.client(&prefs)?.wallet_sender(&id)?
                };
                let sender = match sender {
                    transaction::Sender::Address(owner) => crypto::address(self.network, &owner),
                    transaction::Sender::Multiple => "Multiple senders".into(),
                    transaction::Sender::Reward => "Mining reward".into(),
                };
                Ok(json!({"txid":hex::encode(id),"height":height,"sender":sender}))
            }
            "set-sync-all-wallets" => {
                let enabled = request["enabled"].as_bool().ok_or("wallet-sync-setting")?;
                self.edit(&prefs, |next| {
                    next.sync_all_wallets = Some(enabled);
                    Ok(())
                })?;
                if !enabled && let Some(public) = &mut self.public_wallet {
                    public.clear_background();
                }
                Ok(json!({"syncAllWallets":enabled}))
            }
            "switch-network" => {
                *self = Self::open(&self.base, text(&request, "network")?)?;
                self.profile(&self.preferences()?)
            }
            "create-wallet" | "restore-wallet" => {
                let name = label(text(&request, "name")?)?;
                let recovery = if op == "restore-wallet" {
                    let raw = text(&request, "envelope")?;
                    if raw.len() > 200 {
                        return Err("wallet-size".into());
                    }
                    Recovery::open(self.network, &STANDARD.decode(raw)?, password)?
                } else {
                    wallet_file::check_new_password(password)?;
                    Recovery::generate(self.network)?
                };
                self.create_wallet(prefs, name, recovery, password)
            }
            "select-wallet" => {
                let id = text(&request, "id")?;
                self.read_wallet(&prefs, id)?;
                if prefs.wallet.as_deref() != Some(id) {
                    self.edit(&prefs, |next| {
                        next.wallet = Some(id.to_owned());
                        Ok(())
                    })?;
                    self.change_wallet(&prefs);
                }
                self.profile(&self.preferences()?)
            }
            "rename-wallet" => {
                let id = text(&request, "id")?;
                let bytes = self.read_wallet(&prefs, id)?;
                let name = label(text(&request, "name")?)?;
                self.edit(&prefs, |next| {
                    let item = next
                        .names
                        .entry(id.to_owned())
                        .or_insert_with(|| WalletLabel {
                            name: String::new(),
                            address: String::new(),
                            reference: reference(&bytes),
                        });
                    item.name = name;
                    Ok(())
                })?;
                self.profile(&self.preferences()?)
            }
            "lock" => {
                self.lock_for_scan();
                self.profile(&prefs)
            }
            "unlock" => self.unlock(&prefs, password),
            "backup" => {
                let id = request
                    .get("id")
                    .and_then(Value::as_str)
                    .or(prefs.wallet.as_deref())
                    .ok_or("wallet-selection")?;
                let bytes = self.read_wallet(&prefs, id)?;
                drop(Recovery::open(self.network, &bytes, password)?);
                Ok(json!({"envelope":STANDARD.encode(bytes)}))
            }
            "remove-wallet" => self.remove_wallet(&prefs, &request, password),
            "wallet-directory" | "default-wallet-directory" => {
                let directory = if op == "wallet-directory" {
                    let path = fs::canonicalize(text(&request, "path")?)?;
                    if !path.is_dir() {
                        return Err("wallet-directory".into());
                    }
                    Some(path)
                } else {
                    None
                };
                self.edit(&prefs, |next| {
                    next.directory = directory;
                    next.wallet = None;
                    next.names.clear();
                    Ok(())
                })?;
                self.lock();
                self.profile(&self.preferences()?)
            }
            "connection-identity" => self.identity(&prefs, password),
            "inspect-connection-code" => {
                let input = text(&request, "code")?;
                let peer = if input.starts_with("cairn:") {
                    node::parse_invitation(input)?
                } else {
                    address_connection::target(self.network, input)?
                };
                let fingerprint = (peer.id != [0; 64]).then(|| hex::encode(peer.id));
                Ok(
                    json!({"network":peer.network.name(),"endpoint":peer.endpoint.to_string(),"address":peer.endpoint.to_string(),"fingerprint":fingerprint}),
                )
            }
            "connect-node" | "replace-node-trust" => {
                let name = label(text(&request, "name")?)?;
                let mode = Mode::from_request(&request["mode"])?;
                let endpoint = request
                    .get("endpoint")
                    .and_then(Value::as_str)
                    .or_else(|| request["address"].as_str())
                    .ok_or("node-endpoint")?;
                let endpoint = address_connection::endpoint(self.network, endpoint)?;
                let saved = prefs.nodes.iter().find_map(|(id, row)| {
                    row.peer(self.network)
                        .ok()
                        .filter(|peer| peer.endpoint == endpoint)
                        .map(|peer| (id, peer.id))
                });
                let previous = saved.map(|(_, pin)| pin);
                let supplied = request["fingerprint"]
                    .as_str()
                    .filter(|pin| !pin.is_empty())
                    .map(digest)
                    .transpose()?;
                if op == "connect-node"
                    && let (Some(saved), Some(supplied)) = (previous, supplied)
                    && saved != supplied
                {
                    return Err("connection-server-pin".into());
                }
                let review = self.trust_review.take();
                let peer = if op == "replace-node-trust" {
                    let (peer, prior, reviewed_mode, until) =
                        review.ok_or("node-trust-review-expired")?;
                    if peer.endpoint != endpoint
                        || previous != prior
                        || reviewed_mode != mode
                        || Instant::now() > until
                    {
                        return Err("node-trust-review-expired".into());
                    }
                    peer
                } else if let Some(id) = previous.or(supplied) {
                    Peer {
                        network: self.network,
                        endpoint,
                        id,
                    }
                } else {
                    return self.review_endpoint(endpoint, previous, mode);
                };
                match self
                    .connect_peer(peer, mode)
                    .and_then(|mut client| client.status())
                {
                    Ok(_) => {}
                    Err(error)
                        if op == "connect-node"
                            && previous.is_some()
                            && error.to_string() == "connection-server-pin"
                            && mode.enabled() =>
                    {
                        return self.review_endpoint(endpoint, previous, mode);
                    }
                    Err(error) => return Err(error),
                }
                let id = hex::encode(peer.id);
                self.edit(&prefs, |next| {
                    if let Some((key, _)) = saved {
                        next.nodes.remove(key);
                    }
                    if next.nodes.contains_key(&id) {
                        return Err("node-identity-already-saved".into());
                    }
                    next.nodes
                        .insert(id.clone(), SavedNode::new(name, peer, mode));
                    next.node = Some(id);
                    Ok(())
                })?;
                self.local_peer = None;
                self.cancel_review();
                self.close_public_scan();
                self.last_contact = Some(now());
                self.profile_with_cached_balance(&self.preferences()?)
            }
            "use-node" | "test-node" | "rename-node" | "remove-node" => {
                self.node_action(&prefs, &request, op)
            }
            "node-status" | "reconnect" => self.node_status(&prefs),
            "refresh" => self.refresh(&prefs, &request),
            "background-sync" => {
                // A scheduled task cannot use a spending key or request an
                // authorized wallet index, even if a foreground unlock raced it.
                if self.selected.is_some()
                    || !self.mode(&prefs).enabled()
                    || self.peer(&prefs).is_err()
                    || self.scan_identity(&prefs).is_none()
                {
                    return Ok(json!({"eligible":false}));
                }
                let result = self.refresh_public(
                    &prefs,
                    &json!({
                        "follow":true, "lockedScan":true, "background":true,"notify":request["notify"] == true
                    }),
                )?;
                Ok(json!({"eligible":true, "more":result["catchingUp"] == true,
                    "online":result["node"]["state"] == "connected",
                    "transactionNotice":result["transactionNotice"] == true}))
            }
            "validate-address" => {
                let address = text(&request, "address")?;
                crypto::decode_address(self.network, address)?;
                Ok(json!({"address":address}))
            }
            "wallet-view" => self.wallet_view(&prefs),
            "history" => {
                let selected = self.selected.as_ref().ok_or("wallet-locked")?;
                let text_cursor = text(&request, "cursor")?;
                let (height, id) = text_cursor.split_once(':').ok_or("activity-cursor")?;
                if self.mode(&prefs).enabled() {
                    let state = self
                        .public_wallet
                        .as_ref()
                        .ok_or("wallet-scan-incomplete")?;
                    if digest(text(&request, "tip")?)? != state.headers.tip().id() {
                        return Err("activity-tip-changed".into());
                    }
                    return state.history(Some((height.parse()?, digest(id)?)), &Pending::new());
                }
                let owner = selected.wallet.owner();
                let page = self.client(&prefs)?.history(
                    &owner,
                    Some((
                        digest(text(&request, "tip")?)?,
                        height.parse()?,
                        digest(id)?,
                    )),
                )?;
                Ok(history(&page, self.network))
            }
            "prepare" => self.review(&prefs, &request),
            "fee-preview" => self.preview_fees(&prefs, &request),
            "send" => self.send(&prefs, &request, password),
            "payment-status" | "rebroadcast" => {
                self.payment_status(&prefs, &request, password, op == "rebroadcast")
            }
            "cancel" => {
                self.cancel_review();
                Ok(json!({"cancelled":true}))
            }
            _ => Err("workspace-command".into()),
        }
    }

    fn review_endpoint(
        &mut self,
        endpoint: std::net::SocketAddr,
        previous: Option<Digest>,
        mode: Mode,
    ) -> RunResult<Value> {
        if !mode.enabled() {
            return Err("connection-authorized-pin-required".into());
        }
        let candidate = Client::probe_public(self.network, endpoint, Service::WalletSync)?;
        self.trust_review = Some((
            candidate,
            previous,
            mode,
            Instant::now() + Duration::from_secs(180),
        ));
        Err("node-trust-confirmation".into())
    }

    fn preferences(&self) -> RunResult<Preferences> {
        let path = self.root.join("settings.json");
        let mut result: Preferences = match bounded(&path, MAX_SETTINGS) {
            Ok(raw) => serde_json::from_slice(&raw)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Preferences::default(),
            Err(error) => return Err(error.into()),
        };
        check_preferences(self.network, &result)?;
        for row in result.nodes.values_mut() {
            if row.code.is_some() {
                *row = SavedNode::new(row.name.clone(), row.peer(self.network)?, row.mode);
            }
        }
        Ok(result)
    }

    fn edit(
        &self,
        current: &Preferences,
        change: impl FnOnce(&mut Preferences) -> RunResult<()>,
    ) -> RunResult<()> {
        let guard = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("settings.lock"))?;
        guard.try_lock()?;
        let mut next = self.preferences()?;
        if serde_json::to_vec(&next)? != serde_json::to_vec(current)? {
            return Err("settings-changed".into());
        }
        change(&mut next)?;
        check_preferences(self.network, &next)?;
        let bytes = serde_json::to_vec(&next)?;
        if bytes.len() as u64 > MAX_SETTINGS {
            return Err("settings-size".into());
        }
        let staged = wallet_file::stage(&self.root, |file| file.write_all(&bytes))?;
        fs::rename(&staged.0, self.root.join("settings.json"))?;
        wallet_file::sync_directory(&self.root)?;
        Ok(())
    }

    fn directory(&self, prefs: &Preferences) -> PathBuf {
        prefs
            .directory
            .clone()
            .unwrap_or_else(|| self.root.join("wallets"))
    }

    fn path(&self, prefs: &Preferences, id: &str) -> RunResult<PathBuf> {
        if !filename(id) {
            return Err("wallet-selection".into());
        }
        Ok(self.directory(prefs).join(id))
    }

    fn read_wallet(&self, prefs: &Preferences, id: &str) -> RunResult<Vec<u8>> {
        let bytes = wallet_file::read(&self.path(prefs, id)?)?;
        if wallet_network(&bytes)? != self.network {
            return Err("wallet-network".into());
        }
        Ok(bytes)
    }

    fn profile(&self, prefs: &Preferences) -> RunResult<Value> {
        let mut wallets = Vec::new();
        let directory = self.directory(prefs);
        let mut issue = None;
        match fs::read_dir(&directory) {
            Ok(items) => {
                for (index, entry) in items.enumerate() {
                    if index == MAX_CATALOG * 8 {
                        issue.get_or_insert("wallet-list-limit");
                        break;
                    }
                    let entry = entry?;
                    if entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with(".cairn-delete-"))
                        && entry.file_type()?.is_dir()
                    {
                        issue = Some("wallet-delete-recovery-required");
                    }
                    let Some(id) = entry
                        .file_name()
                        .into_string()
                        .ok()
                        .filter(|id| filename(id))
                    else {
                        continue;
                    };
                    if let Some(row) = self.wallet_row(prefs, &id) {
                        wallets.push(row);
                    }
                    if wallets.len() == MAX_CATALOG {
                        issue.get_or_insert("wallet-list-limit");
                        break;
                    }
                }
            }
            Err(_) => issue = Some("wallet-directory-unavailable"),
        }
        if issue.is_some()
            && let Some(id) = &prefs.wallet
            && !wallets.iter().any(|row| row["active"] == true)
            && let Some(row) = self.wallet_row(prefs, id)
        {
            wallets.truncate(MAX_CATALOG - 1);
            wallets.push(row);
        }
        wallets.sort_by(|left, right| {
            right["active"]
                .as_bool()
                .cmp(&left["active"].as_bool())
                .then_with(|| left["id"].as_str().cmp(&right["id"].as_str()))
        });
        let current = wallets.iter().find(|row| row["active"] == true);
        let nodes = prefs.nodes.iter().map(|(id, row)| {
            let peer = row.peer(self.network)?;
            Ok(json!({"id":id,"name":row.name,"endpoint":peer.endpoint.to_string(),"fingerprint":id,"network":peer.network.name(),"local":false,"active":self.local_peer.is_none()&&prefs.node.as_ref()==Some(id),"mode":row.mode}))
        }).collect::<RunResult<Vec<_>>>()?;
        let endpoint = self.peer(prefs).ok().map(|peer| peer.endpoint.to_string());
        let address = self.selected.as_ref().map(|state| state.wallet.address());
        let pending = self
            .selected
            .as_ref()
            .map(|_| self.pending())
            .transpose()?
            .unwrap_or_default();
        let pending = pending.keys().map(hex::encode).collect::<Vec<_>>();
        let recipients = self.selected.as_ref().map(|_| prefs.recipients());
        Ok(
            json!({"network":self.network.name(),"hasWallet":current.is_some(),"locked":self.selected.is_none(),"name":current.map(|row| &row["name"]),"walletId":current.map(|row| &row["id"]),"wallets":wallets,"address":address,"endpoint":endpoint,"mode":self.mode(prefs),"nodes":nodes,"savedCatalog":nodes,"walletDirectory":directory,"walletDirectoryIssue":issue,"lastContact":self.last_contact,"pendingPayments":pending,"uncertain":null,"connectionIdentity":self.identity_public(),"localConnection":self.local_peer.is_some(),"recipients":recipients,"syncAllWallets":prefs.sync_all()}),
        )
    }

    fn wallet_row(&self, prefs: &Preferences, id: &str) -> Option<Value> {
        let raw = self.read_wallet(prefs, id).ok()?;
        let reference = reference(&raw);
        let data = prefs
            .names
            .get(id)
            .filter(|label| label.reference == reference);
        Some(json!({"id":id,"name":data.map_or(id, |w| w.name.as_str()),
            "active":prefs.wallet.as_deref()==Some(id),"type":"Encrypted",
            "address":data.map(|w|w.address.as_str()).filter(|a|!a.is_empty()),"fileRef":reference}))
    }

    fn create_wallet(
        &mut self,
        prefs: Preferences,
        name: String,
        recovery: Recovery,
        password: &[u8],
    ) -> RunResult<Value> {
        let address = crypto::address(
            self.network,
            &crypto::owner(self.network, &recovery.spending_key(0)?.public_key()),
        );
        if prefs.names.values().any(|row| row.address == address) {
            return Err("wallet-duplicate".into());
        }
        let id = format!("{}.wallet", random_id()?);
        let bytes = recovery.seal(password)?;
        wallet_file::publish(&self.path(&prefs, &id)?, &bytes).map_err(|error| {
            match error.kind() {
                std::io::ErrorKind::AlreadyExists => "wallet-save-conflict",
                std::io::ErrorKind::PermissionDenied => "wallet-directory-unwritable",
                std::io::ErrorKind::StorageFull => "wallet-storage-full",
                _ => "wallet-save-failed",
            }
        })?;
        self.edit(&prefs, |next| {
            next.wallet = Some(id.clone());
            next.names.insert(
                id,
                WalletLabel {
                    name,
                    address,
                    reference: reference(&bytes),
                },
            );
            Ok(())
        })
        .map_err(|_| "wallet-saved-registration-failed")?;
        self.change_wallet(&prefs);
        self.profile(&self.preferences()?)
    }

    fn unlock(&mut self, prefs: &Preferences, password: &[u8]) -> RunResult<Value> {
        let id = prefs.wallet.as_ref().ok_or("wallet-selection")?.clone();
        let bytes = self.read_wallet(prefs, &id)?;
        let reference = reference(&bytes);
        let recovery = Recovery::open(self.network, &bytes, password)?;
        let wallet = WalletSession::from_recovery(self.network, &recovery, 0)?;
        let cache = WalletCache::new(&self.root, &id, self.network, &recovery)?;
        let address = wallet.address();
        if let Some(row) = prefs.names.get(&id)
            && !row.address.is_empty()
            && row.address != address
        {
            return Err("wallet-file-changed".into());
        }
        self.edit(prefs, |next| {
            let name = next
                .names
                .get(&id)
                .map_or_else(|| id.clone(), |label| label.name.clone());
            next.names.insert(
                id.clone(),
                WalletLabel {
                    name,
                    address,
                    reference: reference.clone(),
                },
            );
            Ok(())
        })?;
        self.cancel_review();
        let identity = ScanIdentity {
            wallet: id.clone(),
            reference: reference.clone(),
            owner: wallet.owner(),
        };
        if prefs.sync_all()
            && let Some(scan) = &mut self.public_wallet
        {
            scan.select(identity);
        } else if self
            .public_wallet
            .as_ref()
            .is_some_and(|scan| scan.identity() != &identity)
        {
            self.close_public_scan();
        }
        self.selected = Some(Selected {
            id,
            reference,
            wallet,
            cache,
        });
        self.profile_with_cached_balance(&self.preferences()?)
    }

    fn remove_wallet(
        &mut self,
        prefs: &Preferences,
        request: &Value,
        password: &[u8],
    ) -> RunResult<Value> {
        let id = text(request, "id")?;
        let path = self.path(prefs, id)?;
        let _guard = wallet_file::mutation_lock(&path)?;
        let bytes = self.read_wallet(prefs, id)?;
        if text(request, "fileRef")? != reference(&bytes) {
            return Err("wallet-file-changed".into());
        }
        let recovery = Recovery::open(self.network, &bytes, password)?;
        let owner = crypto::owner(self.network, &recovery.spending_key(0)?.public_key());
        if crypto::decode_address(self.network, text(request, "address")?)? != owner {
            return Err("wallet-file-changed".into());
        }
        let parent = self.directory(prefs);
        let quarantine = parent.join(format!(".cairn-delete-{}", random_id()?));
        fs::create_dir(&quarantine)?;
        let staged = quarantine.join(id);
        if let Err(error) = fs::rename(&path, &staged) {
            let _ = fs::remove_dir(&quarantine);
            return Err(error.into());
        }
        if prefs.wallet.as_deref() == Some(id) {
            self.lock();
        }
        let result = self.edit(prefs, |next| {
            if bytes != wallet_file::read(&staged)? {
                return Err("wallet-file-changed".into());
            }
            next.names.remove(id);
            if next.wallet.as_deref() == Some(id) {
                next.wallet = None;
            }
            Ok(())
        });
        if let Err(error) = result {
            if wallet_file::move_without_replacing(&staged, &path).is_err() {
                return Err("wallet-delete-recovery-required".into());
            }
            fs::remove_dir(&quarantine)?;
            wallet_file::sync_directory(&parent)?;
            return Err(error);
        }
        if fs::remove_file(&staged).is_err() {
            return Err("wallet-delete-recovery-required".into());
        }
        fs::remove_dir(&quarantine)?;
        wallet_file::sync_directory(&parent)?;
        WalletCache::remove(&self.root, id);
        if let Some(scan) = &mut self.public_wallet {
            scan.forget(id);
        }
        self.profile(&self.preferences()?)
    }

    fn identity_public(&self) -> Option<String> {
        self.identity
            .as_ref()
            .map(|key| hex::encode(key.id()))
            .or_else(|| {
                let bytes = bounded(&self.root.join("connection.txt"), 128).ok()?;
                let label = String::from_utf8(bytes).ok()?;
                digest(&label).ok()?;
                Some(label)
            })
    }

    fn identity(&mut self, prefs: &Preferences, password: &[u8]) -> RunResult<Value> {
        let path = self.root.join("connection.idn");
        let identity = match wallet_file::load_identity(self.network, &path, password) {
            Ok(key) => key,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                wallet_file::create_identity(self.network, &path, password)?;
                wallet_file::load_identity(self.network, &path, password)?
            }
            Err(error) => return Err(error.into()),
        };
        let id = hex::encode(identity.id());
        if !self.root.join("connection.txt").exists() {
            wallet_file::publish(&self.root.join("connection.txt"), id.as_bytes())?;
        }
        self.identity = Some(Arc::new(identity));
        self.profile(prefs)
    }

    fn peer(&self, prefs: &Preferences) -> RunResult<Peer> {
        if let Some((peer, _)) = &self.local_peer {
            return Ok(*peer);
        }
        let row = prefs
            .node
            .as_ref()
            .and_then(|id| prefs.nodes.get(id))
            .ok_or("wallet-not-connected")?;
        row.peer(self.network)
    }

    fn mode(&self, prefs: &Preferences) -> Mode {
        if self.local_peer.is_some() {
            return Mode::Authorized;
        }
        prefs
            .node
            .as_ref()
            .and_then(|id| prefs.nodes.get(id))
            .map_or(Mode::Authorized, |row| row.mode)
    }

    fn connect_peer(&self, peer: Peer, mode: Mode) -> RunResult<Client> {
        let traffic = (self.traffic_scope == Some((peer, mode))
            || (mode == Mode::Authorized
                && self
                    .authorized_source
                    .is_some_and(|source| source.actual == peer)))
        .then_some(&self.traffic);
        if mode.enabled() {
            return Client::connect_public_metered(peer, Service::WalletSync, traffic);
        }
        if let Some((saved, key)) = &self.local_peer
            && *saved == peer
        {
            return Client::connect_metered(peer, key, Service::Wallet, traffic);
        }
        let key = self.identity.as_ref().ok_or("connection-identity-locked")?;
        Client::connect_metered(peer, key, Service::Wallet, traffic)
    }

    fn client(&self, prefs: &Preferences) -> RunResult<Client> {
        let preferred = self.peer(prefs)?;
        let mode = self.mode(prefs);
        let peer = if mode == Mode::Authorized
            && let Some(source) = self.authorized_source
            && source.preferred == preferred
            && self.saved_peers(prefs)?.contains(&source.actual)
        {
            source.actual
        } else {
            preferred
        };
        self.connect_peer(peer, mode)
    }

    fn saved_peers(&self, prefs: &Preferences) -> RunResult<Vec<Peer>> {
        let preferred = self.peer(prefs)?;
        let mode = self.mode(prefs);
        let mut peers = vec![preferred];
        for row in prefs.nodes.values().filter(|row| row.mode == mode) {
            let candidate = row.peer(self.network)?;
            if peers
                .iter()
                .all(|peer| peer.id != candidate.id && peer.endpoint != candidate.endpoint)
            {
                peers.push(candidate);
            }
        }
        Ok(peers)
    }

    fn read_from_saved<T>(
        &mut self,
        prefs: &Preferences,
        mut read: impl FnMut(Peer, &mut Client) -> RunResult<(T, u32)>,
    ) -> RunResult<(Peer, T)> {
        let mode = self.mode(prefs);
        let mut peers = self.saved_peers(prefs)?;
        let preferred = peers.remove(0);
        let active = self
            .authorized_source
            .filter(|source| mode == Mode::Authorized && source.preferred == preferred);
        let mut candidates = vec![preferred];
        if let Some(source) = active
            && let Some(index) = peers.iter().position(|peer| *peer == source.actual)
        {
            candidates.insert(0, peers.remove(index));
        }
        if !peers.is_empty() {
            let available = peers.len();
            peers.rotate_left(self.fallback_cursor % available);
            let slots = crate::service_discovery::MAX_CONNECTIONS - candidates.len();
            self.fallback_cursor = (self.fallback_cursor + slots.min(available)) % available;
            candidates.extend(peers.into_iter().take(slots));
        }
        let mut failure = None;
        for peer in candidates {
            match self
                .connect_peer(peer, mode)
                .and_then(|mut client| read(peer, &mut client))
            {
                Ok((_, height))
                    if active
                        .is_some_and(|source| source.actual != peer && height < source.height) =>
                {
                    failure = Some("wallet-fallback-behind".into());
                }
                Ok((value, height)) => {
                    if mode == Mode::Authorized {
                        if active.is_some_and(|source| source.actual != peer) {
                            self.cancel_review();
                        }
                        self.authorized_source = Some(AuthorizedSource {
                            preferred,
                            actual: peer,
                            height,
                        });
                    }
                    return Ok((peer, value));
                }
                Err(error) if failure.is_none() => failure = Some(error),
                Err(_) => (),
            }
        }
        Err(failure.unwrap_or_else(|| "wallet-not-connected".into()))
    }

    fn node_action(&mut self, prefs: &Preferences, request: &Value, op: &str) -> RunResult<Value> {
        let id = text(request, "id")?;
        let row = prefs.nodes.get(id).ok_or("node-selection")?;
        let peer = row.peer(self.network)?;
        if matches!(op, "test-node" | "use-node") {
            let status = self.connect_peer(peer, row.mode)?.status()?;
            if op == "test-node" {
                return Ok(
                    json!({"state":"connected","network":self.network.name(),"endpoint":peer.endpoint.to_string(),"chain":{"height":status.height,"tip":hex::encode(status.tip)}}),
                );
            }
        }
        self.edit(prefs, |next| {
            match op {
                "use-node" => next.node = Some(id.to_owned()),
                "remove-node" => {
                    next.nodes.remove(id);
                    if next.node.as_deref() == Some(id) {
                        next.node = None;
                    }
                }
                "rename-node" => {
                    next.nodes.get_mut(id).ok_or("node-selection")?.name =
                        label(text(request, "name")?)?
                }
                _ => return Err("workspace-command".into()),
            }
            Ok(())
        })?;
        if op == "use-node" {
            self.local_peer = None;
            self.authorized_source = None;
            self.fallback_cursor = 0;
        }
        self.cancel_review();
        self.close_public_scan();
        let prefs = self.preferences()?;
        if op == "rename-node" {
            self.profile(&prefs)
        } else {
            self.profile_with_cached_balance(&prefs)
        }
    }

    fn node_status(&mut self, prefs: &Preferences) -> RunResult<Value> {
        let Ok(peer) = self.peer(prefs) else {
            return Ok(json!({"state":"unconfigured","network":self.network.name()}));
        };
        let endpoint = peer.endpoint.to_string();
        match self.read_from_saved(prefs, |_, client| {
            client.status().map(|status| (status, status.height))
        }) {
            Ok((active, status)) => {
                let mut node = self.connected_status(peer, active, status);
                let mode = self.mode(prefs);
                node["mode"] = json!(mode);
                if mode.enabled()
                    && let Some(sync) = &self.public_wallet
                    && let Some(identity) = self.scan_identity(prefs)
                    && self
                        .saved_peers(prefs)
                        .is_ok_and(|peers| sync.matches(mode, &peers, &identity))
                {
                    node["walletSync"] = sync.progress(status);
                }
                Ok(node)
            }
            Err(error) => Ok(
                json!({"state":"disconnected","endpoint":endpoint,"problem":public_error(&error.to_string()),"lastContact":self.last_contact}),
            ),
        }
    }

    fn connected_status(&mut self, preferred: Peer, peer: Peer, status: Status) -> Value {
        self.last_contact = Some(now());
        let local = self
            .local_peer
            .as_ref()
            .is_some_and(|(local, _)| *local == peer);
        let mut result = json!({"state":"connected","endpoint":peer.endpoint.to_string(),
            "preferredEndpoint":preferred.endpoint.to_string(),"usingFallback":preferred != peer,
            "nodeType":if local{"local"}else{"wallet"},"lastContact":self.last_contact,
            "network":self.network.name(),"chain":{"height":status.height,"tip":hex::encode(status.tip),"network":self.network.name()}});
        if self.traffic_scope.is_some() {
            let sample = self.rates.sample(&self.traffic);
            let mut traffic = traffic_reading(sample.aggregate);
            traffic["scope"] = json!("wallet");
            traffic["measurement"] = json!("encrypted-tcp");
            traffic["sampleMs"] = json!(sample.window.map(|window| window.as_millis()));
            traffic["endpoints"] = json!(
                sample
                    .endpoints
                    .iter()
                    .map(|(endpoint, reading)| {
                        let mut value = traffic_reading(*reading);
                        value["endpoint"] = json!(endpoint.to_string());
                        value
                    })
                    .collect::<Vec<_>>()
            );
            result["traffic"] = traffic;
        }
        result
    }

    fn scan_identity(&self, prefs: &Preferences) -> Option<ScanIdentity> {
        if let Some(selected) = &self.selected {
            return Some(ScanIdentity {
                wallet: selected.id.clone(),
                reference: selected.reference.clone(),
                owner: selected.wallet.owner(),
            });
        }
        prefs
            .wallet
            .as_ref()
            .and_then(|id| self.catalog_identity(prefs, id))
            .or_else(|| {
                if !prefs.sync_all() {
                    return None;
                }
                prefs
                    .names
                    .keys()
                    .find_map(|id| self.catalog_identity(prefs, id))
            })
    }

    fn catalog_identity(&self, prefs: &Preferences, id: &str) -> Option<ScanIdentity> {
        // The address is already public in the wallet catalog. Recheck the file
        // identity before using that address, without decrypting the wallet file.
        let row = prefs.names.get(id)?;
        if row.address.is_empty() || row.reference != reference(&self.read_wallet(prefs, id).ok()?)
        {
            return None;
        }
        Some(ScanIdentity {
            wallet: id.to_owned(),
            reference: row.reference.clone(),
            owner: crypto::decode_address(self.network, &row.address).ok()?,
        })
    }

    fn public_context(&mut self, prefs: &Preferences) -> RunResult<&mut PublicWallet> {
        let mode = self.mode(prefs);
        let identity = self.scan_identity(prefs).ok_or("wallet-scan-identity")?;
        let peers = self.saved_peers(prefs)?;
        if self.public_wallet.as_ref().is_none_or(|session| {
            !session.same_connection(mode, &peers)
                || (!prefs.sync_all() && session.identity() != &identity)
        }) {
            self.close_public_scan();
            self.public_wallet = Some(PublicWallet::new(
                self.network,
                mode,
                peers,
                identity,
                self.selected.as_ref().map(|wallet| &wallet.cache),
            )?);
        } else if let Some(session) = &mut self.public_wallet {
            session.select(identity);
        }
        let public = self
            .public_wallet
            .as_mut()
            .ok_or("wallet-scan-incomplete")?;
        if let Some(wallet) = &self.selected {
            public.attach_cache(&wallet.cache);
        }
        Ok(public)
    }

    fn refresh_public(&mut self, prefs: &Preferences, request: &Value) -> RunResult<Value> {
        // A cold locked session cannot authenticate the encrypted checkpoint.
        // Do not start a competing genesis scan for this foreground view.
        if request["lockedScan"] == true
            && request["follow"] == true
            && request["background"] != true
            && self.selected.is_none()
            && self.public_wallet.is_none()
            && let Some(identity) = self.scan_identity(prefs)
            && self
                .root
                .join(format!("{}.headers.cache", identity.wallet))
                .is_file()
        {
            let mut node = self.node_status(prefs)?;
            if node["state"] == "connected" {
                node["walletSync"] = json!({"complete":false,"problem":"wallet-checkpoint-locked"});
            }
            return Ok(json!({"node":node,"syncing":false,"catchingUp":false}));
        }
        let preferred = self.peer(prefs)?;
        let endpoint = preferred.endpoint.to_string();
        let traffic = self.traffic.clone();
        let opened = self.selected.is_some() && request["lockedScan"] != true;
        let follow = request["follow"] == true;
        let saved = (follow && prefs.sync_all()).then(|| {
            prefs
                .names
                .keys()
                .filter_map(|id| self.catalog_identity(prefs, id))
                .collect()
        });
        let public = self.public_context(prefs)?;
        if let Some(saved) = saved {
            public.set_background(saved);
        } else if !prefs.sync_all() {
            public.clear_background();
        }
        let (peer, status) = match public.follow(&traffic, follow, opened) {
            Ok(status) => status,
            Err(error) => {
                return Ok(json!({"node":{"state":"disconnected","endpoint":endpoint,
                "problem":public_error(&error.to_string()),"lastContact":self.last_contact}}));
            }
        };
        let mut node = self.connected_status(preferred, peer, status);
        let notice = request["notify"].as_bool().is_some_and(|enabled| {
            self.public_wallet
                .as_mut()
                .is_some_and(|scan| scan.transaction_notice(enabled))
        });
        if opened && let (Some(public), Some(wallet)) = (&mut self.public_wallet, &self.selected) {
            public.remember_checkpoint(&wallet.cache, status);
            public.remember_scan(&wallet.cache, false);
        }
        let public = self
            .public_wallet
            .as_ref()
            .ok_or("wallet-scan-incomplete")?;
        node["walletSync"] = public.progress(status);
        node["mode"] = json!(self.mode(prefs));
        if !opened {
            return Ok(
                json!({"node":node,"syncing":node["walletSync"]["complete"] == false,
                "catchingUp":public.catching_up(),"transactionNotice":notice}),
            );
        }
        if public.ready().is_err() {
            return Ok(
                json!({"node":node,"syncing":true,"catchingUp":public.catching_up(),"transactionNotice":notice}),
            );
        }
        let wallet = self.selected.as_ref().ok_or("wallet-locked")?;
        let outbox = self.outbox()?;
        let _guard = outbox.lock()?;
        let mut pending = outbox.load()?;
        if !pending.is_empty() {
            for row in public.scan.history(&public.headers)? {
                if let Some(payment) = pending.remove(&row.id) {
                    outbox.finish(&payment)?;
                }
            }
        }
        let revision = public.revision(&pending);
        let unchanged = request["known"].as_str() == Some(&revision);
        let view = if unchanged {
            None
        } else {
            Some(public.view(&wallet.wallet.address(), &pending)?)
        };
        self.remember_balance(view.as_ref());
        Ok(
            json!({"node":node,"view":view,"revision":revision,"unchanged":unchanged,"transactionNotice":notice}),
        )
    }

    fn refresh(&mut self, prefs: &Preferences, request: &Value) -> RunResult<Value> {
        if let Some(expected) = request["expectedWallet"].as_str()
            && prefs.wallet.as_deref() != Some(expected)
        {
            return Err("wallet-context-changed".into());
        }
        if let Some(expected) = request["expectedNode"].as_str()
            && !self
                .peer(prefs)
                .is_ok_and(|peer| hex::encode(peer.id) == expected)
        {
            return Err("wallet-context-changed".into());
        }
        if self.mode(prefs).enabled() && request["wallet"] == true {
            if self.peer(prefs).is_ok() && self.scan_identity(prefs).is_some() {
                return self.refresh_public(prefs, request);
            }
            self.close_public_scan();
            return Ok(json!({"node":self.node_status(prefs)?}));
        }
        let Some(selected) = self
            .selected
            .as_ref()
            .filter(|_| request["wallet"] == true && request["lockedScan"] != true)
        else {
            return Ok(json!({"node":self.node_status(prefs)?}));
        };
        let Ok(peer) = self.peer(prefs) else {
            return Ok(json!({"node":{"state":"unconfigured","network":self.network.name()}}));
        };
        let known = request["known"].as_str().map(digest).transpose()?;
        let last = self.authorized_source.map_or(peer, |source| source.actual);
        let owner = selected.wallet.owner();
        let address = selected.wallet.address();
        let watch =
            (request["notify"] == true).then(|| (selected.id.clone(), selected.reference.clone()));
        let outbox = self.outbox()?;
        let _guard = outbox.lock()?;
        let pending = outbox.load()?;
        match self.read_from_saved(prefs, |candidate, client| {
            let mut snapshot =
                client.wallet_snapshot(&owner, known.filter(|_| candidate == last))?;
            let mut missing = Vec::new();
            let mut local = Vec::new();
            let mut confirmed = Vec::new();
            if let Some((balance, page)) = &mut snapshot.changed {
                for (id, payment) in &pending {
                    if let Some(row) = page.entries.iter().find(|row| row.id == *id) {
                        if row.height > 0 {
                            confirmed.push(payment);
                        }
                    } else {
                        match client.transaction_status(id)? {
                            TransactionStatus::Confirmed(_) => confirmed.push(payment),
                            TransactionStatus::Unknown => missing.push(payment),
                            TransactionStatus::Pending => {
                                // A payment outside the node's recent page is still
                                // pending. Its reserved inputs are absent from coins().
                                let mut row = pending_outside_page(client, payment, owner);
                                row["status"] = json!("pending");
                                local.push(row);
                            }
                        }
                    }
                }
                if !pending.is_empty() {
                    // Node coin selection already excludes mempool reservations.
                    // Reserve only the additional inputs that it still offers.
                    let (tip, coins) = client.coins(&owner)?;
                    if tip != snapshot.status {
                        return Err("wallet-tip-changed".into());
                    }
                    let available = coins
                        .iter()
                        .map(|coin| (coin.point, coin.amount))
                        .collect::<BTreeMap<_, _>>();
                    for payment in missing {
                        if let Some(row) = unreported_payment(payment, owner, &available)? {
                            local.push(row);
                        }
                    }
                    local.sort_unstable_by_key(|row| std::cmp::Reverse(row["time"].as_u64()));
                    let reserved = outbox::reserved(&pending);
                    for coin in coins.iter().filter(|coin| reserved.contains(&coin.point)) {
                        balance.spendable = balance
                            .spendable
                            .checked_sub(coin.amount)
                            .ok_or("wallet-reservation-range")?;
                        balance.reserved =
                            crate::transaction::add_amount(balance.reserved, coin.amount)?;
                    }
                }
            }
            let height = snapshot.status.height;
            Ok(((snapshot, local, confirmed), height))
        }) {
            Ok((active, (snapshot, local, confirmed))) => {
                // A failing or behind fallback must never clear reservations.
                for payment in confirmed {
                    outbox.finish(payment)?;
                }
                let revision = hex::encode(snapshot.revision);
                let mut notice = false;
                if let Some((id, reference)) = watch {
                    let height = snapshot.status.height;
                    if let Some(cursor) = &mut self.notice_cursor
                        && cursor.0 == active
                        && cursor.1 == id
                        && cursor.2 == reference
                    {
                        notice = snapshot.changed.as_ref().is_some_and(|(_, page)| {
                            page.entries
                                .iter()
                                .any(|row| !row.coinbase && row.height > cursor.3)
                        });
                        cursor.3 = cursor.3.max(height);
                    } else {
                        self.notice_cursor = Some((active, id, reference, height));
                    }
                } else if request["notify"] == false {
                    self.notice_cursor = None;
                }
                let view = snapshot.changed.map(|(balance, page)| {
                    let mut view = wallet_view_data(&address, self.network, balance, &page);
                    if let Some(rows) = view["history"]["entries"].as_array_mut() {
                        for row in rows.iter_mut() {
                            if row["height"] == 0
                                && row["txid"]
                                    .as_str()
                                    .and_then(|id| digest(id).ok())
                                    .is_some_and(|id| pending.contains_key(&id))
                            {
                                row["local"] = json!(true);
                            }
                        }
                        rows.splice(0..0, local);
                    }
                    view
                });
                let node = self.connected_status(peer, active, snapshot.status);
                self.remember_balance(view.as_ref());
                Ok(
                    json!({"node":node,"view":view,"revision":revision,"unchanged":view.is_none(),"transactionNotice":notice}),
                )
            }
            Err(error) => Ok(
                json!({"node":{"state":"disconnected","endpoint":peer.endpoint.to_string(),"problem":public_error(&error.to_string()),"lastContact":self.last_contact}}),
            ),
        }
    }

    fn wallet_view(&mut self, prefs: &Preferences) -> RunResult<Value> {
        self.selected.as_ref().ok_or("wallet-locked")?;
        let mut result = self.refresh(prefs, &json!({"wallet":true}))?;
        if result["view"].is_object() {
            return Ok(result["view"].take());
        }
        Err(result["node"]["problem"]
            .as_str()
            .unwrap_or("wallet-scan-incomplete")
            .to_owned()
            .into())
    }

    fn remember_balance(&mut self, view: Option<&Value>) {
        if let (Some(wallet), Some(view)) = (&mut self.selected, view) {
            wallet.cache.remember_balance(view);
        }
    }

    fn profile_with_cached_balance(&self, prefs: &Preferences) -> RunResult<Value> {
        let mut profile = self.profile(prefs)?;
        if let Some(balance) = self
            .selected
            .as_ref()
            .and_then(|wallet| wallet.cache.balance())
        {
            profile["cachedView"] = balance.clone();
        }
        Ok(profile)
    }

    fn payment_plan(&self, request: &Value, preview: bool) -> RunResult<payment::Plan> {
        let address = text(request, "address")?;
        let amount = requested_amount(text(request, "amount")?)?;
        let recipient = if preview && amount.is_none() && request["additional"].is_null() {
            [0; 64]
        } else {
            crypto::decode_address(self.network, address)?
        };
        let mut plan = payment::Plan::single(recipient, amount);
        if !request["additional"].is_null() {
            let items = request["additional"]
                .as_array()
                .ok_or("payment-recipients")?;
            if items.is_empty()
                || items.len() >= crate::transaction::MAX_OUTPUTS
                || amount.is_none()
            {
                return Err("payment-recipients".into());
            }
            for item in items {
                plan.additional.push(crate::transaction::Output {
                    owner: crypto::decode_address(self.network, text(item, "address")?)?,
                    amount: crate::wallet_client::amount(text(item, "amount")?)?,
                });
            }
        }
        Ok(plan)
    }

    fn preview_fees(&self, prefs: &Preferences, request: &Value) -> RunResult<Value> {
        let owner = self
            .selected
            .as_ref()
            .ok_or("wallet-locked")?
            .wallet
            .owner();
        let valid = self.payment_plan(request, true).ok();
        let coins = if valid.is_some() && self.mode(prefs).enabled() {
            let state = self
                .public_wallet
                .as_ref()
                .ok_or("wallet-scan-incomplete")?;
            state.ready()?;
            let mut reserved = outbox::reserved(&self.pending()?);
            reserved.extend(&state.reserved);
            state
                .scan
                .spendable_coins_excluding(&state.headers, &reserved)?
        } else if valid.is_some() {
            let reserved = outbox::reserved(&self.pending()?);
            self.client(prefs)?
                .coins(&owner)?
                .1
                .into_iter()
                .filter(|coin| !reserved.contains(&coin.point))
                .collect()
        } else {
            Vec::new()
        };
        let mut options = BTreeMap::new();
        for name in ["economy", "standard", "priority", "custom"] {
            let Ok(price) = price_for(request, name) else {
                continue;
            };
            let (amount, fee, inputs) = match &valid {
                None => (None, payment::quoted_fee(price, 1, 2).ok(), None),
                Some(plan) => match plan.quote(&coins, price) {
                    Ok((count, value, fee, _)) => (Some(value), Some(fee), Some(count)),
                    Err(_) => (None, None, None),
                },
            };
            let total = amount
                .zip(fee)
                .and_then(|(value, fee)| value.checked_add(fee));
            options.insert(
                name,
                json!({
                    "amount": amount.map(|value| value.to_string()),
                    "fee": fee.map(|value| value.to_string()),
                    "total": total.map(|value| value.to_string()),
                    "inputs": inputs,
                    "example": valid.is_none()
                }),
            );
        }
        Ok(json!({"options":options}))
    }

    fn review(&mut self, prefs: &Preferences, request: &Value) -> RunResult<Value> {
        self.cancel_review();
        let mut reserved = outbox::reserved(&self.pending()?);
        let address = text(request, "address")?;
        let plan = self.payment_plan(request, false)?;
        let maximum = plan.amount.is_none();
        let mut recipients =
            vec![json!({"address":address,"amount":plan.amount.unwrap_or_default().to_string()})];
        for output in &plan.additional {
            recipients.push(json!({"address":crypto::address(self.network,&output.owner),"amount":output.amount.to_string()}));
        }
        let price = if let Some(fee) = request.get("fee").and_then(Value::as_str) {
            Price::Fee(fee.parse()?)
        } else {
            price_for(
                request,
                request["feePriority"].as_str().unwrap_or("standard"),
            )?
        };
        let Review {
            amount,
            fee,
            total,
            input_count,
            ..
        } = if self.mode(prefs).enabled() {
            let sender = self
                .selected
                .as_ref()
                .ok_or("wallet-locked")?
                .wallet
                .owner();
            let state = self
                .public_wallet
                .as_mut()
                .ok_or("wallet-scan-incomplete")?;
            state.ready()?;
            reserved.extend(&state.reserved);
            let draft = state.scan.prepare_priced_excluding(
                &state.headers,
                sender,
                plan,
                price,
                &reserved,
            )?;
            let details = draft.review();
            state.draft = Some(draft);
            details
        } else {
            let mut client = self.client(prefs)?;
            self.selected
                .as_mut()
                .ok_or("wallet-locked")?
                .wallet
                .review_excluding(&mut client, plan, price, &reserved)?
        };
        if maximum {
            recipients[0]["amount"] = json!(amount.to_string());
        }
        let approval = random_id()?;
        self.review = Some((approval.clone(), Instant::now()));
        Ok(
            json!({"approval":approval,"address":address,"recipients":recipients,"amount":amount.to_string(),"maximum":maximum,"fee":fee.to_string(),"total":total.to_string(),"inputs":input_count}),
        )
    }

    fn send(&mut self, prefs: &Preferences, request: &Value, password: &[u8]) -> RunResult<Value> {
        let approval = text(request, "approval")?;
        if !self.review.take().is_some_and(|(token, time)| {
            token == approval && time.elapsed() < Duration::from_secs(120)
        }) {
            self.cancel_review();
            return Err("payment-review-expired".into());
        }
        let id = prefs.wallet.as_deref().ok_or("wallet-selection")?;
        let _wallet_guard = wallet_file::mutation_lock(&self.path(prefs, id)?)?;
        let outbox = self.outbox()?;
        let _guard = outbox.lock()?;
        let pending = outbox.load()?;
        let mut reserved = outbox::reserved(&pending);
        let bytes = self.read_wallet(prefs, id)?;
        let mode = self.mode(prefs);
        let state = self.selected.as_mut().ok_or("wallet-locked")?;
        if state.reference != reference(&bytes) {
            return Err("wallet-file-changed".into());
        }
        drop(Recovery::open(self.network, &bytes, password)?);
        if mode.enabled() {
            let traffic = self.traffic.clone();
            let (_, _, mut clients) = self.public_context(prefs)?.sync(&traffic)?;
            let public = self
                .public_wallet
                .as_mut()
                .ok_or("wallet-scan-incomplete")?;
            public.ready()?;
            let draft = public.draft.take().ok_or("payment-review-required")?;
            reserved.extend(&public.reserved);
            if draft.conflicts_with(&reserved) {
                return Err("wallet-payment-context-changed".into());
            }
            let state = self.selected.as_ref().ok_or("wallet-locked")?;
            let tx = state.wallet.authorize_local(draft, &public.headers)?;
            outbox.save(&pending, &tx)?;
            return Ok(submit_public(&mut clients, &tx));
        }
        let mut client = self.client(prefs)?;
        let state = self.selected.as_mut().ok_or("wallet-locked")?;
        let tx = state.wallet.sign_payment(&mut client, &reserved)?;
        outbox.save(&pending, &tx)?;
        Ok(submit_public(std::slice::from_mut(&mut client), &tx))
    }

    fn outbox(&self) -> RunResult<Outbox> {
        let wallet = self.selected.as_ref().ok_or("wallet-locked")?;
        Outbox::new(&self.root, self.network, &wallet.id, wallet.wallet.owner())
    }

    fn pending(&self) -> RunResult<Pending> {
        let outbox = self.outbox()?;
        let _guard = outbox.lock()?;
        outbox.load()
    }

    fn payment_status(
        &mut self,
        prefs: &Preferences,
        request: &Value,
        password: &[u8],
        rebroadcast: bool,
    ) -> RunResult<Value> {
        let id = digest(text(request, "txid")?)?;
        let wallet = prefs.wallet.as_deref().ok_or("wallet-selection")?;
        let outbox = self.outbox()?;
        let _guard = outbox.lock()?;
        let pending = outbox.load()?.remove(&id);
        if rebroadcast {
            drop(Recovery::open(
                self.network,
                &self.read_wallet(prefs, wallet)?,
                password,
            )?);
        }
        if self.mode(prefs).enabled() {
            let traffic = self.traffic.clone();
            let session = self.public_context(prefs)?;
            let mut clients = if rebroadcast {
                session.sync(&traffic)?.2
            } else {
                session.follow(&traffic, false, true)?;
                Vec::new()
            };
            session.ready()?;
            if let Some(row) = session
                .scan
                .history(&session.headers)?
                .iter()
                .find(|row| row.id == id)
            {
                if let Some(payment) = &pending {
                    outbox.finish(payment)?;
                }
                return Ok(
                    json!({"txid":hex::encode(id),"state":"confirmed","height":row.height,
                    "confirmations":session.headers.tip().height - row.height + 1,"time":row.timestamp}),
                );
            }
            if rebroadcast && !session.reported_pending(&id) {
                return Ok(submit_public(
                    &mut clients,
                    &pending.ok_or("payment-unavailable")?.tx,
                ));
            }
            let status = if session.reported_pending(&id) {
                "mempool"
            } else {
                "unknown"
            };
            return Ok(
                json!({"txid":hex::encode(id),"state":status,"height":null,"confirmations":0,
                "time":pending.as_ref().map(|p| p.time),"retryable":pending.is_some()}),
            );
        }
        let mut client = self.client(prefs)?;
        let status = client.transaction_status(&id)?;
        if let TransactionStatus::Confirmed(height) = status {
            if let Some(payment) = &pending {
                outbox.finish(payment)?;
            }
            return Ok(
                json!({"txid":hex::encode(id),"state":"confirmed","height":height,
                "confirmations":client.status()?.height.saturating_sub(height).saturating_add(1)}),
            );
        }
        if rebroadcast && status != TransactionStatus::Pending {
            return Ok(submit_public(
                std::slice::from_mut(&mut client),
                &pending.ok_or("payment-unavailable")?.tx,
            ));
        }
        let state = if status == TransactionStatus::Pending {
            "mempool"
        } else {
            "unknown"
        };
        Ok(
            json!({"txid":hex::encode(id),"state":state,"height":null,"confirmations":0,
            "time":pending.as_ref().map(|p|p.time),"retryable":pending.is_some()}),
        )
    }

    fn cancel_review(&mut self) {
        self.review = None;
        if let Some(state) = &mut self.public_wallet {
            state.draft = None;
        }
        if let Some(state) = &mut self.selected {
            state.wallet.cancel_review();
        }
    }

    fn change_wallet(&mut self, prefs: &Preferences) {
        if prefs.sync_all() {
            self.lock_for_scan();
        } else {
            self.lock();
        }
    }

    fn lock(&mut self) {
        self.review = None;
        self.close_public_scan();
        self.selected = None;
    }

    fn lock_for_scan(&mut self) {
        self.cancel_review();
        if let Some(scan) = &mut self.public_wallet {
            if let Some(wallet) = &self.selected {
                scan.flush_checkpoint(&wallet.cache);
                scan.remember_scan(&wallet.cache, true);
            }
            scan.lock();
        }
        self.selected = None;
    }

    fn close_public_scan(&mut self) {
        if let (Some(mut public), Some(wallet)) = (self.public_wallet.take(), &self.selected)
            && public.identity().wallet == wallet.id
            && public.identity().reference == wallet.reference
        {
            public.flush_checkpoint(&wallet.cache);
            public.remember_scan(&wallet.cache, true);
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.close_public_scan();
    }
}

fn traffic_reading(reading: Reading) -> Value {
    json!({
        "downloaded": reading.total.downloaded,
        "uploaded": reading.total.uploaded,
        "downRate": reading.per_second.map(|rate| rate.downloaded),
        "upRate": reading.per_second.map(|rate| rate.uploaded),
    })
}

// A signed payment may never have reached this node. Display its local
// debit only when all its inputs are still available in the same snapshot.
fn pending_outside_page(client: &mut Client, payment: &outbox::Payment, owner: Digest) -> Value {
    let inputs = &payment.tx.body().inputs;
    let mut available = BTreeMap::new();
    for chunk in inputs.chunks(node::HISTORY_PAGE) {
        let ids: Vec<_> = chunk.iter().map(|input| input.txid).collect();
        let Ok(bodies) = client.previous_bodies(&ids) else {
            break;
        };
        for (point, body) in chunk.iter().zip(bodies) {
            if let Some(output) = body.outputs.get(point.index as usize)
                && output.owner == owner
            {
                available.insert(*point, output.amount);
            }
        }
    }
    // A pruned node may no longer have the source blocks. Keep the ID and
    // status visible without inventing a debit or treating it as zero.
    unreported_payment(payment, owner, &available)
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            json!({"txid":hex::encode(payment.tx.id()),"net":null,"sent":true,"time":payment.time,
        "height":0,"confirmations":0,"coinbase":false,"local":true})
        })
}

fn unreported_payment(
    payment: &outbox::Payment,
    owner: Digest,
    available: &BTreeMap<crate::transaction::Outpoint, u64>,
) -> RunResult<Option<Value>> {
    let body = payment.tx.body();
    let mut inputs = 0;
    for point in &body.inputs {
        let Some(amount) = available.get(point) else {
            return Ok(None);
        };
        inputs = crate::transaction::add_amount(inputs, *amount)?;
    }
    let change = body
        .outputs
        .iter()
        .filter(|output| output.owner == owner)
        .try_fold(0, |sum, output| {
            crate::transaction::add_amount(sum, output.amount)
        })?;
    let net = i128::from(change) - i128::from(inputs);
    Ok(Some(
        json!({"txid":hex::encode(payment.tx.id()),"net":net.to_string(),
        "time":payment.time,"height":0,"confirmations":0,"coinbase":false,"status":"unknown","local":true}),
    ))
}

fn submit_public(clients: &mut [Client], tx: &Transaction) -> Value {
    let accepted = clients
        .iter_mut()
        .any(|client| client.submit_transaction(tx).is_ok());
    json!({"txid":hex::encode(tx.id()),"uncertain":!accepted,"state":if accepted {"mempool"}else{"unknown"}})
}

fn history(page: &HistoryPage, network: Network) -> Value {
    let rows:Vec<_>=page.entries.iter().map(|row| {
        let confirmations=if row.height==0{0}else{page.status.height-row.height+1};
        let status=if confirmations==0{"pending"}else if row.coinbase&&confirmations<network.maturity(){"immature"}else{"confirmed"};
        json!({"txid":hex::encode(row.id),"net":row.net.to_string(),"time":row.timestamp,"height":row.height,"confirmations":confirmations,"coinbase":row.coinbase,"status":status})
    }).collect();
    json!({"entries":rows,"tip":hex::encode(page.status.tip),"cursor":page.next.map(|(height,id)|format!("{height}:{}",hex::encode(id))),"pendingKnown":true,"pendingSupported":true})
}

fn wallet_view_data(
    address: &str,
    network: Network,
    balance: Balance,
    page: &HistoryPage,
) -> Value {
    json!({"address":address,"height":balance.status.height,"tip":hex::encode(balance.status.tip),"history":history(page,network),"balance":{"spendable":balance.spendable.to_string(),"immature":balance.immature.to_string(),"reserved":balance.reserved.to_string(),"unconfirmed":balance.incoming.to_string(),"confirmed":(balance.spendable+balance.immature+balance.reserved).to_string()}})
}

fn price_for(request: &Value, name: &str) -> RunResult<Price> {
    Ok(Price::Rate(match name {
        "economy" => 1,
        "standard" => 2,
        "priority" => 4,
        "custom" if request.get("feeRateCrn").is_some() => {
            if request.get("feeRate").is_some() {
                return Err("fee-rate-format".into());
            }
            let rate = amount(text(request, "feeRateCrn")?).map_err(|_| "fee-rate-format")?;
            if rate > 100_000_000 {
                return Err("fee-rate-range".into());
            }
            rate
        }
        "custom" => text(request, "feeRate")?
            .parse()
            .map_err(|_| "fee-rate-format")?,
        _ => return Err("fee-priority".into()),
    }))
}

#[test]
fn custom_crn_rates_use_exact_grains_and_reject_ambiguous_units() {
    for (rate, expected) in [
        ("0.00000001", 1),
        ("0.125", 12_500_000),
        ("1.00", 100_000_000),
    ] {
        assert!(
            matches!(price_for(&json!({"feeRateCrn": rate}), "custom"), Ok(Price::Rate(v)) if v == expected)
        );
    }
    for rate in ["0", "0.000000001", "1.00000001", "-1", "1e-8", ""] {
        assert!(price_for(&json!({"feeRateCrn": rate}), "custom").is_err());
    }
    assert!(price_for(&json!({"feeRateCrn":"0.1","feeRate":"1"}), "custom").is_err());
    assert!(matches!(
        price_for(&json!({"feeRate":"10"}), "custom"),
        Ok(Price::Rate(10))
    ));
}

fn requested_amount(text: &str) -> RunResult<Option<u64>> {
    if matches!(text, "maximum" | "max") {
        Ok(None)
    } else {
        Ok(Some(amount(text)?))
    }
}

fn filename(value: &str) -> bool {
    value.len() <= 112
        && (value.ends_with(".wallet") || value.ends_with(".cpw"))
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn text<'a>(value: &'a Value, field: &str) -> RunResult<&'a str> {
    let value = value[field].as_str().ok_or("request-field")?;
    if value.len() > 4096 {
        return Err("request-field".into());
    }
    Ok(value)
}

fn label(value: &str) -> RunResult<String> {
    let value = value.trim();
    if !(1..=48).contains(&value.chars().count()) || value.chars().any(char::is_control) {
        return Err("name-length-or-character".into());
    }
    Ok(value.to_owned())
}

fn random_id() -> RunResult<String> {
    let mut bytes = [0; 16];
    getrandom::getrandom(&mut bytes).map_err(|_| "os-entropy")?;
    Ok(hex::encode(bytes))
}

fn digest(value: &str) -> RunResult<Digest> {
    if value.len() != 128
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("node-identity".into());
    }
    let mut bytes = [0; 64];
    hex::decode_to_slice(value, &mut bytes)?;
    Ok(bytes)
}

fn reference(bytes: &[u8]) -> String {
    hex::encode(crypto::hash(17, &[bytes]))
}

fn bounded(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("file-type"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::other("file-size"));
    }
    Ok(bytes)
}

fn recipient_label(value: &str) -> RunResult<String> {
    let name = label(value)?;
    if name
        .chars()
        .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return Err("name-length-or-character".into());
    }
    Ok(name)
}

fn check_preferences(network: Network, prefs: &Preferences) -> RunResult<()> {
    if prefs.names.len() > MAX_CATALOG
        || prefs.nodes.len() > MAX_CATALOG
        || prefs.recipients.len() > MAX_CATALOG
    {
        return Err("settings-limit".into());
    }
    for (address, name) in &prefs.recipients {
        crypto::decode_address(network, address)?;
        recipient_label(name)?;
    }
    let mut endpoints = std::collections::BTreeSet::new();
    for (id, node) in &prefs.nodes {
        label(&node.name)?;
        let peer = node.peer(network)?;
        if peer.id != digest(id)? || peer.id == [0; 64] || !endpoints.insert(peer.endpoint) {
            return Err("node-identity".into());
        }
    }
    Ok(())
}

pub fn amount(text: &str) -> RunResult<u64> {
    let (whole, decimal) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || whole.len() > 8
        || decimal.len() > 8
        || !whole
            .bytes()
            .chain(decimal.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err("amount-format".into());
    }
    let mut result = whole.parse::<u64>()? * 100_000_000;
    if !decimal.is_empty() {
        result += decimal.parse::<u64>()? * 10u64.pow(8 - decimal.len() as u32);
    }
    if result == 0 || result > crate::MAX_MONEY {
        return Err("amount-range".into());
    }
    Ok(result)
}

pub fn public_error(error: &str) -> &str {
    if !error.is_empty()
        && error.len() <= 72
        && error
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        error
    } else {
        "wallet-operation-failed"
    }
}
