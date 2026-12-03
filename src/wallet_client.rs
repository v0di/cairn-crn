//! Wallet workspace operations shared by native clients. The ledger and signing stay in the core.
use std::{
    collections::{BTreeSet, VecDeque},
    fs::{self, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    RunResult,
    consensus::Network,
    now,
    phone::{ConnectionDetails, PhoneClient, SavedTrust},
    phone_wallet::MobileWallet,
    rpc::{self, Endpoint},
    store, wallet, wire,
};

const MAX_INDEX: usize = 4 * 1024 * 1024;
const MAX_WALLETS: usize = 512;
const MAX_DIRECTORY_ENTRIES: usize = 4096;
const MAX_NODES: usize = 12;
const OLD_WALLET: &str = "existing";
const OLD_NODE: &str = "previous";
const DESKTOP_NODE: &str = "desktop";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WalletRow {
    id: String,
    name: String,
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    address: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    legacy_path: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeRow {
    id: String,
    name: String,
    endpoint: String,
    local: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trust: Option<SavedTrust>,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    revision: u32,
    selected: Option<String>,
    wallet: Vec<WalletRow>,
    connected: Option<String>,
    nodes: Vec<NodeRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<String>,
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
    discovered: Vec<WalletRow>,
    duplicate_addresses: BTreeSet<String>,
    selected_file: Option<(String, PathBuf, Option<String>)>,
    discovery_issue: Option<&'static str>,
    scanned_at: Option<Instant>,
    wallet: MobileWallet,
    latest_contact: Option<u64>,
    pending_check: Option<String>,
    notices: VecDeque<Notice>,
    next_notice: u64,
    traffic_sample: Option<(String, crate::traffic::Sample)>,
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
            discovered: Vec::new(),
            duplicate_addresses: BTreeSet::new(),
            selected_file: None,
            discovery_issue: None,
            scanned_at: None,
            wallet,
            latest_contact: None,
            pending_check: None,
            notices: VecDeque::new(),
            next_notice: 1,
            traffic_sample: None,
        };
        workspace.scan_wallets()?;
        let _ = workspace.connect_current();
        Ok(workspace)
    }

    fn refresh_selected_wallet(&mut self) -> RunResult<()> {
        let selected = self
            .active_wallet()
            .map(|row| -> RunResult<_> {
                Ok((row.id.clone(), decode_path(&row.path)?, row.address.clone()))
            })
            .transpose()?;
        if self.scanned_at.is_some() && selected == self.selected_file {
            return Ok(());
        }
        let snapshot = selected.as_ref().map_or_else(
            || self.root.join(".no-wallet-view"),
            |(id, _, _)| self.root.join(format!("view-{id}.cache")),
        );
        self.wallet.select_file(
            selected
                .as_ref()
                .map(|(_, path, _)| path.clone())
                .unwrap_or_else(|| self.root.join(".no-selected-wallet")),
            snapshot,
        );
        self.selected_file = selected;
        self.pending_check = None;
        Ok(())
    }

    fn wallet_directory(&self) -> RunResult<PathBuf> {
        self.index
            .directory
            .as_deref()
            .map_or_else(|| Ok(self.root.join("wallets")), decode_path)
    }

    fn scan_wallets(&mut self) -> RunResult<()> {
        let directory = self.wallet_directory()?;
        let mut candidates = BTreeSet::new();
        self.discovery_issue = None;
        match fs::read_dir(&directory) {
            Ok(entries) => {
                for (i, entry) in entries.enumerate() {
                    if i == MAX_DIRECTORY_ENTRIES {
                        self.discovery_issue = Some("wallet-directory-limit");
                        break;
                    }
                    match entry {
                        Ok(entry)
                            if entry
                                .file_name()
                                .to_string_lossy()
                                .starts_with(".cairn-delete-")
                                && entry.file_type().is_ok_and(|kind| kind.is_dir())
                                && fs::read_dir(entry.path())
                                    .is_ok_and(|mut listing| listing.next().is_some()) =>
                        {
                            self.discovery_issue = Some("wallet-delete-recovery-required");
                        }
                        Ok(entry)
                            if entry
                                .path()
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("wallet")) =>
                        {
                            candidates.insert(entry.path());
                        }
                        Ok(_) => {}
                        Err(_) => self.discovery_issue = Some("wallet-directory-unreadable"),
                    }
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound && self.index.directory.is_none() => {
            }
            Err(_) => self.discovery_issue = Some("wallet-directory-unreadable"),
        }
        // Existing installations can have registered wallets outside the app folder.
        // Keep their original files available until a directory is explicitly chosen.
        if self.index.directory.is_none() {
            for path in self
                .index
                .wallet
                .iter()
                .filter(|row| row.address.is_none() || row.legacy_path)
                .filter_map(|row| decode_path(&row.path).ok())
            {
                if path.is_file() {
                    candidates.insert(path);
                }
            }
        }
        // Keep the already selected or named file ahead of an equivalent backup.
        let preferred: BTreeSet<_> = self
            .index
            .wallet
            .iter()
            .filter_map(|row| decode_path(&row.path).ok())
            .chain(self.selected_file.as_ref().map(|(_, path, _)| path.clone()))
            .collect();
        let mut candidates: Vec<_> = candidates.into_iter().collect();
        candidates.sort_by_key(|path| !preferred.contains(path));
        let mut discovered = Vec::new();
        let mut identities = BTreeSet::new();
        let mut duplicates = BTreeSet::new();
        for file in candidates {
            let Ok(public) = wallet::public(&file, self.net) else {
                continue;
            };
            let address = wallet::address(self.net, public)?;
            if !identities.insert(address.clone()) {
                duplicates.insert(address);
                continue;
            }
            if discovered.len() == MAX_WALLETS {
                self.discovery_issue = Some("wallet-directory-limit");
                break;
            }
            let path = encode_path(&file)?;
            let previous = self
                .index
                .wallet
                .iter()
                .find(|row| row.address.as_deref() == Some(&address))
                .or_else(|| {
                    self.index
                        .wallet
                        .iter()
                        .find(|row| row.address.is_none() && row.path == path)
                });
            let id = previous.map_or_else(
                || {
                    hex::encode(
                        &crate::consensus::hash(b"workspace-wallet", &[address.as_bytes()])[..16],
                    )
                },
                |row| row.id.clone(),
            );
            let name = previous.map(|row| row.name.clone()).unwrap_or_else(|| {
                file.file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(|stem| label(stem).ok())
                    .unwrap_or_else(|| "Cairn wallet".into())
            });
            let legacy_path = self.index.directory.is_none() && file.parent() != Some(&directory);
            discovered.push(WalletRow {
                id,
                name,
                path,
                address: Some(address),
                legacy_path,
            });
        }
        self.discovered = discovered;
        self.duplicate_addresses = duplicates;
        self.refresh_selected_wallet()?;
        self.scanned_at = Some(Instant::now());
        Ok(())
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("client-workspace-v1.json")
    }

    fn commit(&mut self, next: Index) -> RunResult<()> {
        let _guard = self.index_guard()?;
        self.write_index(next)
    }

    fn index_guard(&self) -> RunResult<fs::File> {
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
        Ok(guard)
    }

    fn write_index(&mut self, mut next: Index) -> RunResult<()> {
        validate_index(&next, &self.root, self.local)?;
        next.revision = self
            .index
            .revision
            .checked_add(1)
            .ok_or("workspace-revision")?;
        let raw = serde_json::to_vec(&next)?;
        if raw.len() > MAX_INDEX {
            return Err("workspace-size".into());
        }
        store::replace_private(&self.index_path(), &raw)?;
        self.index = next;
        Ok(())
    }

    fn active_wallet(&self) -> Option<&WalletRow> {
        match self.index.selected.as_deref() {
            Some(id) => self.discovered.iter().find(|row| row.id == id),
            None => self.discovered.first(),
        }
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
            let client = self.remote_client(node)?.measured(&self.root, &node.id);
            Ok(Endpoint::phone(client))
        }
    }

    fn remote_client(&self, node: &NodeRow) -> RunResult<PhoneClient> {
        if let Some(trust) = &node.trust {
            return PhoneClient::from_saved(&node.endpoint, trust, self.net);
        }
        let client = PhoneClient::open(&node_path(&self.root, &node.id), self.net)?;
        if client.address() != node.endpoint {
            return Err("node-connection-record".into());
        }
        Ok(client)
    }

    fn connect_remote(&mut self, request: &Value, replace: bool) -> RunResult<Value> {
        wire::fields(request, &["op", "name", "address", "fingerprint"])?;
        let name = label(wire::text(request, "name")?)?;
        let details = ConnectionDetails::new(
            wire::text(request, "address")?,
            self.net,
            wire::text(request, "fingerprint")?,
        )?;
        let trust = details.trust()?;
        let existing = self
            .index
            .nodes
            .iter()
            .find(|node| node.local.is_none() && node.endpoint == details.address);
        let same_trust = existing.is_some_and(|node| {
            self.remote_client(node)
                .is_ok_and(|saved| saved.trust() == trust)
        });
        if existing.is_some() && !same_trust && !replace {
            return Err("node-trust-confirmation".into());
        }
        if replace && (existing.is_none() || same_trust) {
            return Err("node-trust-selection".into());
        }
        let client = PhoneClient::from_saved(&details.address, &trust, self.net)?;
        let status = client.verify()?;
        let mut updated = self.index.clone();
        if self.local && matches!(self.root.join("node-v2").try_exists(), Ok(false)) {
            updated.nodes.retain(|node| node.id != DESKTOP_NODE);
        }
        let id = match existing {
            Some(old) if same_trust && old.trust.is_some() => old.id.clone(),
            _ => new_id()?,
        };
        updated.connected = Some(id.clone());
        let row = NodeRow {
            id,
            name,
            endpoint: details.address.clone(),
            local: None,
            trust: Some(trust),
        };
        if let Some(old) = existing {
            let target = updated
                .nodes
                .iter_mut()
                .find(|node| node.id == old.id)
                .ok_or("node-selection")?;
            *target = row;
        } else {
            updated.nodes.push(row);
        }
        let mut profile = self.workspace_info()?;
        // A single atomic index write publishes the endpoint, selection and trust together.
        let changed = updated.connected != self.index.connected;
        let _guard = self.index_guard()?;
        if updated != self.index {
            self.write_index(updated)?;
        }
        if changed || self.wallet.current_endpoint_missing() {
            let id = self.index.connected.as_deref().ok_or("node-selection")?;
            self.wallet.select_connection(
                Some(Endpoint::phone(client.measured(&self.root, id))),
                Some(details.address.clone()),
            );
            self.traffic_sample = None;
        }
        self.latest_contact = Some(now());
        self.note("success", "Node connected");
        profile["nodes"] = self.public_nodes();
        if !self.local {
            profile["savedCatalog"] = self.node_catalog();
        }
        profile["endpoint"] = json!(details.address);
        profile["lastContact"] = json!(self.latest_contact);
        profile["verifiedNode"] = json!({"state":"connected","endpoint":details.address,"lastContact":self.latest_contact,"chain":status});
        Ok(profile)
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
        let state = self.workspace_info()?;
        if state["walletId"].is_string() && state["hasWallet"] != true {
            return Err("wallet-file-missing".into());
        }
        Ok(state)
    }

    fn workspace_info(&mut self) -> RunResult<Value> {
        let state = self.wallet.dispatch(br#"{"op":"wallet"}"#, &[])?;
        let current = self.active_wallet();
        let available = current.is_some() && state["hasWallet"] == true;
        let wallets: Vec<_> = self.discovered.iter().map(|w| {
            json!({"id":w.id,"name":w.name,"active":current.is_some_and(|row| row.id == w.id),"type":"Encrypted","address":w.address,"fileRef":wallet_file_ref(w)})
        }).collect();
        let nodes = self.public_nodes();
        let endpoint = if nodes
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(|node| node["active"] == true))
        {
            &state["endpoint"]
        } else {
            &Value::Null
        };
        let mut profile = json!({
            "network":self.net.name(),"hasWallet":available,"locked":state["locked"],
            "address":state["address"],"endpoint":endpoint,"wallets":wallets,
            "name":current.map(|w| &w.name),"walletId":current.map(|w| &w.id),
            "walletDirectory":self.wallet_directory()?.to_string_lossy(),
            "walletDirectoryIssue":self.discovery_issue,
            "nodes":nodes,"lastContact":self.latest_contact,
            "uncertain":self.pending_check.as_ref().filter(|_| self.wallet.unlocked()),
        });
        if !self.local {
            profile["savedCatalog"] = self.node_catalog();
        }
        Ok(profile)
    }

    fn public_nodes(&self) -> Value {
        Value::Array(self.index.nodes.iter().filter(|node| {
            node.id != DESKTOP_NODE || self.root.join("node-v2/chain.redb").is_file()
        }).map(|node| json!({
            "id":node.id,"name":node.name,"endpoint":node.endpoint,
            "active":self.index.connected.as_ref()==Some(&node.id),"local":node.local.is_some()
        })).collect())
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

    fn remember_wallet(index: &mut Index, row: WalletRow) -> RunResult<()> {
        if let Some(previous) = index
            .wallet
            .iter_mut()
            .find(|previous| previous.id == row.id)
        {
            *previous = row;
        } else if index.wallet.len() < MAX_WALLETS {
            index.wallet.push(row);
        } else {
            return Err("wallet-list-full".into());
        }
        Ok(())
    }

    fn wallet_row(&self, id: &str) -> RunResult<WalletRow> {
        self.discovered
            .iter()
            .find(|row| row.id == id)
            .cloned()
            .ok_or_else(|| "wallet-selection".into())
    }

    fn create_or_restore(
        &mut self,
        name: String,
        envelope: Option<&[u8]>,
        password: &[u8],
    ) -> RunResult<Value> {
        self.scan_wallets()?;
        if self.discovered.len() >= MAX_WALLETS || self.index.wallet.len() >= MAX_WALLETS {
            return Err("wallet-list-full".into());
        }
        let directory = self.wallet_directory()?;
        if self.index.directory.is_none() {
            store::private_directory(&directory)?;
        }
        let _lease = wallet_directory_lock(&directory)?;
        let _index_guard = self.index_guard()?;
        self.scan_wallets()?;
        if let Some(issue) = self.discovery_issue {
            return Err(issue.into());
        }
        if let Some(bytes) = envelope {
            let address = wallet::address(self.net, wallet::envelope_public(bytes, self.net)?)?;
            if self
                .discovered
                .iter()
                .any(|row| row.address.as_deref() == Some(&address))
            {
                return Err("wallet-already-listed".into());
            }
        }
        let id = new_id()?;
        let file = directory.join(format!("{id}.wallet"));
        let address = if let Some(bytes) = envelope {
            wallet::restore_bytes(bytes, &file, self.net, password)?
        } else {
            wallet::create(&file, self.net, password)?
        };
        let mut updated = self.index.clone();
        updated.selected = Some(id.clone());
        Self::remember_wallet(
            &mut updated,
            WalletRow {
                id,
                name,
                path: encode_path(&file)?,
                address: Some(address),
                legacy_path: false,
            },
        )?;
        // Discovery still finds the file if the metadata commit is interrupted.
        self.write_index(updated)
            .map_err(|_| "wallet-saved-list-failed")?;
        self.scan_wallets()?;
        self.wallet_info()
    }

    fn choose_wallet_directory(&mut self, path: Option<&Path>) -> RunResult<Value> {
        let mut updated = self.index.clone();
        updated.directory = path
            .map(|path| -> RunResult<String> {
                if !path.is_absolute() {
                    return Err("wallet-directory-path".into());
                }
                let path = path
                    .canonicalize()
                    .map_err(|_| "wallet-directory-unreadable")?;
                fs::read_dir(&path).map_err(|_| "wallet-directory-unreadable")?;
                encode_path(&path)
            })
            .transpose()?;
        if updated.directory != self.index.directory {
            updated.selected = None;
        }
        self.commit(updated)?;
        self.scan_wallets()?;
        self.wallet_info()
    }

    pub fn set_wallet_directory(&mut self, path: &Path) -> RunResult<Value> {
        self.choose_wallet_directory(Some(path))
    }

    fn delete_wallet(&mut self, row: &WalletRow, password: &[u8]) -> RunResult<Value> {
        if let Some(issue) = self.discovery_issue {
            return Err(issue.into());
        }
        if row
            .address
            .as_ref()
            .is_some_and(|address| self.duplicate_addresses.contains(address))
        {
            return Err("wallet-delete-duplicate".into());
        }
        let file = decode_path(&row.path)?;
        let parent = file.parent().ok_or("wallet-directory-path")?;
        let _lease = wallet_directory_lock(parent)?;
        let _index_guard = self.index_guard()?;
        let snapshot = wallet::authenticated_envelope(&file, self.net, password)?;
        let address = wallet::address(self.net, wallet::envelope_public(&snapshot, self.net)?)?;
        if row.address.as_deref() != Some(&address) {
            return Err("wallet-file-changed".into());
        }
        if self
            .active_wallet()
            .is_some_and(|active| active.id == row.id)
        {
            self.wallet.select_file(
                self.root.join(".no-selected-wallet"),
                self.root.join(".no-wallet-view"),
            );
            self.selected_file = None;
            self.pending_check = None;
        }
        let result = remove_authenticated_file(&file, self.net, &snapshot);
        self.scan_wallets()?;
        result?;
        let mut updated = self.index.clone();
        updated.wallet.retain(|saved| saved.id != row.id);
        if updated.selected.as_ref() == Some(&row.id) {
            updated.selected = None;
        }
        if self.write_index(updated).is_err() {
            self.note(
                "warning",
                "Wallet file deleted. Wallet preferences could not be updated.",
            );
        }
        self.refresh_selected_wallet()?;
        let _ = fs::remove_file(self.root.join(format!("view-{}.cache", row.id)));
        self.note("success", "Wallet file deleted");
        self.wallet_info()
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
        self.workspace_info()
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

    pub fn saved_wallet_choices(&self) -> RunResult<Vec<Value>> {
        Ok(self
            .discovered
            .iter()
            .map(|row| json!({"id":row.id,"name":row.name}))
            .collect())
    }

    pub fn local_profile(&self, id: &str) -> RunResult<PathBuf> {
        let row = self.index.nodes.iter().find(|node| node.id == id);
        let path = row
            .and_then(|node| node.local.as_ref())
            .filter(|_| self.local)
            .ok_or("node-local-unavailable")?;
        decode_path(path)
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

    /// List saved nodes across networks without opening wallet sessions or dialing external nodes.
    pub fn node_catalog(&self) -> Value {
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
                if row.local.is_none() {
                    nodes.push(json!({
                        "id":row.id,"name":row.name,"network":network,"local":false,
                        "endpoint":row.endpoint,"state":"external","nodeType":"wallet",
                        "active":current && view.connected.as_ref()==Some(&row.id),
                    }));
                    continue;
                }
                if !self.local {
                    continue;
                }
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
                let state = local_node_state(&path, net);
                nodes.push(json!({
                    "id":row.id,"name":row.name,"network":network,"bytes":bytes,"local":true,
                    "folder":path.to_string_lossy(),"state":state,
                    "nodeType":"local",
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
            "name":row.name,"network":self.net.name(),"state":state,"local":true,
            "nodeType":"local",
            "folder":profile.to_string_lossy(),"chain":chain,
            "bytes":profile.join("chain.redb").metadata().ok().map(|meta| meta.len()),
        }))
    }

    pub fn node_details(&self, id: &str) -> RunResult<Value> {
        let row = self
            .index
            .nodes
            .iter()
            .find(|row| row.id == id)
            .ok_or("node-selection")?;
        if row.local.is_some() {
            self.local_node_details(id)
        } else {
            Ok(json!({
                "name":row.name,"network":self.net.name(),"state":"external","nodeType":"wallet",
                "endpoint":row.endpoint,"local":false,
                "pinned":self.remote_client(row).ok().map(|client| client.trust() != SavedTrust::PublicCa),
            }))
        }
    }

    pub fn execute(&mut self, request: Value, password: &[u8]) -> RunResult<Value> {
        if password.len() > 1024 {
            return Err("wallet-password-size".into());
        }
        let operation = wire::text(&request, "op")?;
        if operation == "inspect-connection-code" {
            wire::fields(&request, &["op", "code"])?;
            return Ok(serde_json::to_value(ConnectionDetails::decode(
                wire::text(&request, "code")?,
            )?)?);
        }
        if operation == "wallet-change" {
            wire::fields(&request, &["op", "known"])?;
            let known = if request["known"].is_null() {
                None
            } else {
                Some(wire::text(&request, "known")?)
            };
            let node = self.active_node().ok_or("wallet-not-connected")?;
            return self.endpoint_for(node)?.watch_wallet(known);
        }
        if self
            .scanned_at
            .is_none_or(|instant| instant.elapsed() >= Duration::from_secs(2))
            || matches!(operation, "unlock" | "prepare" | "send" | "rebroadcast")
        {
            self.scan_wallets()?;
        }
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
            "wallet-directory" => {
                wire::fields(&request, &["op", "path"])?;
                self.set_wallet_directory(Path::new(wire::text(&request, "path")?))
            }
            "default-wallet-directory" => {
                wire::fields(&request, &["op"])?;
                self.choose_wallet_directory(None)
            }
            "select-wallet" | "rename-wallet" | "remove-wallet" => {
                let id = wire::text(&request, "id")?;
                self.scan_wallets()?;
                let mut row = self.wallet_row(id).map_err(|error| {
                    if self.index.wallet.iter().any(|row| row.id == id) {
                        "wallet-file-missing".into()
                    } else {
                        error
                    }
                })?;
                let mut updated = self.index.clone();
                match operation {
                    "rename-wallet" => {
                        wire::fields(&request, &["op", "id", "name"])?;
                        row.name = label(wire::text(&request, "name")?)?;
                    }
                    "remove-wallet" => {
                        wire::fields(&request, &["op", "id", "address", "fileRef"])?;
                        if row.address.as_deref() != Some(wire::text(&request, "address")?)
                            || wallet_file_ref(&row) != wire::text(&request, "fileRef")?
                        {
                            return Err("wallet-file-changed".into());
                        }
                        return self.delete_wallet(&row, password);
                    }
                    _ => {
                        wire::fields(&request, &["op", "id"])?;
                        updated.selected = Some(id.to_owned());
                    }
                }
                Self::remember_wallet(&mut updated, row)?;
                self.commit(updated)?;
                self.scan_wallets()?;
                if operation == "rename-wallet" {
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
                let file = if let Some(id) = request.get("id") {
                    wire::fields(&request, &["op", "id"])?;
                    self.scan_wallets()?;
                    decode_path(
                        &self
                            .wallet_row(id.as_str().ok_or("wallet-selection")?)?
                            .path,
                    )?
                } else {
                    wire::fields(&request, &["op"])?;
                    self.active_path()?
                };
                let envelope = wallet::authenticated_envelope(&file, self.net, password)?;
                Ok(json!({"envelope": STANDARD.encode(envelope)}))
            }
            "node-status" | "reconnect" => {
                wire::fields(&request, &["op"])?;
                let response = if let Some(node) = self.active_node().cloned() {
                    let status = if node.local.is_some() {
                        self.check_local_node(&node)
                    } else {
                        self.wallet.check_node()
                    };
                    match status {
                        Ok(mut status) => {
                            if self.latest_contact.is_none() {
                                self.note("success", "Node connection verified");
                            }
                            self.latest_contact = Some(now());
                            let local = node.local.is_some();
                            let node_type = if local { "local" } else { "wallet" };
                            let sample = if local {
                                status
                                    .as_object_mut()
                                    .and_then(|fields| fields.remove("peerTraffic"))
                                    .and_then(|sample| serde_json::from_value(sample).ok())
                            } else {
                                self.wallet.traffic()
                            };
                            let traffic = sample.map(|sample| {
                                let previous = self
                                    .traffic_sample
                                    .as_ref()
                                    .filter(|(id, _)| id == &node.id)
                                    .map(|(_, previous)| previous);
                                let summary =
                                    sample.view(previous, if local { "p2p" } else { "wallet" });
                                self.traffic_sample = Some((node.id.clone(), sample));
                                summary
                            });
                            json!({"state":"connected","endpoint":node.endpoint,"lastContact":self.latest_contact,"chain":status,"nodeType":node_type,"traffic":traffic,"nodeId":node.id})
                        }
                        Err(error) => {
                            self.traffic_sample = None;
                            json!({"state":"disconnected","endpoint":node.endpoint,"lastContact":self.latest_contact,"problem":public_error(&error.to_string()),"nodeId":node.id})
                        }
                    }
                } else {
                    self.traffic_sample = None;
                    json!({"state":"unconfigured","network":self.net.name()})
                };
                Ok(response)
            }
            "connect-node" | "replace-node-trust" => {
                self.connect_remote(&request, operation == "replace-node-trust")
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
            "phone-info" => {
                wire::fields(&request, &["op"])?;
                let node = self.active_node().ok_or("node-selection")?;
                if !self.local || node.local.is_none() {
                    return Err("local-node-required".into());
                }
                self.endpoint_for(node)?.call("phone-info", json!({}))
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
                let mut removed_legacy_connection = false;
                let mut _lease = None;
                match operation {
                    "remove-node" => {
                        wire::fields(&request, &["op", "id"])?;
                        if let Some(path) = &row.local {
                            _lease = rpc::stop_profile(&decode_path(path)?, self.net)?;
                        }
                        removed_legacy_connection = row.local.is_none() && row.trust.is_none();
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
                let changed = updated.connected != self.index.connected;
                self.commit(updated)?;
                if changed {
                    self.traffic_sample = None;
                }
                if let Some((endpoint, address)) = connection {
                    self.wallet.select_connection(Some(endpoint), Some(address));
                    self.latest_contact = Some(now());
                } else if removed_active {
                    self.wallet.select_connection(None, None);
                    self.latest_contact = None;
                }
                if removed_legacy_connection
                    && let Err(error) = fs::remove_file(node_path(&self.root, id))
                    && error.kind() != ErrorKind::NotFound
                {
                    self.note(
                        "warning",
                        "The removed node’s old connection file could not be deleted",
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
                let mut result = self.wallet.transaction_status(id)?;
                result["txid"] = json!(id);
                if self.pending_check.as_deref() == Some(id)
                    && matches!(
                        result["state"].as_str(),
                        Some("mempool" | "confirmed" | "confirmed-pruned" | "replaced")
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
            "wallet-view" | "history" | "fee-estimates" | "fee-preview" | "validate-address"
            | "cancel" | "intents" => {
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

fn wallet_file_ref(row: &WalletRow) -> String {
    hex::encode(crate::consensus::hash(
        b"workspace-wallet-path",
        &[row.path.as_bytes()],
    ))
}

fn wallet_directory_lock(directory: &Path) -> RunResult<fs::File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(".cairn-wallet-workspace.lock"))
        .map_err(|_| "wallet-directory-unwritable")?;
    file.try_lock().map_err(|_| "workspace-busy")?;
    Ok(file)
}

fn remove_authenticated_file(file: &Path, net: Network, snapshot: &[u8]) -> RunResult<()> {
    let staging = file.with_file_name(format!(".cairn-delete-{}", new_id()?));
    fs::create_dir(&staging)?;
    let pending = staging.join(file.file_name().ok_or("wallet-directory-path")?);
    if fs::rename(file, &pending).is_err() {
        let _ = fs::remove_dir(&staging);
        return Err("wallet-delete-filesystem".into());
    }
    // Check the actual renamed file before unlinking. A replaced source must survive.
    let result = match wallet::encrypted_backup(&pending, net) {
        Ok(bytes) if bytes == snapshot => {
            fs::remove_file(&pending).map_err(|_| "wallet-delete-filesystem")
        }
        _ => Err("wallet-file-changed"),
    };
    if let Err(error) = result {
        // Recover without replacing a new file the user put at the original path.
        if store::publish_new_file(&pending, file).is_err() {
            return Err("wallet-delete-recovery-required".into());
        }
        let _ = fs::remove_file(&pending);
        let _ = fs::remove_dir(&staging);
        return Err(error.into());
    }
    let _ = fs::remove_dir(&staging);
    Ok(())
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
    let previous = root.join("connection.token");
    let has_previous = previous.try_exists()?;
    let file = root.join("local.wallet");
    if file.try_exists()? {
        index.wallet.push(WalletRow {
            id: OLD_WALLET.into(),
            name: "Cairn wallet".into(),
            path: encode_path(&file)?,
            address: None,
            legacy_path: true,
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
                        address: None,
                        legacy_path: true,
                    });
                }
            }
        }
        // Reserve the default desktop profile name so a CLI node started later
        // can be detected without creating a chain or launching a local process.
        let profile = root.join("node-v2");
        if !has_previous || profile.join("chain.redb").is_file() {
            index.nodes.push(default_local_node(&profile)?);
        }
    }
    if has_previous {
        let endpoint = PhoneClient::open(&previous, net)
            .map(|c| c.address())
            .unwrap_or_else(|_| "Previous paired node".into());
        index.nodes.push(NodeRow {
            id: OLD_NODE.into(),
            name: "Previously paired node".into(),
            endpoint,
            local: None,
            trust: None,
        });
    }
    index.selected = index.wallet.first().map(|w| w.id.clone());
    index.connected = index.nodes.first().map(|n| n.id.clone());
    Ok(index)
}

fn validate_index(index: &Index, _root: &Path, desktop: bool) -> RunResult<()> {
    if index.wallet.len() > MAX_WALLETS
        || index
            .nodes
            .iter()
            .filter(|node| node.local.is_none())
            .count()
            > MAX_NODES
    {
        return Err("workspace-size".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for row in &index.wallet {
        if !ids.insert(&row.id) {
            return Err("workspace-wallet-duplicate".into());
        }
        decode_path(&row.path)?;
        if row.id != OLD_WALLET {
            crate::hex_array::<16>(&row.id)?;
        }
        label(&row.name)?;
    }
    if let Some(directory) = &index.directory {
        decode_path(directory)?;
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut endpoints = BTreeSet::new();
    for node in &index.nodes {
        if !ids.insert(&node.id) {
            return Err("workspace-node-duplicate".into());
        }
        if node.id != OLD_NODE && node.id != DESKTOP_NODE {
            crate::hex_array::<16>(&node.id)?;
        }
        label(&node.name)?;
        if let Some(path) = &node.local {
            if !desktop || node.trust.is_some() {
                return Err("workspace-node-path".into());
            }
            decode_path(path)?;
        } else if let Some(trust) = &node.trust {
            let pin = trust.pin()?.map(hex::encode).unwrap_or_default();
            crate::phone::validate_address(&node.endpoint, &pin)?;
            if !endpoints.insert(&node.endpoint) {
                return Err("workspace-node-duplicate".into());
            }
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
        trust: None,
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
        trust: None,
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
