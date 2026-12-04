#![forbid(unsafe_code)]

mod chain_index;
pub mod crypto;
mod discovery;
mod hybrid_tls;
pub mod ledger;
mod network;
pub mod node;
pub mod operator;
pub mod payment;
pub mod pow;
pub mod release;
pub mod release_policy;
pub mod store;
pub mod transaction;
pub mod transport;
pub mod wallet;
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
