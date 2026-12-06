//! Encrypted TCP bytes accepted by or read from the operating system.
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const ENDPOINTS: usize = 32;
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Bytes {
    pub downloaded: u64,
    pub uploaded: u64,
}

impl Bytes {
    fn rate(self, previous: Self, window: Duration) -> Self {
        let per_second = |current: u64, past: u64| {
            let delta = current.saturating_sub(past);
            let result = u128::from(delta) * 1_000_000_000 / window.as_nanos();
            u64::try_from(result).unwrap_or(u64::MAX)
        };
        Self {
            downloaded: per_second(self.downloaded, previous.downloaded),
            uploaded: per_second(self.uploaded, previous.uploaded),
        }
    }
}

#[derive(Default)]
struct Counters {
    downloaded: AtomicU64,
    uploaded: AtomicU64,
}

impl Counters {
    fn snapshot(&self) -> Bytes {
        Bytes {
            downloaded: self.downloaded.load(Ordering::Relaxed),
            uploaded: self.uploaded.load(Ordering::Relaxed),
        }
    }
}

#[derive(Default)]
struct Book {
    total: Counters,
    endpoints: Mutex<BTreeMap<SocketAddr, Arc<Counters>>>,
}

/// One bounded telemetry scope, such as a selected wallet endpoint set or a running node.
#[derive(Clone, Default)]
pub struct Traffic(Arc<Book>);

impl Traffic {
    pub(crate) fn meter(&self, endpoint: Option<SocketAddr>) -> Meter {
        let endpoint = endpoint.and_then(|address| {
            let mut entries = self.0.endpoints.lock().ok()?;
            if let Some(existing) = entries.get(&address) {
                return Some(Arc::clone(existing));
            }
            if entries.len() >= ENDPOINTS {
                return None;
            }
            Some(Arc::clone(entries.entry(address).or_default()))
        });
        Meter {
            book: Arc::clone(&self.0),
            endpoint,
        }
    }

    fn totals(&self) -> Totals {
        let endpoints = self.0.endpoints.lock().map_or_else(
            |_| BTreeMap::new(),
            |entries| {
                entries
                    .iter()
                    .map(|(address, counts)| (*address, counts.snapshot()))
                    .collect()
            },
        );
        Totals {
            all: self.0.total.snapshot(),
            endpoints,
        }
    }
}

pub(crate) struct Meter {
    book: Arc<Book>,
    endpoint: Option<Arc<Counters>>,
}

impl Meter {
    pub(crate) fn read(&self, bytes: usize) {
        self.add(bytes, |counts| &counts.downloaded);
    }

    pub(crate) fn write(&self, bytes: usize) {
        self.add(bytes, |counts| &counts.uploaded);
    }

    fn add(&self, bytes: usize, counter: impl Fn(&Counters) -> &AtomicU64) {
        if bytes != 0 {
            let increase = |value: &AtomicU64| {
                let _ = value.try_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                    Some(total.saturating_add(bytes as u64))
                });
            };
            increase(counter(&self.book.total));
            if let Some(endpoint) = &self.endpoint {
                increase(counter(endpoint));
            }
        }
    }
}

struct Totals {
    all: Bytes,
    endpoints: BTreeMap<SocketAddr, Bytes>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub total: Bytes,
    pub per_second: Option<Bytes>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub aggregate: Reading,
    pub endpoints: Vec<(SocketAddr, Reading)>,
    pub window: Option<Duration>,
}

/// Samples are tied to a specific scope. Switching scope discards the old baseline.
#[derive(Default)]
pub struct Sampler {
    previous: Option<(Traffic, Instant, Totals)>,
    report: Report,
}

impl Sampler {
    pub fn sample(&mut self, traffic: &Traffic) -> &Report {
        self.sample_at(traffic, Instant::now())
    }

