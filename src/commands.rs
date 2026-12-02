use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, IsTerminal, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread,
};

use serde_json::{Value, json};
use zeroize::Zeroizing;

use cairn_rust::{
    RunResult,
    codec::{HEADER_BYTES, Header, MAX_BLOCK, MAX_TX, Tx},
    consensus::{MAX_HASHES, Network, block_id, scan, tx_id},
    fees::{self, FeeRate},
    hex_array,
    node::{self, Engine, PeerOptions, PoolPolicy},
    now,
    rpc::{self, Admin, Endpoint},
    store::{DEFAULT_DISK, MAX_GRAPH, Store, private_directory, write_new},
    wallet::{self, Intents},
    wire,
};

pub const HELP: &str = "+Cairn Rust node, miner and wallet
  node init|start|status|peers|fee-estimates|block-fees|shutdown
  wallet create|address|validate|backup|restore|balance|history|rescan|intents|rebroadcast
  wallet-endpoint info     Show the wallet address and certificate fingerprint
  tx construct|inspect|sign|broadcast|transfer|status
  mine work|local|template|submit|status
  chain verify|integrity|import|export|reindex
  genesis show
  scan HEADER HASHES | replay NETWORK DIRECTORY [INCUMBENT]

Node, wallet and chain commands require --network mainnet|testnet|regtest.
Default profile: var/rust2-mainnet-37m, var/rust2-testnet-37m, or var/rust2-regtest-37m.
Specify --dir DIRECTORY to override.
Node start options: --bind IP --port PORT --rpc-port PORT --peer HOST:PORT
                    --connect-only --allow-local --prune-keep BLOCKS --max-disk-mib MIB
                    --wallet-bind IP:PORT --wallet-advertise HOST:PORT
                    --wallet-tls-cert PEM --wallet-tls-key PEM
Wallet options: --wallet FILE --file FILE --out FILE --password-stdin
Transfers require --address ADDRESS --amount GRAINS|max --yes. Choose --fee GRAINS,
--fee-rate GRAINS_PER_KB, or --priority economy|standard|priority (default standard).
Local policy: --min-relay-rate GRAINS_PER_KB --mempool-mib MIB --mempool-count N
              --mempool-expiry-seconds SECONDS --replace-by-fee
Mining: --address ADDRESS [--count N]. Local mining is confined to Regtest.
Example: cairn-rust node start --network regtest --dir var/demo --allow-local";

const SWITCHES: &[&str] = &[
    "allow-local",
    "connect-only",
    "password-stdin",
    "yes",
    "replace-by-fee",
];

struct Options(BTreeMap<String, Vec<String>>);

impl Options {
    fn parse(args: &[String]) -> RunResult<Self> {
        let mut items = BTreeMap::<String, Vec<String>>::new();
        let mut parts = args.iter();
        while let Some(option) = parts.next() {
            let name = option.strip_prefix("--").ok_or("expected-option")?;
            let value = if SWITCHES.contains(&name) {
                String::new()
            } else {
                parts
                    .next()
                    .filter(|arg| !arg.starts_with("--"))
                    .ok_or("missing-option-value")?
                    .clone()
            };
            if name != "peer" && items.contains_key(name) {
                return Err("duplicate-option".into());
            }
            items.entry(name.into()).or_default().push(value);
        }
        Ok(Self(items))
    }

    fn one(&mut self, key: &str) -> Option<String> {
        self.0.remove(key).and_then(|mut items| items.pop())
    }
    fn path(&mut self, key: &str) -> RunResult<PathBuf> {
        Ok(PathBuf::from(self.require(key)?))
    }
    fn require(&mut self, key: &str) -> RunResult<String> {
        self.one(key).ok_or_else(|| format!("missing-{key}").into())
    }
    fn flag(&mut self, key: &str) -> bool {
        self.one(key).is_some()
    }
    fn number<T: std::str::FromStr>(&mut self, key: &str, default: T) -> RunResult<T> {
        self.one(key)
            .map(|item| item.parse().map_err(|_| format!("invalid-{key}").into()))
            .unwrap_or(Ok(default))
    }
    fn finish(&self) -> RunResult<()> {
        if let Some(key) = self.0.keys().next() {
            return Err(format!("unexpected-option:{key}").into());
        }
        Ok(())
    }
}

