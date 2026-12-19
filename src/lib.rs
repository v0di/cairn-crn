#![forbid(unsafe_code)]

pub mod address_connection;

mod chain_index;
pub mod compact_filter;
pub mod crypto;
mod discovery;
pub mod header_chain;
mod hybrid_tls;
pub mod ledger;
pub mod light_wallet;
pub mod miner;
mod miner_cache;
pub mod miner_profiles;
mod network;
pub mod node;
#[doc(hidden)]
pub mod node_cli;
pub mod operator;
pub mod payment;
pub mod pow;
pub mod release;
pub mod release_policy;
pub mod service_discovery;
pub mod store;
pub mod template;
pub mod traffic;
pub mod transaction;
pub mod transport;
pub mod wallet;
mod wallet_cache;
pub mod wallet_client;
pub mod wallet_file;
pub mod wallet_session;

pub type Result<T> = std::result::Result<T, &'static str>;
pub type RunResult<T> = transport::Result<T>;
pub type Digest = [u8; 64];
pub use network::Network;
pub const MAX_MONEY: u64 = 3_700_000_000_000_000;

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn require(condition: bool, error: &'static str) -> Result<()> {
    condition.then_some(()).ok_or(error)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let (value, rest) = self.0.split_at_checked(length).ok_or("truncated-data")?;
        self.0 = rest;
        Ok(value)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| "field-length")
    }

    fn end(self) -> Result<()> {
        require(self.0.is_empty(), "trailing-data")
    }
}
