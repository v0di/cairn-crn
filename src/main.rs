#![forbid(unsafe_code)]
mod commands;

use std::{
    env, fs,
    io::{self, Read},
    path::Path,
    process::ExitCode,
    time::Instant,
};

use cairn_rust::{
    codec::{Block, HEADER_BYTES, Header, Id, MAX_BLOCK},
    consensus::{Network, asert, block_id, scan, subsidy, tx_id, verify_signature, work},
    ledger::Ledger,
};
use serde_json::{Value, json};

fn requested<T: std::str::FromStr>(value: &str) -> Result<T, String> {
    value.parse().map_err(|_| "argument-number".into())
}

fn decode_hex<const N: usize>(value: &str) -> Result<[u8; N], String> {
    if value.len() != N * 2
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("hex".into());
    }
    let mut bytes = [0; N];
    hex::decode_to_slice(value, &mut bytes).map_err(|_| "hex")?;
    Ok(bytes)
}

fn bounded_file(file: &Path, max: usize) -> Result<Vec<u8>, String> {
    let source = fs::File::open(file).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    source
        .take((max + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("size".into());
    }
    Ok(bytes)
}

fn replay(net: Network, directory: &Path, prior_tip: Option<Id>) -> Result<Value, String> {
    let mut blocks = Vec::new();
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "block") {
            continue;
        }
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() || blocks.len() >= 1_000_000 {
            return Err("archive-file-limit".into());
        }
        let id = decode_hex::<32>(
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or("archive-filename")?,
        )?;
        let mut input = fs::File::open(&path).map_err(|e| e.to_string())?;
        let mut header = [0; HEADER_BYTES];
        input.read_exact(&mut header).map_err(|_| "truncated")?;
        let header = Header::decode(&header)?;
        if block_id(&header) != id {
            return Err("archive-filename-id".into());
        }
        blocks.push((header.height, id, path));
    }
    blocks.sort_unstable();
    if blocks.first().map(|(height, id, _)| (*height, *id)) != Some((0, block_id(&net.genesis()))) {
        return Err("stored-genesis-missing".into());
    }
    let mut ledger = Ledger::new(net)?;
    let start = Instant::now();
    for (_, id, path) in blocks {
        let raw = bounded_file(&path, MAX_BLOCK)?;
        let header = Header::decode(raw.get(..HEADER_BYTES).ok_or("truncated")?)?;
        if id != block_id(&header) {
            return Err("archive-file-changed".into());
        }
        ledger
            .add(&raw, i64::MAX as u64)
            .map_err(|error| format!("{error}:{}", hex::encode(id)))?;
    }
    if let Some(tip) = prior_tip {
        ledger.use_incumbent(tip)?;
    }
    let mut report = ledger.report();
    report["elapsedMicros"] = json!(start.elapsed().as_micros() as u64);
    Ok(report)
}

fn profile_scan(header: &Header, hashes: u32, rounds: u32) -> Result<Value, String> {
    if rounds == 0 || rounds > 30 || u64::from(rounds) * u64::from(hashes) > 15_000_000 {
        return Err("benchmark-budget".into());
    }
    let started = Instant::now();
    let mut attempted = 0u64;
    for _ in 0..rounds {
        let result = scan(header, hashes)?;
        attempted += u64::from(result.attempts);
        std::hint::black_box(result.solution);
    }
    Ok(json!({ "attempts": attempted, "elapsedMicros": started.elapsed().as_micros() as u64 }))
}

fn vectors(path: &Path) -> Result<Value, String> {
    let raw = bounded_file(path, 2_100_000)?;
    let cases: Vec<Value> = serde_json::from_slice(&raw).map_err(|_| "vector-json")?;
    if cases.len() > 4096 {
        return Err("vector-count".into());
    }
    let answers = cases.iter().map(|item| {
        let field = |name| item[name].as_str().ok_or("vector-field");
        match item["method"].as_str() {
            Some("target") => {
                let net = Network::named(field("network")?)?;
                let height = requested(field("height")?)?;
                let time = requested(field("time")?)?;
                let value = asert(net, height, time);
                Ok(json!({ "target": hex::encode(value), "work": work(&value)?.to_string(), "subsidy": subsidy(height).to_string() }))
            }
            Some("signature") => {
                let key = decode_hex::<32>(field("key")?)?;
                let message = decode_hex::<32>(field("message")?)?;
                let sig = decode_hex::<64>(field("signature")?)?;
                Ok(json!(verify_signature(&key, &message, &sig)))
            }
            _ => Err("vector-method".into()),
        }
    }).collect::<Result<Vec<_>, String>>()?;
    Ok(json!(answers))
}

fn run(args: &[String]) -> Result<Value, String> {
    match args {
        [command, header, hashes] if command == "scan" => {
            let header = Header::decode(&decode_hex::<HEADER_BYTES>(header)?)?;
            let result = scan(&header, requested(hashes)?)?;
            Ok(match result.solution {
                Some((nonce, id)) => {
                    json!({ "status": "found", "attempts": result.attempts, "nonce": nonce.to_string(), "id": hex::encode(id) })
                }
                None => {
                    json!({ "status": if result.exhausted_nonce { "nonce-exhausted" } else { "hash-budget-exhausted" }, "attempts": result.attempts })
                }
            })
        }
        [command, header, hashes, rounds] if command == "bench-scan" => {
            let header = Header::decode(&decode_hex::<HEADER_BYTES>(header)?)?;
            profile_scan(&header, requested(hashes)?, requested(rounds)?)
        }
        [command, network, directory] if command == "replay" => {
            replay(Network::named(network)?, Path::new(directory), None)
        }
        [command, network, directory, tip] if command == "replay" => replay(
            Network::named(network)?,
            Path::new(directory),
            Some(decode_hex(tip)?),
        ),
        [command, file] if command == "inspect" => {
            let bytes = bounded_file(Path::new(file), MAX_BLOCK)?;
            let block = Block::decode(&bytes)?;
            Ok(
                json!({ "id": hex::encode(block_id(&block.header)), "height": block.header.height,
                "txids": block.txs.iter().map(|tx| hex::encode(tx_id(tx.raw))).collect::<Vec<_>>() }),
            )
        }
        [command, file] if command == "vectors" => vectors(Path::new(file)),
        _ => commands::run(args).map_err(|e| e.to_string()),
    }
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args == ["--help"] || args == ["help"] {
        println!("{}", commands::HELP);
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = io::Write::write_all(
                &mut io::stderr().lock(),
                format!("{}\n", json!({ "error": error })).as_bytes(),
            );
            ExitCode::FAILURE
        }
    }
}