fn password(from_stdin: bool) -> RunResult<Zeroizing<Vec<u8>>> {
    if from_stdin {
        let mut bytes = Zeroizing::new(Vec::new());
        std::io::stdin()
            .lock()
            .take(1026)
            .read_until(b'\n', &mut bytes)?;
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        if !(12..=1024).contains(&bytes.len()) {
            return Err("password-length-12-to-1024".into());
        }
        Ok(bytes)
    } else {
        if !std::io::stdin().is_terminal() {
            return Err("terminal-or-password-stdin-required".into());
        }
        Ok(Zeroizing::new(
            rpassword::prompt_password("Wallet password: ")?.into_bytes(),
        ))
    }
}

fn store_options(options: &mut Options) -> RunResult<(Option<u32>, u64)> {
    let keep = options
        .one("prune-keep")
        .map(|item| item.parse::<u32>())
        .transpose()?;
    let disk = options.number("max-disk-mib", DEFAULT_DISK / (1024 * 1024))?;
    Ok((keep, disk.checked_mul(1024 * 1024).ok_or("disk-overflow")?))
}

fn node_start(options: &mut Options, net: Network, directory: &Path) -> RunResult<Value> {
    let default = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let bind = options.number("bind", default)?;
    let port = options.number("port", net.port())?;
    let port_rpc = options.number("rpc-port", net.port() + 1)?;
    let allow_local = options.flag("allow-local");
    let connect_only = options.flag("connect-only");
    let (keep, disk) = store_options(options)?;
    let defaults = PoolPolicy::default();
    let policy = PoolPolicy {
        max_bytes: options
            .number("mempool-mib", defaults.max_bytes / (1024 * 1024))?
            .checked_mul(1024 * 1024)
            .ok_or("mempool-policy-range")?,
        max_transactions: options.number("mempool-count", defaults.max_transactions)?,
        minimum_rate: FeeRate::new(options.number("min-relay-rate", 0u64)?)?,
        lifetime: std::time::Duration::from_secs(
            options.number("mempool-expiry-seconds", defaults.lifetime.as_secs())?,
        ),
        replace_by_fee: options.flag("replace-by-fee"),
    };
    let configured = options.0.remove("peer").unwrap_or_default();
    let phone = match (options.one("wallet-bind"), options.one("wallet-advertise")) {
        (None, None) => None,
        (Some(bind), Some(endpoint)) => Some((bind.parse()?, endpoint)),
        _ => return Err("phone-bind-and-advertise-required".into()),
    };
    let pem = match (
        options.one("wallet-tls-cert"),
        options.one("wallet-tls-key"),
    ) {
        (None, None) => None,
        (Some(cert), Some(key)) if phone.is_some() => {
            Some((PathBuf::from(cert), PathBuf::from(key)))
        }
        _ => return Err("phone-tls-options".into()),
    };
    options.finish()?;
    if configured.len() > 32 || (connect_only && configured.is_empty()) {
        return Err("seed-options".into());
    }
    let mut seeds = Vec::<SocketAddr>::new();
    for entry in configured {
        if entry.len() > 253 {
            return Err("seed-length".into());
        }
        for address in entry.to_socket_addrs()?.take(8) {
            if address.port() == 0 || seeds.contains(&address) {
                continue;
            }
            seeds.push(address);
        }
    }
    if connect_only && seeds.is_empty() {
        return Err("seed-resolve".into());
    }
    let store = Store::open(directory, net, keep, disk)?;
    let listener = TcpListener::bind((bind, port))?;
    let port = listener.local_addr()?.port();
    let admin = Admin::bind(directory, net, port_rpc)?;
    let rpc_port = admin.address().port();
    let mut engine = Engine::new(store).with_pool_policy(policy)?;
    let gateway = phone
        .map(|(bind, endpoint)| {
            cairn_rust::phone::Gateway::bind(
                bind,
                &endpoint,
                net,
                directory,
                pem.as_ref()
                    .map(|(cert, key)| (cert.as_path(), key.as_path())),
            )
        })
        .transpose()?;
    let gateway_port = gateway
        .as_ref()
        .map(|gateway| gateway.address().map(|a| a.port()))
        .transpose()?;
    engine.phone_info = gateway.as_ref().map(cairn_rust::phone::Gateway::info);
    let engine = Arc::new(engine);
    let gateway = gateway
        .map(|gateway| {
            let engine = engine.clone();
            thread::Builder::new()
                .name("cairn-phone-listener".into())
                .spawn(move || gateway.serve(engine))
        })
        .transpose()?;
    let admin_engine = engine.clone();
    let admin = thread::Builder::new()
        .name("cairn-admin-listener".into())
        .spawn(move || {
            let result = admin.serve(admin_engine.clone());
            admin_engine.stop.store(true, Ordering::Release);
            result
        })?;
    println!(
        "{}",
        json!({"ready":true,"network":net.name(),"port":port,"rpcPort":rpc_port,"walletPort":gateway_port})
    );
    std::io::stdout().flush()?;
    let result = node::serve(
        engine.clone(),
        listener,
        PeerOptions {
            seeds,
            allow_local,
            connect_only,
        },
    );
    engine.stop.store(true, Ordering::Release);
    admin.join().map_err(|_| "admin-worker")??;
    if let Some(gateway) = gateway {
        gateway.join().map_err(|_| "phone-worker")??;
    }
    result?;
    Ok(json!({"stopped":true}))
}

