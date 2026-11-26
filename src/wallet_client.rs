//! Wallet workspace operations shared by native clients. The ledger and signing stay in the core.
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    RunResult,
    consensus::Network,
    now,
    phone::{self, PhoneClient},
    phone_wallet::MobileWallet,
    rpc::{self, Endpoint},
    store, wallet, wire,
};

const MAX_INDEX: usize = 4 * 1024 * 1024;
const MAX_WALLETS: usize = 32;
const MAX_NODES: usize = 12;
const OLD_WALLET: &str = "existing";
const OLD_NODE: &str = "previous";
const DESKTOP_NODE: &str = "desktop";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WalletRow {
    id: String,
    name: String,
    path: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeRow {
    id: String,
    name: String,
    endpoint: String,
    local: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    revision: u32,
    selected: Option<String>,
    wallet: Vec<WalletRow>,
    connected: Option<String>,
    nodes: Vec<NodeRow>,
}

#[derive(Serialize)]
struct Notice {
    id: u64,
    time: u64,
    level: &'static str,
    title: &'static str,
    read: bool,
}

pub struct Workspace {
    base: PathBuf,
    root: PathBuf,
    local: bool,
    net: Network,
    index: Index,
    wallet: MobileWallet,
    latest_contact: Option<u64>,
    pending_check: Option<String>,
    notices: VecDeque<Notice>,
    next_notice: u64,
}

impl Workspace {
    pub fn open(base: &Path, network: &str, desktop: bool) -> RunResult<Self> {
        let net = Network::named(network)?;
        let root = base.join(net.storage_name());
        store::private_directory(&root)?;
        let mut wallet = MobileWallet::open(base, network)?;
        wallet.track_broadcast();
        let index = match read_index(&root)? {
            Some(index) => index,
            None => old_index(&root, net, desktop)?,
        };
        validate_index(&index, &root, desktop)?;
        let mut workspace = Self {
            base: base.to_path_buf(),
            root,
            local: desktop,
            net,
            index,
            wallet,
            latest_contact: None,
            pending_check: None,
            notices: VecDeque::new(),
            next_notice: 1,
        };
        workspace.refresh_selected_wallet()?;
        let _ = workspace.connect_current();
        Ok(workspace)
    }

    fn refresh_selected_wallet(&mut self) -> RunResult<()> {
        let path = self
            .active_wallet()
            .map(|row| decode_path(&row.path))
            .transpose()?;
        let snapshot = self.active_wallet().map_or_else(
            || self.root.join(".no-wallet-view"),
            |row| self.root.join(format!("view-{}.cache", row.id)),
        );
        self.wallet.select_file(
            path.unwrap_or_else(|| self.root.join(".no-selected-wallet")),
            snapshot,
        );
        self.pending_check = None;
        Ok(())
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("client-workspace-v1.json")
    }

    fn commit(&mut self, mut next: Index) -> RunResult<()> {
        validate_index(&next, &self.root, self.local)?;
        let guard = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("client-workspace.lock"))?;
        guard.try_lock().map_err(|_| "workspace-busy")?;
        let revision = read_index(&self.root)?.map_or(0, |index| index.revision);
        if self.index.revision != revision {
            return Err("workspace-reopen".into());
        }
        next.revision = revision.checked_add(1).ok_or("workspace-revision")?;
        let raw = serde_json::to_vec(&next)?;
        if raw.len() > MAX_INDEX {
            return Err("workspace-size".into());
        }
        store::replace_private(&self.index_path(), &raw)?;
        self.index = next;
        Ok(())
    }

    fn active_wallet(&self) -> Option<&WalletRow> {
        let id = self.index.selected.as_deref()?;
        self.index.wallet.iter().find(|w| w.id == id)
    }

    fn active_node(&self) -> Option<&NodeRow> {
        let id = self.index.connected.as_deref()?;
        self.index.nodes.iter().find(|node| node.id == id)
    }

    fn active_path(&self) -> RunResult<PathBuf> {
        decode_path(&self.active_wallet().ok_or("wallet-not-selected")?.path)
    }

    fn connect_current(&mut self) -> RunResult<()> {
        let Some(node) = self.active_node().cloned() else {
            self.wallet.select_connection(None, None);
            return Ok(());
        };
        let address = Some(node.endpoint.clone());
        self.wallet.select_connection(None, address.clone());
        let endpoint = self.endpoint_for(&node)?;
        self.wallet.select_connection(Some(endpoint), address);
        Ok(())
    }

    fn endpoint_for(&self, node: &NodeRow) -> RunResult<Endpoint> {
        if let Some(path) = &node.local {
            Endpoint::for_profile(&decode_path(path)?, self.net)
        } else {
            Ok(Endpoint::phone(PhoneClient::open(
                &node_path(&self.root, &node.id),
                self.net,
            )?))
        }
    }

    fn check_local_node(&mut self, node: &NodeRow) -> RunResult<Value> {
        // A saved profile can start after the wallet opens or rotate credentials on restart.
        match self.endpoint_for(node) {
            Ok(endpoint) => {
                self.wallet.refresh_local_connection(Some(endpoint));
                self.wallet.check_node()
            }
            Err(error) => {
                self.wallet.refresh_local_connection(None);
                Err(error)
            }
        }
    }

    fn wallet_info(&mut self) -> RunResult<Value> {
        let state = self.wallet.dispatch(br#"{"op":"wallet"}"#, &[])?;
        let current = self.active_wallet();
        let available = current.is_some() && state["hasWallet"] == true;
        if current.is_some() && state["hasWallet"] != true {
            return Err("wallet-file-missing".into());
        }
        let wallets: Vec<_> = self.index.wallet.iter().map(|w| {
            json!({"id":w.id,"name":w.name,"active":self.index.selected.as_ref()==Some(&w.id),"type":"Encrypted"})
        }).collect();
        let nodes: Vec<_> = self.index.nodes.iter().map(|n|
            json!({"id":n.id,"name":n.name,"endpoint":n.endpoint,"active":self.index.connected.as_ref()==Some(&n.id),"local":n.local.is_some()})
        ).collect();
        Ok(json!({
            "network":self.net.name(),"hasWallet":available,"locked":state["locked"],
            "address":state["address"],"endpoint":state["endpoint"],"wallets":wallets,
            "name":current.map(|w| &w.name),"walletId":current.map(|w| &w.id),
            "nodes":nodes,"lastContact":self.latest_contact,
            "uncertain":self.pending_check.as_ref().filter(|_| self.wallet.unlocked()),
        }))
    }

    fn note(&mut self, level: &'static str, title: &'static str) {
        if self.notices.len() == 40 {
            self.notices.pop_back();
        }
        self.notices.push_front(Notice {
            id: self.next_notice,
            time: now(),
            level,
            title,
            read: false,
        });
        self.next_notice = self.next_notice.wrapping_add(1);
    }

    fn register_wallet(&mut self, id: String, name: String, file: &Path) -> RunResult<Value> {
        let path = encode_path(file)?;
        let mut updated = self.index.clone();
        if updated.wallet.len() == MAX_WALLETS {
            return Err("wallet-list-full".into());
        }
        if updated.wallet.iter().any(|row| path == row.path) {
            return Err("wallet-already-listed".into());
        }
        updated.selected = Some(id.clone());
        updated.wallet.push(WalletRow { id, name, path });
        self.commit(updated)?;
        self.refresh_selected_wallet()?;
        self.wallet_info()
    }

    fn create_or_restore(
        &mut self,
        name: String,
        envelope: Option<&[u8]>,
        password: &[u8],
    ) -> RunResult<Value> {
        let id = new_id()?;
        let directory = self.root.join("wallets");
        store::private_directory(&directory)?;
        let file = directory.join(format!("{id}.wallet"));
        if let Some(bytes) = envelope {
            wallet::restore_bytes(bytes, &file, self.net, password)?;
        } else {
            wallet::create(&file, self.net, password)?;
        }
        match self.register_wallet(id, name, &file) {
            Ok(info) => Ok(info),
            Err(error) => {
                // The new file is a valid recovery copy. Leaving it in place covers an
                // interrupted metadata update without removing any recoverable wallet.
                if self
                    .index
                    .wallet
                    .iter()
                    .all(|w| decode_path(&w.path).ok().as_ref() != Some(&file))
                {
                    return Err("wallet-saved-list-failed".into());
                }
                Err(error)
            }
        }
    }

    pub fn open_file(&mut self, name: &str, file: &Path, password: &[u8]) -> RunResult<Value> {
        if !self.local || !file.is_absolute() {
            return Err("wallet-open-file-unavailable".into());
        }
        let name = label(name)?;
        let path = encode_path(file)?;
        drop(wallet::unlock(file, self.net, password)?);
        if let Some(id) = self
            .index
            .wallet
            .iter()
            .find(|w| w.path == path)
            .map(|w| w.id.clone())
        {
            let mut updated = self.index.clone();
            updated.selected = Some(id);
            self.commit(updated)?;
            self.refresh_selected_wallet()?;
            return self.wallet_info();
        }
        self.register_wallet(new_id()?, name, file)
    }

    pub fn attach_local(&mut self, name: &str, profile: &Path) -> RunResult<Value> {
        if !self.local || !profile.is_absolute() {
            return Err("node-local-unavailable".into());
        }
        let name = label(name)?;
        let endpoint = Endpoint::for_profile(profile, self.net)?;
        endpoint.call("status", json!({}))?;
        let mut updated = self.index.clone();
        let row = local_row(&mut updated, name.clone(), profile)?;
        row.name = name;
        let id = row.id.clone();
        updated.connected = Some(id);
        self.commit(updated)?;
        self.wallet
            .select_connection(Some(endpoint), Some("Local node".into()));
        self.latest_contact = Some(now());
        self.note("success", "Local node connected");
        self.wallet_info()
    }

    /// Remember an existing local database without connecting to it or changing selection.
    pub fn save_local(&mut self, name: &str, profile: &Path) -> RunResult<Value> {
        if !self.local || !profile.is_absolute() {
            return Err("node-local-unavailable".into());
        }
        if !profile.join("chain.redb").is_file() {
            return Err("node-profile-missing".into());
        }
        let mut updated = self.index.clone();
        local_row(&mut updated, label(name)?, profile)?;
        if updated.nodes.len() != self.index.nodes.len() {
            self.commit(updated)?;
        }
        self.wallet_info()
    }

    /// Update the saved label without contacting the node or changing selection.
    pub fn rename_node(&mut self, id: &str, name: &str) -> RunResult<String> {
        let name = label(name)?;
        let mut updated = self.index.clone();
        let row = updated
            .nodes
            .iter_mut()
            .find(|node| node.id == id)
            .ok_or("node-selection")?;
        if row.name != name {
            row.name = name.clone();
            self.commit(updated)?;
        }
        Ok(name)
    }

    pub fn local_endpoint(&self) -> RunResult<Endpoint> {
        let node = self
            .active_node()
            .filter(|node| self.local && node.local.is_some())
            .ok_or("node-local-unavailable")?;
        self.endpoint_for(node)
    }

    pub fn network(&self) -> Network {
        self.net
    }

    pub fn local_profile(&self, id: &str) -> RunResult<PathBuf> {
        let row = self.index.nodes.iter().find(|node| node.id == id);
        let path = row
            .and_then(|node| node.local.as_ref())
            .filter(|_| self.local)
            .ok_or("node-local-unavailable")?;
        decode_path(path)
    }

    pub fn select_local_profiles(&mut self) {
        if self.active_node().is_some_and(|row| row.local.is_none()) {
            self.index.connected = self
                .index
                .nodes
                .iter()
                .find(|row| row.local.is_some())
                .map(|row| row.id.clone());
            let _ = self.connect_current();
        }
    }

    pub fn stop_local_node(&mut self, id: &str) -> RunResult<Value> {
        let profile = self.local_profile(id)?;
        rpc::stop_profile(&profile, self.net)?;
        if self.index.connected.as_deref() == Some(id) {
            self.wallet.refresh_local_connection(None);
        }
        self.wallet_info()
    }

    pub fn saved_local_states(&self) -> Value {
        let mut states = serde_json::Map::new();
        for row in &self.index.nodes {
            let Some(path) = row.local.as_ref().and_then(|path| decode_path(path).ok()) else {
                continue;
            };
            let state = local_node_state(&path, self.net);
            states.insert(row.id.clone(), json!(state));
        }
        Value::Object(states)
    }

    /// List local profiles across networks without opening their wallet sessions.
    pub fn local_node_catalog(&self) -> Value {
        let mut nodes = Vec::new();
        let mut unavailable = Vec::new();
        for network in ["mainnet", "testnet", "regtest"] {
            let net = Network::named(network).expect("supported network");
            let index;
            let current = self.net.id == net.id;
            let view = if current {
                &self.index
            } else {
                let root = self.base.join(net.storage_name());
                match read_index(&root).and_then(|index| {
                    index.map_or_else(
                        || {
                            let mut fallback = Index::default();
                            let profile = root.join("node-v2");
                            if profile.join("chain.redb").is_file() {
                                fallback.nodes.push(default_local_node(&profile)?);
                            }
                            Ok(fallback)
                        },
                        Ok,
                    )
                }) {
                    Ok(saved) => index = saved,
                    Err(_) => {
                        unavailable.push(network);
                        continue;
                    }
                }
                &index
            };
            for row in &view.nodes {
                let Some(path) = row.local.as_ref().and_then(|path| decode_path(path).ok()) else {
                    continue;
                };
                let bytes = path
                    .join("chain.redb")
                    .metadata()
                    .ok()
                    .map(|meta| meta.len());
                if row.id == DESKTOP_NODE && bytes.is_none() {
                    continue;
                }
                nodes.push(json!({
                    "id":row.id,"name":row.name,"network":network,"bytes":bytes,
                    "folder":path.to_string_lossy(),"state":local_node_state(&path, net),
                    "active":current && view.connected.as_ref() == Some(&row.id),
                }));
            }
        }
        json!({"nodes":nodes,"unavailable":unavailable})
    }

    pub fn local_node_details(&self, id: &str) -> RunResult<Value> {
        let profile = self.local_profile(id)?;
        let row = self
            .index
            .nodes
            .iter()
            .find(|row| row.id == id)
            .ok_or("node-selection")?;
        let state = local_node_state(&profile, self.net);
        let chain = if state == "running" {
            Endpoint::for_profile(&profile, self.net)
                .and_then(|endpoint| endpoint.call("status", json!({})))
                .ok()
        } else {
            None
        };
        Ok(json!({
            "name":row.name,"network":self.net.name(),"state":state,
            "folder":profile.to_string_lossy(),"chain":chain,
            "bytes":profile.join("chain.redb").metadata().ok().map(|meta| meta.len()),
        }))
    }

    pub fn execute(&mut self, request: Value, password: &[u8]) -> RunResult<Value> {
        if password.len() > 1024 {
            return Err("wallet-password-size".into());
        }
        let operation = wire::text(&request, "op")?;
        match operation {
            "workspace" => {
                wire::fields(&request, &["op"])?;
                self.wallet_info()
            }
            "switch-network" => {
                wire::fields(&request, &["op", "network"])?;
                self.wallet.cancel_review();
                let state = Self::open(&self.base, wire::text(&request, "network")?, self.local)?;
                *self = state;
                self.wallet_info()
            }
            "create-wallet" | "restore-wallet" => {
                let name = label(wire::text(&request, "name")?)?;
                let envelope = if operation == "restore-wallet" {
                    wire::fields(&request, &["op", "name", "envelope"])?;
                    let text = wire::text(&request, "envelope")?;
                    if text.len() > 5500 {
                        return Err("wallet-size".into());
                    }
                    Some(STANDARD.decode(text).map_err(|_| "wallet-backup-format")?)
                } else {
                    wire::fields(&request, &["op", "name"])?;
                    None
                };
                let info = self.create_or_restore(name, envelope.as_deref(), password)?;
                self.note(
                    "success",
                    if operation == "restore-wallet" {
                        "Wallet restored"
                    } else {
                        "Wallet created"
                    },
                );
                Ok(info)
            }
            "select-wallet" | "rename-wallet" | "remove-wallet" => {
                let id = wire::text(&request, "id")?;
                let mut updated = self.index.clone();
                let row = updated
                    .wallet
                    .iter_mut()
                    .find(|w| w.id == id)
                    .ok_or("wallet-selection")?;
                match operation {
                    "rename-wallet" => {
                        wire::fields(&request, &["op", "id", "name"])?;
                        row.name = label(wire::text(&request, "name")?)?;
                    }
                    "remove-wallet" => {
                        wire::fields(&request, &["op", "id"])?;
                        drop(wallet::unlock(
                            &decode_path(&row.path)?,
                            self.net,
                            password,
                        )?);
                        updated.wallet.retain(|w| w.id != id);
                        if updated.selected.as_deref() == Some(id) {
                            updated.selected = updated.wallet.first().map(|w| w.id.clone());
                        }
                    }
                    _ => {
                        wire::fields(&request, &["op", "id"])?;
                        updated.selected = Some(id.to_owned());
                    }
                }
                self.commit(updated)?;
                if operation == "remove-wallet" {
                    let _ = fs::remove_file(self.root.join(format!("view-{id}.cache")));
                }
                if operation != "rename-wallet" {
                    self.refresh_selected_wallet()?;
                } else {
                    self.note("success", "Wallet name saved");
                }
                self.wallet_info()
            }
            "lock" | "unlock" => {
                let mut state = self.forward(&request, password)?;
                if operation == "unlock" {
                    match self.wallet.pending_broadcast() {
                        Ok(id) => self.pending_check = id,
                        Err(error) => {
                            let _ = self.wallet.dispatch(br#"{"op":"lock"}"#, &[]);
                            return Err(error);
                        }
                    }
                } else {
                    self.pending_check = None;
                }
                let mut info = self.wallet_info()?;
                if let Some(snapshot) = state.get_mut("cachedView") {
                    info["cachedView"] = snapshot.take();
                }
                Ok(info)
            }
            "backup" => {
                drop(wallet::unlock(&self.active_path()?, self.net, password)?);
                self.forward(&request, password)
            }
            "node-status" | "reconnect" => {
                wire::fields(&request, &["op"])?;
                let response = if let Some(node) = self.active_node().cloned() {
                    let status = if node.local.is_some() {
                        self.check_local_node(&node)
                    } else if operation == "reconnect" {
                        self.connect_current()
                            .and_then(|()| self.wallet.check_node())
                    } else {
                        self.wallet.check_node()
                    };
                    match status {
                        Ok(status) => {
                            if self.latest_contact.is_none() {
                                self.note("success", "Node connection verified");
                            }
                            self.latest_contact = Some(now());
                            json!({"state":"connected","endpoint":node.endpoint,"lastContact":self.latest_contact,"chain":status})
                        }
                        Err(error) => {
                            json!({"state":"disconnected","endpoint":node.endpoint,"lastContact":self.latest_contact,"problem":public_error(&error.to_string())})
                        }
                    }
                } else {
                    json!({"state":"unconfigured","network":self.net.name()})
                };
                Ok(response)
            }
            "pair-node" => {
                wire::fields(&request, &["op", "name", "invitation"])?;
                let name = label(wire::text(&request, "name")?)?;
                let invitation = wire::text(&request, "invitation")?;
                let preview = phone::inspect(invitation, self.net)?;
                let client = PhoneClient::pair(invitation, self.net)?;
                if client.call("status", json!({}))?["network"] != self.net.name() {
                    return Err("node-network".into());
                }
                let id = new_id()?;
                let file = node_path(&self.root, &id);
                client.save(&file)?;
                let mut updated = self.index.clone();
                updated.connected = Some(id.clone());
                updated.nodes.push(NodeRow {
                    id,
                    name,
                    endpoint: preview.address.clone(),
                    local: None,
                });
                if let Err(error) = self.commit(updated) {
                    let _ = fs::remove_file(file);
                    return Err(error);
                }
                self.wallet
                    .select_connection(Some(Endpoint::phone(client)), Some(preview.address));
                self.latest_contact = Some(now());
                self.note("success", "Node paired");
                self.wallet_info()
            }
            "test-node" => {
                wire::fields(&request, &["op", "id"])?;
                let id = wire::text(&request, "id")?;
                let node = self
                    .index
                    .nodes
                    .iter()
                    .find(|node| node.id == id)
                    .ok_or("node-selection")?;
                let chain = self.endpoint_for(node)?.call("status", json!({}))?;
                if chain["network"] != self.net.name() {
                    return Err("node-network".into());
                }
                Ok(
                    json!({"state":"connected","endpoint":node.endpoint,"network":self.net.name(),"chain":chain}),
                )
            }
            "issue-invitation" => {
                wire::fields(&request, &["op"])?;
                let node = self.active_node().ok_or("node-selection")?;
                if !self.local || node.local.is_none() {
                    return Err("local-pairing-required".into());
                }
                let reply = self.endpoint_for(node)?.call("phone-invite", json!({}))?;
                let code = wire::text(&reply, "invitation")?;
                let parsed = phone::inspect(code, self.net)?;
                Ok(json!({"invitation":code,"expires":parsed.expires}))
            }
            "rename-node" => {
                wire::fields(&request, &["op", "id", "name"])?;
                self.rename_node(wire::text(&request, "id")?, wire::text(&request, "name")?)?;
                self.wallet_info()
            }
            "use-node" | "remove-node" => {
                let id = wire::text(&request, "id")?;
                let mut updated = self.index.clone();
                let row = updated
                    .nodes
                    .iter()
                    .find(|n| n.id == id)
                    .ok_or("node-selection")?;
                let mut connection = None;
                let mut removed_active = false;
                let mut removed_pairing = false;
                let mut _lease = None;
                match operation {
                    "remove-node" => {
                        wire::fields(&request, &["op", "id"])?;
                        if let Some(path) = &row.local {
                            _lease = rpc::stop_profile(&decode_path(path)?, self.net)?;
                        }
                        removed_pairing = row.local.is_none();
                        updated.nodes.retain(|n| n.id != id);
                        if updated.connected.as_deref() == Some(id) {
                            updated.connected = None;
                            removed_active = true;
                        }
                    }
                    _ => {
                        wire::fields(&request, &["op", "id"])?;
                        let endpoint = self.endpoint_for(row)?;
                        let chain = endpoint.call("status", json!({}))?;
                        if chain["network"] != self.net.name() {
                            return Err("node-network".into());
                        }
                        connection = Some((endpoint, row.endpoint.clone()));
                        updated.connected = Some(id.to_owned());
                    }
                }
                self.commit(updated)?;
                if let Some((endpoint, address)) = connection {
                    self.wallet.select_connection(Some(endpoint), Some(address));
                    self.latest_contact = Some(now());
                } else if removed_active {
                    self.wallet.select_connection(None, None);
                    self.latest_contact = None;
                }
                if removed_pairing
                    && let Err(error) = fs::remove_file(node_path(&self.root, id))
                    && error.kind() != ErrorKind::NotFound
                {
                    self.note(
                        "warning",
                        "The removed node’s pairing file could not be deleted",
                    );
                }
                self.wallet_info()
            }
            "prepare" => {
                if !self.wallet.unlocked() {
                    return Err("wallet-locked".into());
                }
                if self.pending_check.is_some() {
                    return Err("check-previous-payment".into());
                }
                let mut response = self.forward(&request, password)?;
                if response["approval"].is_string() {
                    let amount = response["amount"]
                        .as_str()
                        .ok_or("payment-amount")?
                        .parse::<u64>()?;
                    let fee = response["fee"]
                        .as_str()
                        .ok_or("payment-fee")?
                        .parse::<u64>()?;
                    response["total"] = json!(wallet::payment_total(amount, fee)?.to_string());
                }
                Ok(response)
            }
            "send" => {
                let response = self.forward(&request, password)?;
                if response["uncertain"] == true {
                    self.pending_check = response["txid"].as_str().map(str::to_owned);
                    self.note("warning", "Payment outcome needs checking");
                } else {
                    self.note("success", "Payment submitted");
                }
                Ok(response)
            }
            "payment-status" => {
                wire::fields(&request, &["op", "txid"])?;
                let id = wire::text(&request, "txid")?;
                let result = self.wallet.transaction_status(id)?;
                if self.pending_check.as_deref() == Some(id)
                    && matches!(
                        result["state"].as_str(),
                        Some("mempool" | "confirmed" | "confirmed-pruned")
                    )
                {
                    self.pending_check = None;
                }
                Ok(result)
            }
            "rebroadcast" => {
                let response = self.forward(&request, password)?;
                if response["txid"]
                    .as_str()
                    .zip(self.pending_check.as_deref())
                    .is_some_and(|(actual, pending)| actual == pending)
                {
                    self.pending_check = None;
                }
                Ok(response)
            }
            "notifications" | "read-notifications" => {
                wire::fields(&request, &["op"])?;
                if operation == "read-notifications" {
                    for notice in &mut self.notices {
                        notice.read = true;
                    }
                }
                Ok(json!({"entries":self.notices}))
            }
            "wallet-view" | "history" | "inspect-invitation" | "preview-invitation"
            | "validate-address" | "cancel" | "intents" => {
                let response = self.forward(&request, password)?;
                if matches!(operation, "wallet-view" | "history") {
                    self.latest_contact = Some(now());
                }
                Ok(response)
            }
            _ => Err("workspace-command".into()),
        }
    }

    fn forward(&mut self, request: &Value, password: &[u8]) -> RunResult<Value> {
        self.wallet
            .dispatch(&serde_json::to_vec(request)?, password)
    }
}

pub fn public_error(value: &str) -> &str {
    if value.len() <= 80
        && !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        value
    } else {
        "wallet-operation-failed"
    }
}

pub fn appearance(base: &Path) -> &'static str {
    rpc::bounded(&base.join("client-appearance-v1"), 16)
        .ok()
        .map_or("system", |value| match value.as_slice() {
            b"light" => "light",
            b"dark" => "dark",
            _ => "system",
        })
}

