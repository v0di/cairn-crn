#![forbid(unsafe_code)]

use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use cairn_rust::{
    RunResult,
    consensus::{MAX_MONEY, Network},
    rpc::Endpoint,
    wallet,
    wire::{self, ADMIN_MAGIC, Budget},
};
use serde_json::{Value, json};

struct Profile(PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn reply_fixture<T>(
    responses: Vec<(&'static str, Value)>,
    query: impl FnOnce(&Endpoint) -> RunResult<T>,
) -> RunResult<T> {
    let net = Network::named("regtest")?;
    let directory = std::env::temp_dir().join(format!(
        "cairn-wallet-reply-{}",
        hex::encode(wallet::random::<12>()?)
    ));
    fs::create_dir(&directory)?;
    let profile = Profile(directory);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    fs::write(
        profile.0.join("rust-rpc.token"),
        serde_json::to_vec(&json!({
            "version": 1, "network": net.id,
            "address": listener.local_addr()?.to_string(), "token": "00".repeat(32)
        }))?,
    )?;
    let endpoint = Endpoint::for_profile(&profile.0, net)?;
    let server = thread::spawn(move || -> RunResult<()> {
        for (method, reply) in responses {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) => return Err(error.into()),
                }
            };
            wire::configure(&stream)?;
            let request = wire::read(&mut stream, ADMIN_MAGIC, 1024, &mut Budget::default())?
                .ok_or("missing-test-request")?;
            assert_eq!(request["method"], method);
            wire::write(&mut stream, ADMIN_MAGIC, &json!({"result": reply}))?;
        }
        Ok(())
    });
    let answer = query(&endpoint);
    server.join().map_err(|_| "wallet-reply-fixture")??;
    answer
}

#[test]
fn wallet_rejects_inconsistent_balance_breakdown() -> RunResult<()> {
    let mut view = json!({"balance": {
        "network": "regtest", "height": 1, "tip": "00".repeat(32),
        "confirmed":"5000", "immature":"3000", "reserved":"1000",
        "unconfirmed":"300", "spendable":"1000"
    }});
    assert_eq!(
        reply_fixture(vec![("wallet-view", view.clone())], |endpoint| {
            endpoint.wallet_view("fixture", false)
        })?["balance"]["spendable"],
        "1000"
    );
    view["balance"]["spendable"] = json!("2000");
    assert!(
        reply_fixture(vec![("wallet-view", view)], |endpoint| {
            endpoint.wallet_view("fixture", false)
        })
        .is_err()
    );
    Ok(())
}

#[test]
fn paged_balance_rejects_duplicate_and_over_supply_outputs() -> RunResult<()> {
    let coin = json!({
        "txid": "01".repeat(32), "index": 0, "amount": MAX_MONEY.to_string(),
        "mature": true, "reserved": false
    });
    let page = |coins| {
        json!({
            "tip": "00".repeat(32), "coins": coins, "next": false, "unconfirmed": "0"
        })
    };
    assert_eq!(
        reply_fixture(vec![("utxos", page(vec![coin.clone()]))], |endpoint| {
            endpoint.balance("fixture")
        })?["confirmed"],
        MAX_MONEY.to_string()
    );
    for second in [
        coin.clone(),
        json!({
            "txid": "02".repeat(32), "index": 0, "amount": "1",
            "mature": true, "reserved": false
        }),
    ] {
        assert!(
            reply_fixture(
                vec![("utxos", page(vec![coin.clone(), second]))],
                |endpoint| { endpoint.balance("fixture") }
            )
            .is_err()
        );
    }
    Ok(())
}
