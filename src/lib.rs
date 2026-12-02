#![forbid(unsafe_code)]

pub mod codec;
pub mod consensus;
pub mod fees;
pub mod ledger;
pub mod node;
pub mod phone;
pub mod phone_wallet;
pub mod rpc;
pub mod store;
mod traffic;
pub mod wallet;
pub mod wallet_client;
mod wallet_snapshot;
mod wallet_updates;
pub mod wire;

pub type RunResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn hex_array<const N: usize>(value: &str) -> Result<[u8; N]> {
    require(
        value.len() == N * 2
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "hex",
    )?;
    let mut bytes = [0; N];
    hex::decode_to_slice(value, &mut bytes).map_err(|_| "hex")?;
    Ok(bytes)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub type Result<T> = std::result::Result<T, &'static str>;

fn require(condition: bool, error: &'static str) -> Result<()> {
    condition.then_some(()).ok_or(error)
}