pub fn save_appearance(base: &Path, mode: &str) -> RunResult<()> {
    if !matches!(mode, "system" | "light" | "dark") {
        return Err("appearance-mode".into());
    }
    store::private_directory(base)?;
    store::replace_private(&base.join("client-appearance-v1"), mode.as_bytes())
}

pub fn auto_lock_minutes(base: &Path) -> u64 {
    rpc::bounded(&base.join("client-auto-lock-v1"), 4)
        .ok()
        .and_then(|value| std::str::from_utf8(&value).ok()?.parse().ok())
        .filter(|value| (1..=60).contains(value))
        .unwrap_or(5)
}

pub fn save_auto_lock_minutes(base: &Path, minutes: u64) -> RunResult<()> {
    if !(1..=60).contains(&minutes) {
        return Err("auto-lock-range".into());
    }
    store::private_directory(base)?;
    store::replace_private(
        &base.join("client-auto-lock-v1"),
        minutes.to_string().as_bytes(),
    )
}

fn label(value: &str) -> RunResult<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 48 || value.chars().any(char::is_control) {
        return Err("name-length-or-character".into());
    }
    Ok(value.to_owned())
}

fn new_id() -> RunResult<String> {
    Ok(hex::encode(wallet::random::<16>()?))
}

fn node_path(root: &Path, id: &str) -> PathBuf {
    if id == OLD_NODE {
        root.join("connection.token")
    } else {
        root.join(format!("node-{id}.token"))
    }
}