fn wallet_command(
    command: &str,
    options: &mut Options,
    net: Network,
    directory: &Path,
) -> RunResult<Value> {
    if command == "validate" {
        let address = options.require("address")?;
        options.finish()?;
        wallet::decode_address(net, &address)?;
        return Ok(json!({"valid":true,"network":net.name(),"address":address}));
    }
    let file = options.path("wallet")?;
    match command {
        "create" => {
            let stdin = options.flag("password-stdin");
            options.finish()?;
            let address = wallet::create(&file, net, &password(stdin)?)?;
            Ok(json!({"address":address,"network":net.name()}))
        }
        "restore" => {
            let source = options.path("file")?;
            let stdin = options.flag("password-stdin");
            options.finish()?;
            Ok(
                json!({"address":wallet::restore(&source,&file,net,&password(stdin)?)?,"network":net.name()}),
            )
        }
        "backup" => {
            let out = options.path("out")?;
            options.finish()?;
            wallet::backup(&file, &out, net)?;
            Ok(json!({"encrypted":true}))
        }
        "address" | "balance" | "rescan" => {
            options.finish()?;
            let address = wallet::address(net, wallet::public(&file, net)?)?;
            if command == "address" {
                return Ok(json!({"network":net.name(),"address":address}));
            }
            Endpoint::for_profile(directory, net)?.balance(&address)
        }
        "history" => {
            let cursor = options.one("cursor");
            let tip = options.one("tip");
            options.finish()?;
            let address = wallet::address(net, wallet::public(&file, net)?)?;
            Endpoint::for_profile(directory, net)?.history(
                &address,
                cursor.as_deref(),
                tip.as_deref(),
            )
        }
        "intents" => {
            options.finish()?;
            let endpoint = Endpoint::for_profile(directory, net)?;
            let intents = Intents::open(&file)?;
            let reports = intents.ids()?.into_iter().map(|id| -> RunResult<Value> {
                let txid = hex::encode(id);
                let report = endpoint.call("transaction", json!({"txid":txid}))?;
                Ok(json!({"txid":txid,"state":report["state"],"confirmations":report["confirmations"]}))
            }).collect::<RunResult<Vec<_>>>()?;
            Ok(json!({"intents":reports}))
        }
        "rebroadcast" => {
            let id = hex_array(&options.require("txid")?)?;
            let yes = options.flag("yes");
            options.finish()?;
            if !yes {
                return Err("explicit-yes-required".into());
            }
            let endpoint = Endpoint::for_profile(directory, net)?;
            let state = endpoint.call("transaction", json!({"txid":hex::encode(id)}))?;
            if matches!(
                state["state"].as_str(),
                Some("confirmed" | "confirmed-pruned" | "mempool")
            ) {
                return Ok(json!({"txid":hex::encode(id),"state":state["state"]}));
            }
            let raw = Intents::open(&file)?.get(id)?;
            endpoint.call("submit-tx", json!({"raw":hex::encode(raw)}))
        }
        _ => Err("wallet-command".into()),
    }
}

fn phone_command(
    command: &str,
    options: &mut Options,
    net: Network,
    directory: &Path,
) -> RunResult<Value> {
    let endpoint = Endpoint::for_profile(directory, net)?;
    match command {
        "info" => {
            options.finish()?;
            endpoint.call("phone-info", json!({}))
        }
        _ => Err("phone-command".into()),
    }
}

