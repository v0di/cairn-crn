use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::{
    RunResult,
    codec::{Id, MAX_BLOCK, MAX_TX, MAX_TX_INPUTS, Outpoint, Tx},
    consensus::{MAX_MONEY, Network, tx_id},
    hex_array,
    node::Engine,
    store::{private_directory, write_new},
    wallet::{self, decode_address, random},
    wire::{self, ADMIN_MAGIC, Budget},
};

const RPC_FILE: &str = "rust-rpc.token";

fn response_amount(value: &Value, key: &str) -> RunResult<u64> {
    response_grains(wire::text(value, key)?)
}

fn response_grains(raw: &str) -> RunResult<u64> {
    if raw.is_empty()
        || raw.len() > MAX_MONEY.ilog10() as usize + 1
        || (raw.len() > 1 && raw.starts_with('0'))
        || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("wallet-response-amount".into());
    }
    let amount: u64 = raw.parse()?;
    if amount > MAX_MONEY {
        return Err("wallet-response-amount".into());
    }
    Ok(amount)
}

fn validate_history(value: &Value) -> RunResult<()> {
    let tip = wire::text(value, "tip")?;
    hex_array::<32>(tip)?;
    if let Some(cursor) = value["cursor"].as_str() {
        hex_array::<6>(cursor)?;
    } else if !value["cursor"].is_null() {
        return Err("wallet-history-response".into());
    }
    // A response carries at most 50 confirmed and 50 unconfirmed records.
    let rows = value["entries"]
        .as_array()
        .filter(|rows| rows.len() <= 100)
        .ok_or("wallet-history-response")?;
    let mut ids = BTreeSet::new();
    for row in rows {
        if !ids.insert(hex_array::<32>(wire::text(row, "txid")?)?) {
            return Err("wallet-history-response".into());
        }
        let net = wire::text(row, "net")?;
        response_grains(net.strip_prefix('-').unwrap_or(net))?;
        if net == "-0" || (!row["time"].is_null() && !row["time"].is_u64()) {
            return Err("wallet-history-response".into());
        }
    }
    Ok(())
}

/// Read the local listener's declared network without contacting it.
pub(crate) fn profile_network(profile: &Path) -> RunResult<Network> {
    let raw = bounded(&profile.join(RPC_FILE), 1024)?;
    let value = wire::decode(&raw)?;
    wire::fields(&value, &["address", "network", "token", "version"])?;
    let network = ["mainnet", "testnet", "regtest"]
        .into_iter()
        .filter_map(|name| Network::named(name).ok())
        .find(|network| value["network"] == network.id)
        .ok_or("rpc-network-version")?;
    Endpoint::for_profile(profile, network)?;
    Ok(network)
}

