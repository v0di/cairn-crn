//! Shared wallet flow for Android and iOS. Platform views pass only bounded commands.
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{
    RunResult,
    consensus::{Network, tx_id},
    phone,
    rpc::Endpoint,
    store::private_directory,
    wallet::{self, Intents, random},
    wire,
};

const COMMAND_MAX: usize = 8192;
const COIN: u64 = 100_000_000;

struct Payment {
    approval: [u8; 16],
    unsigned: Vec<u8>,
    fee: u64,
    deadline: Instant,
    intents: Intents,
}

pub struct MobileWallet {
    net: Network,
    file: PathBuf,
    connection_file: PathBuf,
    endpoint: Option<Endpoint>,
    remote: Option<String>,
    pending: Option<Payment>,
    unlocked: bool,
    track_broadcast: bool,
    cache_path: PathBuf,
    cache_key: Option<Zeroizing<[u8; 32]>>,
    last_snapshot: Option<Instant>,
}

impl MobileWallet {
    pub fn open(directory: &Path, network: &str) -> RunResult<Self> {
        if !directory.is_absolute() {
            return Err("wallet-private-path".into());
        }
        let net = Network::named(network)?;
        let root = directory.join(net.storage_name());
        private_directory(&root)?;
        let file = root.join("local.wallet");
        let connection_file = root.join("connection.token");
        let connection = phone::PhoneClient::open(&connection_file, net).ok();
        let remote = connection.as_ref().map(phone::PhoneClient::address);
        let endpoint = connection.map(Endpoint::phone);
        Ok(Self {
            net,
            file,
            connection_file,
            endpoint,
            remote,
            pending: None,
            unlocked: false,
            track_broadcast: false,
            cache_path: root.join("wallet-view-v1.cache"),
            cache_key: None,
            last_snapshot: None,
        })
    }

    fn address(&self) -> RunResult<String> {
        Ok(wallet::address(
            self.net,
            wallet::public(&self.file, self.net)?,
        )?)
    }

    fn endpoint(&self) -> RunResult<&Endpoint> {
        self.endpoint
            .as_ref()
            .ok_or_else(|| "phone-not-paired".into())
    }

    pub(crate) fn select_file(&mut self, file: PathBuf, cache_path: PathBuf) {
        self.file = file;
        self.cache_path = cache_path;
        self.cache_key = None;
        self.last_snapshot = None;
        self.unlocked = false;
        self.pending = None;
    }

    pub(crate) fn select_connection(
        &mut self,
        endpoint: Option<Endpoint>,
        address: Option<String>,
    ) {
        self.endpoint = endpoint;
        self.remote = address;
        self.pending = None;
    }

    pub(crate) fn cancel_review(&mut self) {
        self.pending = None;
    }

    pub(crate) fn refresh_local_connection(&mut self, endpoint: Option<Endpoint>) {
        match (&self.endpoint, &endpoint) {
            (Some(current), Some(next)) if current.same_local_connection(next) => return,
            (None, None) => return,
            _ => {}
        }
        self.endpoint = endpoint;
        self.pending = None;
    }

    pub(crate) fn unlocked(&self) -> bool {
        self.unlocked
    }

    pub(crate) fn track_broadcast(&mut self) {
        self.track_broadcast = true;
    }

    pub(crate) fn pending_broadcast(&self) -> RunResult<Option<String>> {
        Ok(Intents::open(&self.file)?
            .pending_broadcast()?
            .map(hex::encode))
    }

    pub(crate) fn check_node(&self) -> RunResult<Value> {
        self.endpoint()?.call("status", json!({}))
    }

    pub(crate) fn transaction_status(&self, id: &str) -> RunResult<Value> {
        if !self.unlocked {
            return Err("wallet-locked".into());
        }
        let id_bytes = crate::hex_array(id)?;
        let intents = Intents::open(&self.file)?;
        intents.get(id_bytes)?;
        let result = self.endpoint()?.call("transaction", json!({"txid":id}))?;
        if matches!(
            result["state"].as_str(),
            Some("mempool" | "confirmed" | "confirmed-pruned")
        ) {
            intents.acknowledge_broadcast(id_bytes)?;
        }
        Ok(json!({"txid": id, "state": result["state"], "confirmations": result["confirmations"]}))
    }

    fn wallet_state(&self) -> RunResult<Value> {
        let exists = self.file.try_exists()?;
        let address = (exists && self.unlocked)
            .then(|| self.address())
            .transpose()?;
        Ok(json!({
            "address": address, "hasWallet": exists, "locked": address.is_none(),
            "network": self.net.name(), "endpoint": self.remote,
        }))
    }

    fn unlocked_state(&mut self, password: &[u8]) -> RunResult<Value> {
        let signing = wallet::unlock(&self.file, self.net, password)?;
        // A high-entropy wallet seed and a dedicated domain separate the cache key from signing.
        self.cache_key = Some(Zeroizing::new(crate::consensus::hash(
            b"wallet-view-cache-key-v1",
            &[&self.net.id.to_be_bytes(), signing.as_bytes()],
        )));
        self.unlocked = true;
        self.last_snapshot = None;
        let mut state = self.wallet_state()?;
        if let Some(key) = &self.cache_key
            && let Ok(snapshot) = crate::wallet_snapshot::load(&self.cache_path, key)
        {
            state["cachedView"] = snapshot;
        }
        Ok(state)
    }