fn tx_command(
    command: &str,
    options: &mut Options,
    net: Network,
    directory: &Path,
) -> RunResult<Value> {
    match command {
        "inspect" => {
            let file = options.path("file")?;
            options.finish()?;
            let raw = rpc::bounded(&file, MAX_TX)?;
            let tx = Tx::decode(&raw)?;
            if tx.network != net.id {
                return Err("tx-network".into());
            }
            let outputs = tx.outputs.iter().map(|out| -> RunResult<Value> {
                Ok(json!({"address":wallet::address(net,out.owner)?,"grains":out.amount.to_string()}))
            }).collect::<RunResult<Vec<_>>>()?;
            Ok(
                json!({"network":net.name(),"txid":hex::encode(tx_id(&raw)),"inputs":tx.inputs.len(),"outputs":outputs}),
            )
        }
        "broadcast" => {
            let path = options.path("file")?;
            options.finish()?;
            Endpoint::for_profile(directory, net)?.call(
                "submit-tx",
                json!({"raw":hex::encode(rpc::bounded(&path, MAX_TX)?)}),
            )
        }
        "status" => {
            let id = hex_array::<32>(&options.require("txid")?)?;
            options.finish()?;
            Endpoint::for_profile(directory, net)?
                .call("transaction", json!({"txid":hex::encode(id)}))
        }
        "sign" => {
            let path = options.path("file")?;
            let output = options.path("out")?;
            let file = options.path("wallet")?;
            let fee = options.number("fee", wallet::MIN_FEE)?;
            let stdin = options.flag("password-stdin");
            options.finish()?;
            let raw = rpc::bounded(&path, MAX_TX)?;
            Endpoint::for_profile(directory, net)?.check_input_proofs(&raw, fee)?;
            let key = wallet::unlock(&file, net, &password(stdin)?)?;
            let signed = wallet::sign(&raw, net, &key)?;
            write_new(&output, &signed)?;
            Ok(json!({"txid":hex::encode(tx_id(&signed)),"fee":fee.to_string()}))
        }
        "construct" | "transfer" => {
            let file = options.path("wallet")?;
            let to = options.require("address")?;
            let requested = options.require("amount")?;
            let amount = if requested == "max" {
                None
            } else {
                Some(requested.parse::<u64>()?)
            };
            let fee = options
                .one("fee")
                .map(|value| value.parse::<u64>())
                .transpose()?;
            let rate = options.one("fee-rate");
            let priority = options.one("priority");
            if (fee.is_some() && (rate.is_some() || priority.is_some()))
                || (rate.is_some() && priority.is_some())
            {
                return Err("fee-options-conflict".into());
            }
            let output = if command == "construct" {
                Some(options.path("out")?)
            } else {
                None
            };
            let stdin = options.flag("password-stdin");
            let yes = options.flag("yes");
            options.finish()?;
            if command == "transfer" && !yes {
                return Err("explicit-yes-required".into());
            }
            let endpoint = Endpoint::for_profile(directory, net)?;
            let public = wallet::public(&file, net)?;
            let intents = Intents::open(&file)?;
            let mut unresolved = Vec::new();
            for id in intents.ids()? {
                let state = endpoint.call("transaction", json!({"txid":hex::encode(id)}))?;
                if !matches!(
                    state["state"].as_str(),
                    Some("confirmed" | "confirmed-pruned")
                ) {
                    unresolved.push(id);
                }
            }
            let reserved = intents.reserved(&unresolved)?;
            let selection = if fee.is_none() {
                Some(fees::Selection::from_quotes(
                    &endpoint.fee_estimates()?,
                    if rate.is_some() {
                        "custom"
                    } else {
                        priority.as_deref().unwrap_or("standard")
                    },
                    rate.as_deref().unwrap_or_default(),
                    net.block_interval_seconds(),
                )?)
            } else {
                None
            };
            let (raw, actual, amount) = match (&selection, amount) {
                (Some(choice), None) => {
                    endpoint.prepare_max(public, &to, choice.rate, &reserved)?
                }
                (Some(choice), Some(amount)) => {
                    let (raw, actual) =
                        endpoint.prepare_rate(public, &to, amount, choice.rate, &reserved)?;
                    (raw, actual, amount)
                }
                (None, Some(amount)) => {
                    let (raw, actual) = endpoint.prepare(
                        public,
                        &to,
                        amount,
                        fee.ok_or("fee-options")?,
                        &reserved,
                    )?;
                    (raw, actual, amount)
                }
                (None, None) => return Err("max-requires-fee-rate".into()),
            };
            if let Some(choice) = &selection
                && actual < choice.minimum.payment_fee(raw.len())?
            {
                return Err("fee-rate-below-policy".into());
            }
            let mut result = json!({"network":net.name(),"address":to,"amount":amount.to_string(),
                "fee":actual.to_string(),"bytes":raw.len(),"feeRate":fees::effective_rate(actual, raw.len()).to_string(),
                "feeSelection":selection.map(|choice| choice.details)});
            if let Some(output) = output {
                write_new(&output, &raw)?;
                return Ok(result);
            }
            let key = wallet::unlock(&file, net, &password(stdin)?)?;
            let signed = wallet::sign(&raw, net, &key)?;
            drop(key);
            if Tx::decode(&signed)?.unsigned() != raw {
                return Err("payment-review-changed".into());
            }
            let id = intents.record(&signed)?;
            match endpoint.call("submit-tx", json!({"raw":hex::encode(&signed)})) {
                Ok(response) if response["txid"] == hex::encode(id) => {
                    result["txid"] = json!(hex::encode(id));
                    Ok(result)
                }
                Ok(_) => Err(format!("broadcast-uncertain:{}", hex::encode(id)).into()),
                Err(error) => {
                    Err(format!("broadcast-uncertain:{}:{error}", hex::encode(id)).into())
                }
            }
        }
        _ => Err("tx-command".into()),
    }
}