// The storage lease remains held while node workers drain and redb closes.
pub(crate) fn idle_profile(profile: &Path) -> RunResult<Option<fs::File>> {
    let lease = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(profile.join("rust-profile.lock"))?;
    match lease.try_lock() {
        Ok(()) => Ok(Some(lease)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Request authenticated shutdown and wait for exclusive access to the profile.
pub fn stop_profile(profile: &Path, net: Network) -> RunResult<Option<fs::File>> {
    match idle_profile(profile) {
        Ok(Some(lease)) => return Ok(Some(lease)),
        Ok(None) => {}
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|err| err.kind() == io::ErrorKind::NotFound) =>
        {
            if profile.join(RPC_FILE).try_exists()? {
                return Err("node-profile-lock-missing".into());
            }
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
    let endpoint = Endpoint::for_profile(profile, net)?;
    endpoint.call("shutdown", json!({}))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Some(lease) = idle_profile(profile)? {
            return Ok(Some(lease));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("node-shutdown-timeout".into())
}

pub struct Endpoint {
    connection: Connection,
    net: Network,
}

fn validate_revision(revision: &str) -> RunResult<()> {
    if revision.len() != 32
        || !revision
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("wallet-event-revision".into());
    }
    Ok(())
}

enum Connection {
    Local(SocketAddr, Zeroizing<[u8; 32]>),
    Phone(crate::phone::PhoneClient),
}

impl Endpoint {
    pub fn for_profile(profile: &Path, net: Network) -> RunResult<Self> {
        let raw = bounded(&profile.join(RPC_FILE), 1024).map_err(|error| {
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|source| source.kind() == io::ErrorKind::NotFound)
            {
                "rpc-profile-not-running".into()
            } else {
                error
            }
        })?;
        let value = wire::decode(&raw)?;
        wire::fields(&value, &["address", "network", "token", "version"])?;
        if value["version"] != 1 || value["network"] != net.id {
            return Err("rpc-network-version".into());
        }
        let address: SocketAddr = wire::text(&value, "address")?.parse()?;
        if !address.ip().is_loopback() || address.port() == 0 {
            return Err("rpc-local-only".into());
        }
        Ok(Self {
            connection: Connection::Local(
                address,
                Zeroizing::new(hex_array(wire::text(&value, "token")?)?),
            ),
            net,
        })
    }

    pub fn phone(client: crate::phone::PhoneClient) -> Self {
        Self {
            net: client.network(),
            connection: Connection::Phone(client),
        }
    }

    pub fn network(&self) -> Network {
        self.net
    }

    pub(crate) fn wallet_traffic(&self) -> Option<crate::traffic::Sample> {
        match &self.connection {
            Connection::Phone(client) => client.traffic(),
            Connection::Local(..) => None,
        }
    }

    pub(crate) fn same_local_connection(&self, other: &Self) -> bool {
        match (&self.connection, &other.connection) {
            (Connection::Local(addr, token), Connection::Local(other_addr, other_token)) => {
                self.net.id == other.net.id
                    && addr == other_addr
                    && bool::from(token[..].ct_eq(&other_token[..]))
            }
            _ => false,
        }
    }

    pub fn call(&self, method: &str, params: Value) -> RunResult<Value> {
        let (address, secret) = match &self.connection {
            Connection::Local(address, secret) => (*address, secret),
            Connection::Phone(client) => return client.call(method, params),
        };
        let mut stream = wire::connect(address).map_err(|_| "rpc-connect")?;
        wire::write(
            &mut stream,
            ADMIN_MAGIC,
            &json!({
                "version": 1, "token": hex::encode(**secret), "network": self.net.id,
                "method": method, "params": params,
            }),
        )?;
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut budget = Budget::default();
        while Instant::now() < deadline {
            if let Some(mut result) =
                wire::read(&mut stream, ADMIN_MAGIC, wire::LIMIT, &mut budget)?
            {
                if let Some(error) = result["error"].as_str() {
                    return Err(error.to_owned().into());
                }
                if let Some(value) = result
                    .as_object_mut()
                    .and_then(|object| object.remove("result"))
                {
                    return Ok(value);
                }
                return Err("rpc-response".into());
            }
        }
        Err("rpc-timeout".into())
    }

    pub fn history(
        &self,
        address: &str,
        cursor: Option<&str>,
        tip: Option<&str>,
    ) -> RunResult<Value> {
        let history = self.call(
            "history",
            json!({"address":address,"cursor":cursor,"tip":tip}),
        )?;
        validate_history(&history)?;
        Ok(history)
    }

    pub fn balance(&self, address: &str) -> RunResult<Value> {
        let page = self.coins(address, None)?;
        let mut confirmed = 0u64;
        let mut immature = 0u64;
        let mut reserved = 0u64;
        for coin in &page.rows {
            confirmed = confirmed
                .checked_add(coin.amount)
                .filter(|total| *total <= MAX_MONEY)
                .ok_or("balance-overflow")?;
            if !coin.mature {
                immature += coin.amount;
            } else if coin.reserved {
                reserved += coin.amount;
            }
        }
        Ok(
            json!({"address": address, "tip": page.tip, "confirmed": confirmed.to_string(),
            "unconfirmed": page.unconfirmed, "immature": immature.to_string(),
            "reserved": reserved.to_string(), "spendable": (confirmed - immature - reserved).to_string()}),
        )
    }

    pub fn wallet_view(&self, address: &str, include_history: bool) -> RunResult<Value> {
        match self.call(
            "wallet-view",
            json!({"address":address,"history":include_history}),
        ) {
            Ok(view) => {
                let balance = &view["balance"];
                let tip = wire::text(balance, "tip")?;
                hex_array::<32>(tip)?;
                if balance["network"] != self.net.name()
                    || balance["height"]
                        .as_u64()
                        .is_none_or(|height| height > u64::from(u32::MAX))
                    || (include_history && view["history"]["tip"] != tip)
                {
                    return Err("wallet-view-response".into());
                }
                let confirmed = response_amount(balance, "confirmed")?;
                let immature = response_amount(balance, "immature")?;
                let reserved = response_amount(balance, "reserved")?;
                let spendable = response_amount(balance, "spendable")?;
                response_amount(balance, "unconfirmed")?;
                if confirmed
                    .checked_sub(immature)
                    .and_then(|mature| mature.checked_sub(reserved))
                    != Some(spendable)
                {
                    return Err("wallet-view-breakdown".into());
                }
                if include_history {
                    validate_history(&view["history"])?;
                }
                Ok(view)
            }
            Err(error)
                if matches!(
                    error.to_string().as_str(),
                    "rpc-method" | "phone-method" | "wallet-view-capacity"
                ) =>
            {
                let mut balance = self.balance(address)?;
                let tip = wire::text(&balance, "tip")?.to_owned();
                let status = self.call("status", json!({}))?;
                if status["tip"] != tip {
                    return Err("tip-changed-retry".into());
                }
                balance["height"] = status["height"].clone();
                balance["network"] = json!(self.net.name());
                let history = if include_history {
                    self.history(address, None, Some(&tip))?
                } else {
                    Value::Null
                };
                Ok(json!({"balance":balance,"history":history}))
            }
            Err(error) => Err(error),
        }
    }

    pub fn watch_wallet(&self, known: Option<&str>) -> RunResult<Value> {
        let response = self.call("wallet-change", json!({"known":known}))?;
        validate_revision(wire::text(&response, "revision")?)?;
        Ok(response)
    }

    fn coins(
        &self,
        address: &str,
        spend: Option<(Option<u64>, wallet::PaymentFee, &BTreeSet<Outpoint>)>,
    ) -> RunResult<CoinPage> {
        let mut output = CoinPage {
            tip: String::new(),
            unconfirmed: String::new(),
            rows: Vec::new(),
        };
        let mut available = 0u64;
        let mut seen = BTreeSet::new();
        for page in 0..512 {
            let value = self.call("utxos", json!({"address":address,"page":page}))?;
            let tip = wire::text(&value, "tip")?;
            hex_array::<32>(tip)?;
            if page == 0 {
                output.tip = tip.to_owned();
                output.unconfirmed = response_amount(&value, "unconfirmed")?.to_string();
            } else if output.tip != tip {
                return Err("tip-changed-retry".into());
            }
            let values = value["coins"]
                .as_array()
                .filter(|coins| coins.len() <= 128)
                .ok_or("wallet-coin-page")?;
            for item in values {
                let point = Outpoint {
                    id: hex_array(wire::text(item, "txid")?)?,
                    index: u32::try_from(item["index"].as_u64().ok_or("coin-index")?)?,
                };
                if !seen.insert(point) {
                    return Err("wallet-coin-duplicate".into());
                }
                let amount = response_amount(item, "amount")?;
                if amount == 0 {
                    return Err("wallet-coin-amount".into());
                }
                let mature = item["mature"].as_bool().ok_or("coin-maturity")?;
                let reserved = item["reserved"].as_bool().ok_or("coin-reserved")?;
                if let Some((_, _, excluded)) = spend {
                    if !mature || reserved || excluded.contains(&point) {
                        continue;
                    }
                    available = available
                        .checked_add(amount)
                        .filter(|total| *total <= crate::consensus::MAX_MONEY)
                        .ok_or("balance-overflow")?;
                }
                output.rows.push(WalletCoin {
                    point,
                    amount,
                    mature,
                    reserved,
                });
            }
            let last = !value["next"].as_bool().ok_or("wallet-coin-page")?;
            if let Some((amount, fee, _)) = spend {
                output.rows.sort_unstable_by(|a, b| {
                    b.amount.cmp(&a.amount).then_with(|| a.point.cmp(&b.point))
                });
                output.rows.truncate(usize::from(MAX_TX_INPUTS));
                let Some(amount) = amount else {
                    if last {
                        return Ok(output);
                    }
                    continue;
                };
                let mut combined = 0u64;
                for (index, coin) in output.rows.iter().enumerate() {
                    combined = combined
                        .checked_add(coin.amount)
                        .ok_or("balance-overflow")?;
                    if combined >= fee.required(amount, index + 1)? {
                        return Ok(output);
                    }
                }
                if last {
                    let required = fee.required(amount, output.rows.len().max(1))?;
                    return Err(wallet::FundingError {
                        required,
                        available,
                        input_limit: (available >= required).then_some(combined),
                    }
                    .into());
                }
            } else if last {
                return Ok(output);
            }
        }
        Err("wallet-page-capacity".into())
    }

    pub fn prepare(
        &self,
        public: Id,
        to: &str,
        amount: u64,
        fee: u64,
        reserved: &BTreeSet<Outpoint>,
    ) -> RunResult<(Vec<u8>, u64)> {
        self.prepare_with_fee(public, to, amount, wallet::PaymentFee::Fixed(fee), reserved)
    }

    pub fn prepare_rate(
        &self,
        public: Id,
        to: &str,
        amount: u64,
        rate: crate::fees::FeeRate,
        reserved: &BTreeSet<Outpoint>,
    ) -> RunResult<(Vec<u8>, u64)> {
        self.prepare_with_fee(public, to, amount, wallet::PaymentFee::Rate(rate), reserved)
    }

    fn prepare_with_fee(
        &self,
        public: Id,
        to: &str,
        amount: u64,
        fee: wallet::PaymentFee,
        reserved: &BTreeSet<Outpoint>,
    ) -> RunResult<(Vec<u8>, u64)> {
        let source = wallet::address(self.net, public)?;
        let recipient = decode_address(self.net, to)?;
        fee.required(amount, 1)?;
        let page = self.coins(&source, Some((Some(amount), fee, reserved)))?;
        let (raw, actual) = wallet::construct_with_fee(
            self.net,
            public,
            recipient,
            amount,
            fee,
            page.rows.iter().map(|coin| (coin.point, coin.amount)),
        )?;
        self.check_input_proofs(&raw, actual)?;
        if self.call("status", json!({}))?["tip"] != page.tip {
            return Err("tip-changed-retry".into());
        }
        Ok((raw, actual))
    }

    pub fn prepare_max(
        &self,
        public: Id,
        to: &str,
        rate: crate::fees::FeeRate,
        reserved: &BTreeSet<Outpoint>,
    ) -> RunResult<(Vec<u8>, u64, u64)> {
        let source = wallet::address(self.net, public)?;
        let recipient = decode_address(self.net, to)?;
        let fee = wallet::PaymentFee::Rate(rate);
        let page = self.coins(&source, Some((None, fee, reserved)))?;
        let amount = fee.maximum(page.rows.iter().map(|coin| coin.amount))?;
        let (raw, actual) = wallet::construct_with_fee(
            self.net,
            public,
            recipient,
            amount,
            fee,
            page.rows.iter().map(|coin| (coin.point, coin.amount)),
        )?;
        self.check_input_proofs(&raw, actual)?;
        if self.call("status", json!({}))?["tip"] != page.tip {
            return Err("tip-changed-retry".into());
        }
        Ok((raw, actual, amount))
    }

    pub(crate) fn fee_preview(
        &self,
        public: Id,
        draft: Option<(Id, Option<u64>)>,
        custom: &str,
    ) -> RunResult<Value> {
        use crate::fees::{FeeRate, Selection, TARGETS};
        use wallet::PaymentFee;

        let quotes = self.fee_estimates()?;
        let page = if draft.is_some() {
            let source = wallet::address(self.net, public)?;
            Some(self.coins(
                &source,
                Some((None, PaymentFee::Rate(FeeRate::new(0)?), &BTreeSet::new())),
            )?)
        } else {
            None
        };
        let mut options = serde_json::Map::new();
        for priority in TARGETS.map(|(name, _)| name).into_iter().chain(["custom"]) {
            if priority == "custom" && FeeRate::parse(custom).is_err() {
                continue;
            }
            let choice = Selection::from_quotes(
                &quotes,
                priority,
                custom,
                self.net.block_interval_seconds(),
            )?;
            let rate = choice.rate;
            let mut option = choice.details;
            option["example"] = json!(draft.is_none());
            option["fee"] = if let (Some((recipient, amount)), Some(page)) = (draft, &page) {
                let fee = PaymentFee::Rate(rate);
                let amount = match amount {
                    Some(value) => Ok(value),
                    None => fee.maximum(page.rows.iter().map(|coin| coin.amount)),
                };
                match amount.and_then(|value| {
                    wallet::construct_with_fee(
                        self.net,
                        public,
                        recipient,
                        value,
                        fee,
                        page.rows.iter().map(|coin| (coin.point, coin.amount)),
                    )
                }) {
                    Ok((raw, amount)) if amount >= choice.minimum.payment_fee(raw.len())? => {
                        json!(amount.to_string())
                    }
                    Ok(_) => {
                        option["warning"] = json!("Below this node's relay minimum");
                        Value::Null
                    }
                    Err(error)
                        if matches!(
                            error.to_string().as_str(),
                            "insufficient-funds" | "amount-range" | "dust-or-fee"
                        ) || error.downcast_ref::<wallet::FundingError>().is_some() =>
                    {
                        Value::Null
                    }
                    Err(error) => return Err(error),
                }
            } else {
                json!(
                    rate.payment_fee(crate::codec::transaction_size(1, 2))?
                        .to_string()
                )
            };
            options.insert(priority.into(), option);
        }
        Ok(json!({"options":options}))
    }

    pub fn fee_estimates(&self) -> RunResult<Value> {
        match self.call("fee-estimates", json!({})) {
            Err(error) if matches!(error.to_string().as_str(), "rpc-method" | "phone-method") => {
                Ok(crate::fees::estimates(
                    &[],
                    Vec::new(),
                    crate::fees::FeeRate::new(0)?,
                    false,
                    self.net.block_interval_seconds(),
                ))
            }
            result => result,
        }
    }

    pub(crate) fn verified_input_total(&self, tx: &Tx<'_>) -> RunResult<u64> {
        if tx.network != self.net.id {
            return Err("tx-network".into());
        }
        let mut total_in = 0u64;
        let mut seen = BTreeSet::new();
        for input in &tx.inputs {
            if !seen.insert(input.point) {
                return Err("duplicate-input".into());
            }
            let source = self.call("transaction", json!({"txid":hex::encode(input.point.id)}))?;
            if source["state"] != "confirmed" {
                return Err("previous-transaction-proof-unavailable".into());
            }
            let raw = wire::from_hex(&source, "raw", MAX_TX)?;
            if tx_id(&raw) != input.point.id {
                return Err("previous-transaction-id-mismatch".into());
            }
            let decoded = Tx::decode(&raw)?;
            let amount = decoded
                .outputs
                .get(input.point.index as usize)
                .filter(|coin| coin.owner == input.owner)
                .ok_or("previous-output-mismatch")?
                .amount;
            total_in = total_in.checked_add(amount).ok_or("input-overflow")?;
        }
        Ok(total_in)
    }

    pub fn check_input_proofs(&self, raw: &[u8], expected_fee: u64) -> RunResult<()> {
        let tx = Tx::decode(raw)?;
        let total_in = self.verified_input_total(&tx)?;
        let total_out = tx
            .outputs
            .iter()
            .try_fold(0u64, |total, output| total.checked_add(output.amount))
            .ok_or("output-overflow")?;
        if total_in.checked_sub(total_out) != Some(expected_fee) {
            return Err("actual-fee-mismatch".into());
        }
        Ok(())
    }
}

struct WalletCoin {
    point: Outpoint,
    amount: u64,
    mature: bool,
    reserved: bool,
}

struct CoinPage {
    tip: String,
    unconfirmed: String,
    rows: Vec<WalletCoin>,
}

pub fn bounded(path: &Path, limit: usize) -> RunResult<Vec<u8>> {
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err("regular-file-required".into());
    }
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("regular-file-required".into());
    }
    let mut raw = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut raw)?;
    if raw.len() > limit {
        return Err("file-too-large".into());
    }
    Ok(raw)
}