    fn sample_at(&mut self, traffic: &Traffic, now: Instant) -> &Report {
        let baseline = self
            .previous
            .as_ref()
            .filter(|(scope, _, _)| Arc::ptr_eq(&scope.0, &traffic.0));
        if baseline.is_some_and(|(_, time, _)| now.saturating_duration_since(*time) < INTERVAL) {
            return &self.report;
        }
        let totals = traffic.totals();
        let elapsed = baseline.map(|(_, time, _)| now.duration_since(*time));
        let aggregate = Reading {
            total: totals.all,
            per_second: baseline
                .zip(elapsed)
                .map(|((_, _, counts), window)| totals.all.rate(counts.all, window)),
        };
        let endpoints = totals
            .endpoints
            .iter()
            .map(|(address, total)| {
                (
                    *address,
                    Reading {
                        total: *total,
                        per_second: baseline.zip(elapsed).map(|((_, _, before), window)| {
                            total.rate(
                                before.endpoints.get(address).copied().unwrap_or_default(),
                                window,
                            )
                        }),
                    },
                )
            })
            .collect();
        self.report = Report {
            aggregate,
            endpoints,
            window: elapsed,
        };
        self.previous = Some((traffic.clone(), now, totals));
        &self.report
    }
}

/// Decimal byte units used by the operator dashboards.
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut divisor = 1000_u64;
    for unit in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        if bytes / divisor < 1000 || divisor == 1_000_000_000_000_000_000 {
            return format!("{:.1} {unit}", bytes as f64 / divisor as f64);
        }
        divisor *= 1000;
    }
    unreachable!("all byte units are covered")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_accounting_samples_idle_and_resets_between_scopes() {
        let traffic = Traffic::default();
        let endpoints: [SocketAddr; 2] = [
            "127.0.0.1:1100".parse().unwrap(),
            "[::1]:1100".parse().unwrap(),
        ];
        let mut sampler = Sampler::default();
        let now = Instant::now();
        assert!(
            sampler
                .sample_at(&traffic, now)
                .aggregate
                .per_second
                .is_none()
        );
        std::thread::scope(|scope| {
            for endpoint in endpoints {
                let meter = traffic.meter(Some(endpoint));
                scope.spawn(move || {
                    for _ in 0..100 {
                        meter.read(200);
                        meter.write(7);
                    }
                });
            }
        });
        let report = sampler.sample_at(&traffic, now + Duration::from_secs(2));
        assert_eq!(
            report.aggregate.total,
            Bytes {
                downloaded: 40_000,
                uploaded: 1_400
            }
        );
        assert_eq!(
            report.aggregate.per_second,
            Some(Bytes {
                downloaded: 20_000,
                uploaded: 700
            })
        );
        assert_eq!(report.endpoints.len(), 2);
        assert!(
            report
                .endpoints
                .iter()
                .all(|(_, row)| row.total.downloaded == 20_000)
        );
        assert_eq!(
            sampler
                .sample_at(&traffic, now + Duration::from_secs(3))
                .aggregate
                .per_second,
            Some(Bytes::default())
        );
        assert!(
            sampler
                .sample_at(&Traffic::default(), now + Duration::from_secs(4))
                .aggregate
                .per_second
                .is_none()
        );
    }

    #[test]
    fn endpoint_budget_and_saturation_preserve_aggregate() {
        let traffic = Traffic::default();
        for port in 1..=40 {
            traffic
                .meter(Some(SocketAddr::from(([127, 0, 0, 1], port))))
                .write(2);
        }
        let report = Sampler::default().sample(&traffic).clone();
        assert_eq!(report.aggregate.total.uploaded, 80);
        assert_eq!(report.endpoints.len(), ENDPOINTS);
        traffic
            .0
            .total
            .uploaded
            .store(u64::MAX - 1, Ordering::Relaxed);
        traffic.meter(None).write(10);
        assert_eq!(traffic.totals().all.uploaded, u64::MAX);
    }
}