fn mine_command(
    command: &str,
    options: &mut Options,
    net: Network,
    directory: &Path,
) -> RunResult<Value> {
    let endpoint = Endpoint::for_profile(directory, net)?;
    match command {
        "status" => {
            options.finish()?;
            endpoint.call("status", json!({}))
        }
        "submit" => {
            let file = options.path("file")?;
            options.finish()?;
            endpoint.call(
                "submit-block",
                json!({"raw":hex::encode(rpc::bounded(&file,MAX_BLOCK)?)}),
            )
        }
        "work" | "local" | "template" => {
            let address = options.require("address")?;
            wallet::decode_address(net, &address)?;
            let count = options.number("count", 1u32)?;
            let time = options.one("time");
            let file = if command == "template" {
                Some(options.path("out")?)
            } else {
                None
            };
            options.finish()?;
            if count == 0 || count > 100 || (command == "local" && !net.is_regtest()) {
                return Err("mining-count-or-network".into());
            }
            let mut request = json!({"address":address});
            if let Some(time) = time {
                request["time"] = json!(time);
            }
            if let Some(file) = file {
                let result = endpoint.call("template", request)?;
                write_new(&file, &wire::from_hex(&result, "raw", MAX_BLOCK)?)?;
                return Ok(json!({"saved":true}));
            }
            let mut results = Vec::new();
            for _ in 0..count {
                let value = endpoint.call("template", request.clone())?;
                let mut raw = wire::from_hex(&value, "raw", MAX_BLOCK)?;
                let mut header = Header::decode(raw.get(..HEADER_BYTES).ok_or("template-header")?)?;
                if header.network != net.id {
                    return Err("template-network".into());
                }
                if header.time > now().saturating_add(120) {
                    return Err("future-template".into());
                }
                let solution = scan(&header, MAX_HASHES)?
                    .solution
                    .ok_or("hash-budget-exhausted")?;
                header.nonce = solution.0;
                raw[..HEADER_BYTES].copy_from_slice(&header.encode());
                results.push(endpoint.call("submit-block", json!({"raw":hex::encode(raw)}))?);
            }
            Ok(json!({"network":net.name(),"mined":results}))
        }
        _ => Err("mine-command".into()),
    }
}

fn import_folder(source: &Path, store: &Store) -> RunResult<u64> {
    let mut files = BTreeMap::new();
    for item in fs::read_dir(source)? {
        let item = item?;
        let path = item.path();
        if path.extension().is_none_or(|ext| ext != "block") {
            continue;
        }
        if files.len() as u64 >= MAX_GRAPH || !item.file_type()?.is_file() {
            return Err("archive-limit".into());
        }
        let id = hex_array::<32>(
            path.file_stem()
                .and_then(|value| value.to_str())
                .ok_or("archive-filename")?,
        )?;
        let mut file = fs::File::open(&path)?;
        let mut raw = [0; HEADER_BYTES];
        file.read_exact(&mut raw)?;
        let header = Header::decode(&raw)?;
        if block_id(&header) != id {
            return Err("archive-filename-id".into());
        }
        files.insert((header.height, id), path);
    }
    if files.first_key_value().map(|(key, _)| *key) != Some((0, block_id(&store.net.genesis()))) {
        return Err("archive-genesis".into());
    }
    let len = files.len() as u64;
    for ((_, id), file) in files {
        let raw = rpc::bounded(&file, MAX_BLOCK)?;
        let header = Header::decode(raw.get(..HEADER_BYTES).ok_or("archive-header")?)?;
        if block_id(&header) != id {
            return Err("archive-file-changed".into());
        }
        store.add(&raw, now())?;
    }
    Ok(len)
}