fn read_index(root: &Path) -> RunResult<Option<Index>> {
    let file = root.join("client-workspace-v1.json");
    match file.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(serde_json::from_slice(&rpc::bounded(
            &file, MAX_INDEX,
        )?)?)),
        Ok(_) => Err("workspace-file-type".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn old_index(root: &Path, net: Network, desktop: bool) -> RunResult<Index> {
    let mut index = Index::default();
    let file = root.join("local.wallet");
    if file.try_exists()? {
        index.wallet.push(WalletRow {
            id: OLD_WALLET.into(),
            name: "Cairn wallet".into(),
            path: encode_path(&file)?,
        });
    }
    if desktop {
        let legacy = root.join("saved-wallets-v1.json");
        if legacy.try_exists()? {
            let paths: Vec<String> = serde_json::from_slice(&rpc::bounded(&legacy, MAX_INDEX)?)?;
            if paths.len() > 24 {
                return Err("workspace-previous-wallet-list".into());
            }
            for (position, encoded) in paths.into_iter().enumerate() {
                let path = decode_path(&encoded)?;
                if !index.wallet.iter().any(|wallet| wallet.path == encoded) {
                    let name = path
                        .file_stem()
                        .and_then(|part| part.to_str())
                        .and_then(|part| label(part).ok())
                        .unwrap_or_else(|| format!("Saved wallet {}", position + 1));
                    index.wallet.push(WalletRow {
                        id: new_id()?,
                        name,
                        path: encoded,
                    });
                }
            }
        }
        let profile = root.join("node-v2");
        index.nodes.push(default_local_node(&profile)?);
    }
    let previous = root.join("connection.token");
    if previous.try_exists()? {
        let endpoint = PhoneClient::open(&previous, net)
            .map(|c| c.address())
            .unwrap_or_else(|_| "Previous paired node".into());
        index.nodes.push(NodeRow {
            id: OLD_NODE.into(),
            name: "Previously paired node".into(),
            endpoint,
            local: None,
        });
    }
    index.selected = index.wallet.first().map(|w| w.id.clone());
    index.connected = index.nodes.first().map(|n| n.id.clone());
    Ok(index)
}

fn validate_index(index: &Index, root: &Path, desktop: bool) -> RunResult<()> {
    if index.wallet.len() > MAX_WALLETS || (!desktop && index.nodes.len() > MAX_NODES) {
        return Err("workspace-size".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for row in &index.wallet {
        if !ids.insert(&row.id) {
            return Err("workspace-wallet-duplicate".into());
        }
        let path = decode_path(&row.path)?;
        if row.id != OLD_WALLET {
            crate::hex_array::<16>(&row.id)?;
        }
        label(&row.name)?;
        if !desktop {
            let expected = if row.id == OLD_WALLET {
                root.join("local.wallet")
            } else {
                root.join("wallets").join(format!("{}.wallet", row.id))
            };
            if path != expected {
                return Err("workspace-wallet-path".into());
            }
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    for node in &index.nodes {
        if !ids.insert(&node.id) {
            return Err("workspace-node-duplicate".into());
        }
        if node.id != OLD_NODE && node.id != DESKTOP_NODE {
            crate::hex_array::<16>(&node.id)?;
        }
        label(&node.name)?;
        if let Some(path) = &node.local {
            if !desktop {
                return Err("workspace-node-path".into());
            }
            decode_path(path)?;
        }
        if node.endpoint.len() > 260 || node.endpoint.chars().any(char::is_control) {
            return Err("workspace-node-endpoint".into());
        }
    }
    if index
        .selected
        .as_ref()
        .is_some_and(|id| index.wallet.iter().all(|w| &w.id != id))
        || index
            .connected
            .as_ref()
            .is_some_and(|id| index.nodes.iter().all(|n| &n.id != id))
    {
        return Err("workspace-selection".into());
    }
    Ok(())
}

fn local_node_state(path: &Path, net: Network) -> &'static str {
    match rpc::idle_profile(path) {
        Ok(Some(_)) => "stopped",
        Ok(None) if Endpoint::for_profile(path, net).is_ok() => "running",
        Ok(None) => "busy",
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|err| err.kind() == ErrorKind::NotFound) =>
        {
            "stopped"
        }
        Err(_) => "unknown",
    }
}

fn default_local_node(profile: &Path) -> RunResult<NodeRow> {
    Ok(NodeRow {
        id: DESKTOP_NODE.into(),
        name: "Local node".into(),
        endpoint: "Local node".into(),
        local: Some(encode_path(profile)?),
    })
}

fn local_row<'a>(index: &'a mut Index, name: String, profile: &Path) -> RunResult<&'a mut NodeRow> {
    let path = encode_path(profile)?;
    if let Some(position) = index
        .nodes
        .iter()
        .position(|row| row.local.as_ref() == Some(&path))
    {
        return Ok(&mut index.nodes[position]);
    }
    index.nodes.push(NodeRow {
        id: new_id()?,
        name,
        endpoint: "Local node".into(),
        local: Some(path),
    });
    Ok(index.nodes.last_mut().expect("just inserted node"))
}

fn encode_path(path: &Path) -> RunResult<String> {
    if !path.is_absolute() || path.as_os_str().len() > 65_534 {
        return Err("workspace-path".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        Ok(hex::encode(
            path.as_os_str()
                .encode_wide()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        ))
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(hex::encode(path.as_os_str().as_bytes()))
    }
}

fn decode_path(encoded: &str) -> RunResult<PathBuf> {
    if encoded.is_empty() || encoded.len() > 131_068 {
        return Err("workspace-path".into());
    }
    let bytes = hex::decode(encoded)?;
    #[cfg(windows)]
    let value = {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        let (words, remaining) = bytes.as_chunks::<2>();
        let words = words
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>();
        if !remaining.is_empty() || words.contains(&0) {
            return Err("workspace-path".into());
        }
        PathBuf::from(OsString::from_wide(&words))
    };
    #[cfg(unix)]
    let value = {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        if bytes.contains(&0) {
            return Err("workspace-path".into());
        }
        PathBuf::from(OsString::from_vec(bytes))
    };
    if !value.is_absolute() {
        return Err("workspace-path".into());
    }
    Ok(value)
}
