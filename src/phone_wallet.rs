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
    codec::Id,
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

    pub(crate) fn current_endpoint_missing(&self) -> bool {
        self.endpoint.is_none()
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

    pub(crate) fn traffic(&self) -> Option<crate::traffic::Sample> {
        self.endpoint.as_ref()?.wallet_traffic()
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
            Some("mempool" | "confirmed" | "confirmed-pruned" | "replaced")
        ) {
            intents.acknowledge_broadcast(id_bytes)?;
        }
        Ok(json!({"txid": id, "state": result["state"], "confirmations": result["confirmations"]}))
    }

    fn pending_activity(&self, endpoint: &Endpoint, owner: Id, history: &mut Value) {
        if history["pendingSupported"] == true {
            return;
        }
        // The fee-market node before this marker also reports pending rows on its first page.
        let capable = endpoint
            .call("status", json!({}))
            .is_ok_and(|state| state["mempoolBytes"].is_u64());
        history["pendingSupported"] = json!(capable);
        let Some(entries) = history["entries"].as_array_mut() else {
            return;
        };
        let Ok(intents) = Intents::open(&self.file) else {
            return;
        };
        let Ok(recent) = intents.recent(8) else {
            return;
        };
        let mut pending = Vec::new();
        for (id, time) in recent {
            let id_hex = hex::encode(id);
            if entries.iter().any(|row| row["txid"] == id_hex) {
                continue;
            }
            let Ok(status) = endpoint.call("transaction", json!({"txid":id_hex})) else {
                break;
            };
            if status["state"] != "mempool" {
                continue;
            }
            let row = (|| -> RunResult<Value> {
                let raw = intents.get(id)?;
                let tx = crate::codec::Tx::decode(&raw)?;
                if !tx.inputs.iter().all(|input| input.owner == owner) {
                    return Err("wallet-intent-owner".into());
                }
                let debit = endpoint.verified_input_total(&tx)?;
                let (credit, total) = tx
                    .outputs
                    .iter()
                    .try_fold((0u64, 0u64), |(credit, total), output| {
                        Some((
                            credit.checked_add(if output.owner == owner {
                                output.amount
                            } else {
                                0
                            })?,
                            total.checked_add(output.amount)?,
                        ))
                    })
                    .ok_or("output-overflow")?;
                let fee = debit.checked_sub(total).ok_or("actual-fee-mismatch")?;
                Ok(json!({
                    "txid":id_hex, "time":time, "status":"pending", "confirmations":0, "coinbase":false,
                    "net":(i128::from(credit)-i128::from(debit)).to_string(), "fee":fee.to_string()
                }))
            })();
            if let Ok(row) = row {
                pending.push(row);
            }
        }
        entries.splice(..0, pending);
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
                    | "fee-preview"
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
            "inspect-connection-code" => {
                wire::fields(&value, &["op", "code"])?;
                Ok(serde_json::to_value(phone::ConnectionDetails::decode(
                    wire::text(&value, "code")?,
                )?)?)
            }
            "connect-node" | "replace-node-trust" => {
                wire::fields(&value, &["op", "address", "fingerprint"])?;
                let details = phone::ConnectionDetails::new(
                    wire::text(&value, "address")?,
                    self.net,
                    wire::text(&value, "fingerprint")?,
                )?;
                let trust = details.trust()?;
                let needs_confirmation = if self.connection_file.is_file() {
                    match phone::PhoneClient::open(&self.connection_file, self.net) {
                        Ok(old) => old.address() == details.address && old.trust() != trust,
                        Err(_) => true,
                    }
                } else {
                    false
                };
                if needs_confirmation && operation != "replace-node-trust" {
                    return Err("node-trust-confirmation".into());
                }
                if !needs_confirmation && operation == "replace-node-trust" {
                    return Err("node-trust-selection".into());
                }
                let client =
                    phone::PhoneClient::connect(&details.address, &details.fingerprint, self.net)?;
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
                let endpoint = self.endpoint()?;
                let mut view = endpoint.wallet_view(&self.address()?, history)?;
                if history {
                    self.pending_activity(
                        endpoint,
                        wallet::public(&self.file, self.net)?,
                        &mut view["history"],
                    );
                }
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
                let endpoint = self.endpoint()?;
                let mut history = endpoint.history(
                    &self.address()?,
                    value["cursor"].as_str(),
                    value["tip"].as_str(),
                )?;
                self.pending_activity(
                    endpoint,
                    wallet::public(&self.file, self.net)?,
                    &mut history,
                );
                Ok(history)
            }
            "validate-address" => {
                wire::fields(&value, &["op", "address"])?;
                let address = wire::text(&value, "address")?;
                wallet::decode_address(self.net, address)?;
                Ok(json!({"address":address,"network":self.net.name()}))
            }
            "prepare" => {
                self.pending = None;
                let priced = value.get("feePriority").is_some();
                wire::fields(
                    &value,
                    if priced {
                        &["op", "address", "amount", "feePriority", "feeRate"]
                    } else {
                        &["op", "address", "amount"]
                    },
                )?;
                let address = wire::text(&value, "address")?;
                let requested = wire::text(&value, "amount")?;
                let amount = if requested == "max" {
                    None
                } else {
                    Some(decimal_amount(requested)?)
                };
                let public = wallet::public(&self.file, self.net)?;
                let endpoint = self.endpoint()?;
                let fee_choice = if priced {
                    Some(crate::fees::Selection::from_quotes(
                        &endpoint.fee_estimates()?,
                        wire::text(&value, "feePriority")?,
                        wire::text(&value, "feeRate")?,
                        self.net.block_interval_seconds(),
                    )?)
                } else {
                    None
                };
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
                let prepared = match (&fee_choice, amount) {
                    (Some(choice), None) => {
                        endpoint.prepare_max(public, address, choice.rate, &reserved)
                    }
                    (Some(choice), Some(amount)) => endpoint
                        .prepare_rate(public, address, amount, choice.rate, &reserved)
                        .map(|(raw, fee)| (raw, fee, amount)),
                    (None, Some(amount)) => endpoint
                        .prepare(public, address, amount, wallet::MIN_FEE, &reserved)
                        .map(|(raw, fee)| (raw, fee, amount)),
                    (None, None) => return Err("max-requires-fee-rate".into()),
                };
                let (unsigned, fee, amount) = match prepared {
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
                let bytes = unsigned.len();
                if let Some(choice) = &fee_choice
                    && fee < choice.minimum.payment_fee(bytes)?
                {
                    return Err("fee-rate-below-policy".into());
                }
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
                    "amount":amount.to_string(),"fee":fee.to_string(),"bytes":bytes,
                    "feeRate":crate::fees::effective_rate(fee, bytes).to_string(),
                    "feeSelection":fee_choice.map(|choice| choice.details)}),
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
                if crate::codec::Tx::decode(&signed)?.unsigned() != saved.unsigned {
                    return Err("payment-review-changed".into());
                }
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
            "fee-preview" => {
                wire::fields(&value, &["op", "address", "amount", "feeRate"])?;
                let recipient =
                    wallet::decode_address(self.net, wire::text(&value, "address")?).ok();
                let amount = match wire::text(&value, "amount")? {
                    "max" => Some(None),
                    text => decimal_amount(text)
                        .ok()
                        .filter(|amount| *amount >= wallet::DUST)
                        .map(Some),
                };
                self.endpoint()?.fee_preview(
                    wallet::public(&self.file, self.net)?,
                    recipient.zip(amount),
                    wire::text(&value, "feeRate")?,
                )
            }
            "fee-estimates" => {
                wire::fields(&value, &["op"])?;
                self.endpoint()?.fee_estimates()
            }
            "payment-status" => {
                wire::fields(&value, &["op", "txid"])?;
                self.transaction_status(wire::text(&value, "txid")?)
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