fn chain_command(
    command: &str,
    options: &mut Options,
    net: Network,
    directory: &Path,
) -> RunResult<Value> {
    let (keep, disk) = store_options(options)?;
    match command {
        "import" | "reindex" => {
            let source = options.path("file")?;
            let incumbent = options
                .one("incumbent")
                .map(|item| hex_array(&item))
                .transpose()?;
            options.finish()?;
            if command == "reindex" && directory.join("chain.redb").exists() {
                return Err("reindex-requires-new-profile".into());
            }
            let store = Store::open(directory, net, keep, disk)?;
            let blocks = import_folder(&source, &store)?;
            if let Some(id) = incumbent {
                store.select_equal(id)?;
            }
            Ok(json!({"blocks":blocks,"state":store.status()?}))
        }
        "export" => {
            let out = options.path("out")?;
            options.finish()?;
            let store = Store::open(directory, net, keep, disk)?;
            Ok(json!({"blocks":store.export(&out)?,"tip":hex::encode(store.tip()?.0)}))
        }
        "integrity" | "verify" => {
            options.finish()?;
            if !directory.join("chain.redb").is_file() {
                return Err("missing-profile".into());
            }
            let mut store = Store::open(directory, net, keep, disk)?;
            store.check_integrity()?;
            if command == "integrity" {
                return Ok(json!({"integrity":true}));
            }
            let scratch =
                directory.join(format!(".verify-{}", hex::encode(wallet::random::<16>()?)));
            fs::create_dir(&scratch)?;
            let verified = (|| -> RunResult<Value> {
                let blocks = scratch.join("blocks");
                let count = store.export(&blocks)?;
                let replay = Store::open(&scratch.join("replay"), net, None, disk)?;
                import_folder(&blocks, &replay)?;
                replay.select_equal(store.tip()?.0)?;
                if replay.integrity_digest()? != store.integrity_digest()? {
                    return Err("replayed-state-disagrees".into());
                }
                Ok(json!({"verified":true,"blocks":count,"tip":hex::encode(store.tip()?.0)}))
            })();
            fs::remove_dir_all(&scratch)?;
            verified
        }
        _ => Err("chain-command".into()),
    }
}

pub fn run(args: &[String]) -> RunResult<Value> {
    let [group, command, args @ ..] = args else {
        return Err("see --help".into());
    };
    let mut options = Options::parse(args)?;
    let net = Network::named(&options.require("network")?)?;
    let directory = options.one("dir").map_or_else(
        || PathBuf::from("var").join(format!("rust2-{}", net.storage_name())),
        PathBuf::from,
    );
    match (group.as_str(), command.as_str()) {
        ("genesis", "show") => {
            options.finish()?;
            let header = net.genesis();
            Ok(
                json!({"network":net.name(),"id":hex::encode(block_id(&header)),"header":hex::encode(header.encode())}),
            )
        }
        ("node", "start") => node_start(&mut options, net, &directory),
        ("node", "init") => {
            let (keep, disk) = store_options(&mut options)?;
            options.finish()?;
            private_directory(&directory)?;
            let store = Store::open(&directory, net, keep, disk)?;
            store.status()
        }
        ("node", "status" | "peers" | "fee-estimates") => {
            options.finish()?;
            Endpoint::for_profile(&directory, net)?.call(command, json!({}))
        }
        ("node", "block-fees") => {
            let block = hex_array::<32>(&options.require("block")?)?;
            options.finish()?;
            Endpoint::for_profile(&directory, net)?
                .call(command, json!({"block":hex::encode(block)}))
        }
        ("node", "shutdown") => {
            options.finish()?;
            rpc::stop_profile(&directory, net)?;
            Ok(json!({"stopped":true}))
        }
        ("wallet", command) => wallet_command(command, &mut options, net, &directory),
        ("wallet-endpoint" | "phone", command) => {
            phone_command(command, &mut options, net, &directory)
        }
        ("tx", command) => tx_command(command, &mut options, net, &directory),
        ("mine", command) => mine_command(command, &mut options, net, &directory),
        ("chain", command) => chain_command(command, &mut options, net, &directory),
        _ => Err("see --help".into()),
    }
}