pub struct Admin {
    listener: TcpListener,
    address: SocketAddr,
    secret: Zeroizing<[u8; 32]>,
    identity_file: PathBuf,
}

impl Admin {
    pub fn bind(dir: &Path, net: Network, port: u16) -> RunResult<Self> {
        private_directory(dir)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let secret = Zeroizing::new(random::<32>()?);
        let identity_file = dir.join(RPC_FILE);
        match fs::remove_file(&identity_file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        write_new(
            &identity_file,
            &serde_json::to_vec(&json!({
                "version":1,"address":address.to_string(),"network":net.id,"token":hex::encode(*secret),
            }))?,
        )?;
        Ok(Self {
            listener,
            address,
            secret,
            identity_file,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn serve(self, engine: Arc<Engine>) -> RunResult<()> {
        let mut workers: Vec<JoinHandle<()>> = Vec::new();
        while engine.running() {
            for i in (0..workers.len()).rev() {
                if workers[i].is_finished() {
                    let _ = workers.swap_remove(i).join();
                }
            }
            if workers.len() < 8
                && let Ok((stream, source)) = self.listener.accept()
                && source.ip().is_loopback()
            {
                let engine = engine.clone();
                let secret = self.secret.clone();
                workers.push(
                    thread::Builder::new()
                        .name("cairn-admin".into())
                        .stack_size(512 * 1024)
                        .spawn(move || {
                            let _ = serve_one(&engine, &secret, stream);
                        })?,
                );
            }
            thread::sleep(Duration::from_millis(10));
        }
        for worker in workers {
            let _ = worker.join();
        }
        Ok(())
    }
}

impl Drop for Admin {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.identity_file);
    }
}

fn serve_one(engine: &Engine, secret: &[u8; 32], mut stream: TcpStream) -> RunResult<()> {
    wire::configure(&stream)?;
    let mut budget = Budget::default();
    let limit = Instant::now() + Duration::from_secs(3);
    while Instant::now() < limit && engine.running() {
        if let Some(request) = wire::read(&mut stream, ADMIN_MAGIC, wire::LIMIT, &mut budget)? {
            let auth = (|| -> RunResult<bool> {
                wire::fields(
                    &request,
                    &["version", "network", "token", "method", "params"],
                )?;
                let provided = hex_array::<32>(wire::text(&request, "token")?)?;
                Ok(bool::from(secret.ct_eq(&provided))
                    && request["version"] == 1
                    && request["network"] == engine.store.net.id)
            })();
            if !matches!(auth, Ok(true)) {
                return wire::write(
                    &mut stream,
                    ADMIN_MAGIC,
                    &json!({"error":"rpc-authentication"}),
                );
            }
            let method = wire::text(&request, "method")?;
            let result = match dispatch(engine, method, &request["params"]) {
                Ok(mut response) => {
                    if method == "status" {
                        response["peerTraffic"] = json!(engine.peer_traffic.sample());
                    }
                    json!({"result":response})
                }
                Err(error) => json!({"error":error.to_string()}),
            };
            wire::write(&mut stream, ADMIN_MAGIC, &result)?;
            if method == "shutdown" && result.get("result").is_some() {
                engine.stop.store(true, Ordering::Release);
            }
            return Ok(());
        }
    }
    Err("rpc-timeout".into())
}

pub(crate) fn dispatch(engine: &Engine, method: &str, params: &Value) -> RunResult<Value> {
    let net = engine.store.net;
    match method {
        "status" | "peers" | "shutdown" | "fee-estimates" => {
            wire::fields(params, &[])?;
            match method {
                "status" => engine.status(),
                "peers" => engine.peers(),
                "fee-estimates" => engine.fee_estimates(),
                _ => Ok(json!({"stopping":true})),
            }
        }
        "utxos" => {
            wire::fields(params, &["address", "page"])?;
            let owner = decode_address(net, wire::text(params, "address")?)?;
            let page = usize::try_from(params["page"].as_u64().ok_or("page-index")?)?;
            engine.coin_page(owner, page)
        }
        "wallet-change" => {
            wire::fields(params, &["known"])?;
            let known = if params["known"].is_null() {
                None
            } else {
                let revision = wire::text(params, "known")?;
                validate_revision(revision)?;
                Some(revision)
            };
            Ok(json!({"revision":engine.wallet_change(known)?}))
        }
        "wallet-view" => {
            wire::fields(params, &["address", "history"])?;
            let owner = decode_address(net, wire::text(params, "address")?)?;
            let history = params["history"].as_bool().ok_or("wallet-view-history")?;
            engine.wallet_view(owner, history)
        }
        "history" => {
            wire::fields(params, &["address", "cursor", "tip"])?;
            let owner = decode_address(net, wire::text(params, "address")?)?;
            let cursor = if params["cursor"].is_null() {
                None
            } else {
                Some(hex_array(wire::text(params, "cursor")?)?)
            };
            let tip = if params["tip"].is_null() {
                None
            } else {
                Some(hex_array(wire::text(params, "tip")?)?)
            };
            if cursor.is_some() && tip.is_none() {
                return Err("history-tip-required".into());
            }
            engine.wallet_history(owner, cursor, tip)
        }
        "phone-info" => {
            wire::fields(params, &[])?;
            engine
                .phone_info
                .clone()
                .ok_or_else(|| "phone-listener-disabled".into())
        }
        "transaction" => {
            wire::fields(params, &["txid"])?;
            engine.transaction(hex_array(wire::text(params, "txid")?)?)
        }
        "block-fees" => {
            wire::fields(params, &["block"])?;
            engine
                .store
                .block_fees(hex_array(wire::text(params, "block")?)?)
        }
        "submit-tx" => {
            wire::fields(params, &["raw"])?;
            let id = engine.submit_tx(wire::from_hex(params, "raw", MAX_TX)?)?;
            Ok(json!({"txid":hex::encode(id)}))
        }
        "submit-block" => {
            wire::fields(params, &["raw"])?;
            let accepted = engine.submit_block(&wire::from_hex(params, "raw", MAX_BLOCK)?)?;
            Ok(
                json!({"id":hex::encode(accepted.id),"selected":accepted.selected,"new":accepted.new}),
            )
        }
        "template" => {
            wire::fields(
                params,
                if params.get("time").is_some() {
                    &["address", "time"]
                } else {
                    &["address"]
                },
            )?;
            let owner = decode_address(net, wire::text(params, "address")?)?;
            let time = params
                .get("time")
                .map(|value| {
                    value
                        .as_str()
                        .ok_or("template-time")?
                        .parse()
                        .map_err(|_| "template-time")
                })
                .transpose()?;
            Ok(json!({"raw":hex::encode(engine.template(owner,time)?)}))
        }
        _ => Err("rpc-method".into()),
    }
}

#[cfg(test)]
mod history_response_tests {
    use super::*;

    #[test]
    fn history_amounts_and_page_structure_are_bounded() -> RunResult<()> {
        let mut history = json!({"tip":"11".repeat(32), "cursor":null,
            "entries":[{"txid":"22".repeat(32),"net":format!("-{MAX_MONEY}"), "time":42}]});
        validate_history(&history)?;
        let row = history["entries"][0].clone();
        for bad in [
            (MAX_MONEY + 1).to_string(),
            "-0".into(),
            "00".into(),
            "1".repeat(180),
        ] {
            history["entries"][0]["net"] = json!(bad);
            assert!(validate_history(&history).is_err());
        }
        history["entries"] = json!([row.clone(), row.clone()]);
        assert!(validate_history(&history).is_err());
        history["entries"] = json!([row]);
        history["cursor"] = json!("ab".repeat(5));
        assert!(validate_history(&history).is_err());
        Ok(())
    }
}
