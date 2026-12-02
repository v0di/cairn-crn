//! Application TCP payload counters. The OS owns packet headers and retransmission.
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};

use serde::{Deserialize, Serialize};

pub(crate) struct Traffic {
    epoch: Option<[u8; 16]>,
    start: Instant,
    downloaded: AtomicU64,
    uploaded: AtomicU64,
}

impl Default for Traffic {
    fn default() -> Self {
        Self {
            epoch: crate::wallet::random().ok(),
            start: Instant::now(),
            downloaded: AtomicU64::new(0),
            uploaded: AtomicU64::new(0),
        }
    }
}

type WalletSessions = Mutex<Vec<(PathBuf, String, Weak<Traffic>)>>;
static WALLETS: OnceLock<WalletSessions> = OnceLock::new();

impl Traffic {
    // The foreground workspace and its long-poll workspace use one counter.
    // Weak handles disappear when the corresponding workspaces close.
    pub(crate) fn wallet(root: &Path, id: &str) -> Arc<Self> {
        let Ok(mut sessions) = WALLETS.get_or_init(Mutex::default).lock() else {
            return Arc::new(Self::default());
        };
        sessions.retain(|(_, _, traffic)| traffic.strong_count() != 0);
        if let Some(traffic) = sessions.iter().find_map(|(path, key, traffic)| {
            (path == root && key == id)
                .then(|| traffic.upgrade())
                .flatten()
        }) {
            return traffic;
        }
        let traffic = Arc::new(Self::default());
        sessions.push((root.to_owned(), id.to_owned(), Arc::downgrade(&traffic)));
        traffic
    }

    pub(crate) fn downloaded(&self, count: usize) {
        let _ = self.downloaded.try_update(Relaxed, Relaxed, |old| {
            Some(old.saturating_add(count as u64))
        });
    }

    pub(crate) fn uploaded(&self, count: usize) {
        let _ = self.uploaded.try_update(Relaxed, Relaxed, |old| {
            Some(old.saturating_add(count as u64))
        });
    }

    pub(crate) fn sample(&self) -> Option<Sample> {
        Some(Sample {
            epoch: hex::encode(self.epoch?),
            millis: self.start.elapsed().as_millis().try_into().ok()?,
            downloaded: self.downloaded.load(Relaxed),
            uploaded: self.uploaded.load(Relaxed),
        })
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Sample {
    epoch: String,
    millis: u64,
    downloaded: u64,
    uploaded: u64,
}

impl Sample {
    pub(crate) fn rates(&self, previous: &Self) -> Option<(u64, u64)> {
        if self.epoch != previous.epoch {
            return None;
        }
        let millis = self.millis.checked_sub(previous.millis)?;
        if millis == 0 {
            return None;
        }
        let rate = |current: u64, older: u64| {
            u64::try_from(u128::from(current.checked_sub(older)?) * 1000 / u128::from(millis)).ok()
        };
        Some((
            rate(self.downloaded, previous.downloaded)?,
            rate(self.uploaded, previous.uploaded)?,
        ))
    }

    pub(crate) fn view(&self, previous: Option<&Self>, scope: &'static str) -> serde_json::Value {
        let rates = previous.and_then(|old| self.rates(old));
        serde_json::json!({
            "scope":scope,"downloaded":self.downloaded,"uploaded":self.uploaded,
            "downRate":rates.map(|rate| rate.0),"upRate":rates.map(|rate| rate.1)
        })
    }
}

pub(crate) struct Metered<'a, T>(pub T, pub &'a Traffic);

impl<T: Read> Read for Metered<'_, T> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.0.read(bytes)?;
        self.1.downloaded(count);
        Ok(count)
    }
}

impl<T: Write> Write for Metered<'_, T> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.0.write(bytes)?;
        self.1.uploaded(count);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_require_a_monotonic_sample_from_the_same_session() {
        let s = |epoch: &str, millis, downloaded, uploaded| Sample {
            epoch: epoch.into(),
            millis,
            downloaded,
            uploaded,
        };
        let first = s("one", 1000, 123, 9);
        assert_eq!(s("one", 3000, 4123, 2009).rates(&first), Some((2000, 1000)));
        assert_eq!(s("one", 3000, 123, 9).rates(&first), Some((0, 0)));
        assert_eq!(s("two", 3000, 4123, 2009).rates(&first), None);
        assert_eq!(s("one", 3000, 100, 10).rates(&first), None);
        assert_eq!(s("one", 1000, 4123, 2009).rates(&first), None);
    }

    #[test]
    fn concurrent_measurement_counts_actual_short_io_bytes() {
        let traffic = Traffic::default();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                let traffic = &traffic;
                scope.spawn(move || {
                    for _ in 0..64 {
                        let mut stream = Metered(io::Cursor::new([1; 8]), traffic);
                        assert_eq!(stream.write(&[2; 5]).unwrap(), 5);
                        assert_eq!(stream.read(&mut [0; 16]).unwrap(), 3);
                        assert_eq!(stream.read(&mut [0; 16]).unwrap(), 0);
                    }
                });
            }
        });
        assert_eq!(traffic.downloaded.load(Relaxed), 1536);
        assert_eq!(traffic.uploaded.load(Relaxed), 2560);
    }

    #[test]
    fn loopback_totals_match_bytes_at_the_other_end() -> crate::RunResult<()> {
        use std::{
            net::{TcpListener, TcpStream},
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let mut client = TcpStream::connect(listener.local_addr()?)?;
        let (server, _) = listener.accept()?;
        let traffic = Traffic::default();
        let mut metered = Metered(server, &traffic);
        let timeout = Some(Duration::from_secs(1));
        client.set_read_timeout(timeout)?;
        metered.0.set_read_timeout(timeout)?;
        client.write_all(&[5; 1391])?;
        let mut received = [0; 1391];
        metered.read_exact(&mut received)?;
        assert_eq!(received, [5; 1391]);
        metered.write_all(&[2; 3277])?;
        let mut response = [0; 3277];
        client.read_exact(&mut response)?;
        assert_eq!(response, [2; 3277]);
        assert_eq!(traffic.downloaded.load(Relaxed), received.len() as u64);
        assert_eq!(traffic.uploaded.load(Relaxed), response.len() as u64);
        Ok(())
    }

    #[test]
    fn wallet_watchers_share_a_live_meter_and_other_scopes_are_isolated() {
        let root = Path::new("synthetic-regtest-profile");
        let first = Traffic::wallet(root, "selected");
        let another_handle = Traffic::wallet(root, "selected");
        let other_endpoint = Traffic::wallet(root, "different");
        assert!(Arc::ptr_eq(&first, &another_handle));
        first.downloaded(99);
        assert_eq!(another_handle.downloaded.load(Relaxed), 99);
        assert_eq!(other_endpoint.downloaded.load(Relaxed), 0);
        drop(first);
        drop(another_handle);
        assert_eq!(
            Traffic::wallet(root, "selected").downloaded.load(Relaxed),
            0
        );
    }
}