    pub fn dispatch(&mut self, raw: &[u8], password: &[u8]) -> RunResult<Value> {
        if raw.len() > COMMAND_MAX || password.len() > 1024 {
            return Err("phone-command-size".into());
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| Instant::now() >= pending.deadline)
        {
            self.pending = None;
        }
        let value: Value = serde_json::from_slice(raw)?;
        // Native platforms may order JSON keys differently. Each command still validates its exact fields.
        let operation = wire::text(&value, "op")?;
        if !self.unlocked
            && matches!(
                operation,
                "backup"
                    | "balance"
                    | "wallet-view"
                    | "history"
                    | "prepare"
                    | "send"
                    | "intents"
                    | "rebroadcast"
            )
        {
            return Err("wallet-locked".into());
        }
        match operation {
            "wallet" => {
                wire::fields(&value, &["op"])?;
                self.wallet_state()
            }
            "lock" => {
                wire::fields(&value, &["op"])?;
                self.pending = None;
                self.unlocked = false;
                self.cache_key = None;
                self.last_snapshot = None;
                self.wallet_state()
            }
            "unlock" => {
                wire::fields(&value, &["op"])?;
                self.unlocked_state(password)
            }
            "create" => {
                wire::fields(&value, &["op"])?;
                wallet::create(&self.file, self.net, password)?;
                self.unlocked_state(password)
            }
            "restore" => {
                wire::fields(&value, &["op", "envelope"])?;
                let envelope = STANDARD.decode(wire::text(&value, "envelope")?)?;
                wallet::restore_bytes(&envelope, &self.file, self.net, password)?;
                self.unlocked_state(password)
            }
            "backup" => {
                wire::fields(&value, &["op"])?;
                Ok(
                    json!({"envelope":STANDARD.encode(wallet::encrypted_backup(&self.file,self.net)?)}),
                )
            }
            "inspect-invitation" | "preview-invitation" => {
                wire::fields(&value, &["op", "invitation"])?;
                let invitation = wire::text(&value, "invitation")?;
                let preview = if operation == "preview-invitation" {
                    phone::inspect_any(invitation)?
                } else {
                    phone::inspect(invitation, self.net)?
                };
                Ok(
                    json!({"address":preview.address,"network":preview.network,"fingerprint":preview.fingerprint,"expires":preview.expires}),
                )
            }
            "pair" => {
                wire::fields(&value, &["op", "invitation"])?;
                let client = phone::PhoneClient::pair(wire::text(&value, "invitation")?, self.net)?;
                client
                    .save(&self.connection_file)
                    .map_err(|_| "phone-connection-save")?;
                self.remote = Some(client.address());
                self.endpoint = Some(Endpoint::phone(client));
                self.pending = None;
                Ok(json!({"endpoint":self.remote,"network":self.net.name()}))
            }
            "disconnect" => {
                wire::fields(&value, &["op"])?;
                erase_if_present(&self.connection_file)?;
                self.remote = None;
                self.endpoint = None;
                self.pending = None;
                Ok(json!({"disconnected":true}))
            }
            "balance" => {
                wire::fields(&value, &["op"])?;
                let address = self.address()?;
                Ok(self.endpoint()?.wallet_view(&address, false)?["balance"].clone())
            }
            "wallet-view" => {
                wire::fields(&value, &["op", "history"])?;
                let history = value["history"].as_bool().ok_or("wallet-view-history")?;
                let view = self.endpoint()?.wallet_view(&self.address()?, history)?;
                if history
                    && self
                        .last_snapshot
                        .is_none_or(|last| last.elapsed() >= Duration::from_secs(15))
                    && let Some(key) = &self.cache_key
                {
                    self.last_snapshot = Some(Instant::now());
                    // An optional snapshot can fail independently of a live refresh.
                    let _ = crate::wallet_snapshot::save(&self.cache_path, key, &view);
                }
                Ok(view)
            }
            "history" => {
                wire::fields(&value, &["op", "cursor", "tip"])?;
                self.endpoint()?.history(
                    &self.address()?,
                    value["cursor"].as_str(),
                    value["tip"].as_str(),
                )
            }
            "validate-address" => {
                wire::fields(&value, &["op", "address"])?;
                let address = wire::text(&value, "address")?;
                wallet::decode_address(self.net, address)?;
                Ok(json!({"address":address,"network":self.net.name()}))
            }
            "prepare" => {
                wire::fields(&value, &["op", "address", "amount"])?;
                self.pending = None;
                let address = wire::text(&value, "address")?;
                let amount = decimal_amount(wire::text(&value, "amount")?)?;
                let public = wallet::public(&self.file, self.net)?;
                let endpoint = self.endpoint()?;
                let intents = Intents::open(&self.file)?;
                if self.track_broadcast && intents.pending_broadcast()?.is_some() {
                    return Err("check-previous-payment".into());
                }
                let mut unresolved = Vec::new();
                for id in intents.ids()? {
                    let status = endpoint.call("transaction", json!({"txid":hex::encode(id)}))?;
                    if !matches!(
                        status["state"].as_str(),
                        Some("confirmed" | "confirmed-pruned")
                    ) {
                        unresolved.push(id);
                    }
                }
                let reserved = intents.reserved(&unresolved)?;
                let (unsigned, fee) =
                    match endpoint.prepare(public, address, amount, wallet::MIN_FEE, &reserved) {
                        Ok(payment) => payment,
                        Err(error) => {
                            let Some(funding) = error.downcast_ref::<wallet::FundingError>() else {
                                return Err(error);
                            };
                            return Ok(json!({"funding":{
                                "required":funding.required.to_string(),
                                "available":funding.available.to_string(),
                                "singlePayment":funding.input_limit.map(|limit| limit.to_string()),
                                "maxInputs":crate::codec::MAX_TX_INPUTS,
                            }}));
                        }
                    };
                let approval = random::<16>()?;
                self.pending = Some(Payment {
                    approval,
                    unsigned,
                    fee,
                    deadline: Instant::now() + Duration::from_secs(120),
                    intents,
                });
                Ok(
                    json!({"approval":hex::encode(approval),"network":self.net.name(),"address":address,
                    "amount":amount.to_string(),"fee":fee.to_string()}),
                )
            }
            "send" => {
                wire::fields(&value, &["op", "approval"])?;
                let saved = self.pending.as_ref().ok_or("payment-review-expired")?;
                if saved.approval != crate::hex_array(wire::text(&value, "approval")?)? {
                    self.pending = None;
                    return Err("payment-review-changed".into());
                }
                let endpoint = self.endpoint.as_ref().ok_or("phone-not-paired")?;
                endpoint.check_input_proofs(&saved.unsigned, saved.fee)?;
                let key = wallet::unlock(&self.file, self.net, password)?;
                let signed = wallet::sign(&saved.unsigned, self.net, &key)?;
                drop(key);
                // Keep the review available through failed authorization. Consume it before
                // recording or broadcasting, since either operation can succeed partially.
                let saved = self.pending.take().ok_or("payment-review-expired")?;
                let id = saved.intents.record(&signed)?;
                if self.track_broadcast {
                    saved.intents.mark_broadcast(id)?;
                }
                let expected = hex::encode(id);
                let status = endpoint.call("submit-tx", json!({"raw":hex::encode(signed)}));
                if status.is_ok_and(|value| value["txid"] == expected)
                    && (!self.track_broadcast || saved.intents.acknowledge_broadcast(id).is_ok())
                {
                    Ok(json!({"txid":expected}))
                } else {
                    Ok(json!({"txid":expected,"uncertain":true}))
                }
            }
            "cancel" => {
                wire::fields(&value, &["op"])?;
                self.pending = None;
                Ok(json!({"cancelled":true}))
            }
            "intents" => {
                wire::fields(&value, &["op"])?;
                let endpoint = self.endpoint()?;
                let intents = Intents::open(&self.file)?;
                let mut rows = Vec::new();
                for id in intents.ids()?.into_iter().take(50) {
                    let id = hex::encode(id);
                    let status = endpoint.call("transaction", json!({"txid":id}))?;
                    rows.push(json!({"txid":id,"state":status["state"],"confirmations":status["confirmations"]}));
                }
                Ok(json!({"entries":rows}))
            }
            "rebroadcast" => {
                wire::fields(&value, &["op", "txid"])?;
                let endpoint = self.endpoint()?;
                let id = crate::hex_array(wire::text(&value, "txid")?)?;
                let intents = Intents::open(&self.file)?;
                let raw = intents.get(id)?;
                if tx_id(&raw) != id {
                    return Err("corrupt-wallet-intent".into());
                }
                let result = endpoint.call("submit-tx", json!({"raw":hex::encode(raw)}))?;
                if result["txid"] != hex::encode(id) {
                    return Err("payment-outcome-unknown".into());
                }
                if self.track_broadcast {
                    intents.acknowledge_broadcast(id)?;
                }
                Ok(result)
            }
            _ => Err("phone-command".into()),
        }
    }
}

fn erase_if_present(path: &Path) -> RunResult<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn decimal_amount(amount: &str) -> RunResult<u64> {
    let (whole, fraction) = amount.split_once('.').unwrap_or((amount, ""));
    if whole.is_empty()
        || whole.len() > 16
        || fraction.len() > 8
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err("amount-precision".into());
    }
    let fraction = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u64>()? * 10u64.pow(8 - fraction.len() as u32)
    };
    Ok(whole
        .parse::<u64>()?
        .checked_mul(COIN)
        .and_then(|value| value.checked_add(fraction))
        .filter(|value| *value <= crate::consensus::MAX_MONEY)
        .ok_or("amount-range")?)
}
