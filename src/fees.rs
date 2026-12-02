use serde_json::{Value, json};

use crate::{Result, codec::MAX_BLOCK, wallet::MIN_FEE};

pub const RATE_UNIT: &str = "grains/kB";
pub const MAX_RATE: u64 = 100_000_000;
pub const TARGETS: [(&str, u32); 3] = [("economy", 6), ("standard", 3), ("priority", 1)];
pub(crate) const BLOCK_TX_BYTES: usize = MAX_BLOCK - crate::codec::HEADER_BYTES - 2 - 4 - 63;
pub(crate) const BLOCK_TX_COUNT: usize = 1023;

#[derive(Clone, Copy, Debug)]
pub struct FeeRate(u64);

impl FeeRate {
    pub fn new(grains_per_kb: u64) -> Result<Self> {
        if grains_per_kb > MAX_RATE {
            return Err("fee-rate-range");
        }
        Ok(Self(grains_per_kb))
    }

    pub fn parse(text: &str) -> Result<Self> {
        if text.is_empty() || text.len() > 9 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return Err("fee-rate-format");
        }
        Self::new(text.parse().map_err(|_| "fee-rate-range")?)
    }

    pub fn grains_per_kb(self) -> u64 {
        self.0
    }

    pub fn fee(self, bytes: usize) -> Result<u64> {
        let product = u128::from(self.0) * bytes as u128;
        u64::try_from(product.div_ceil(1000))
            .ok()
            .filter(|fee| *fee <= crate::consensus::MAX_MONEY)
            .ok_or("fee-range")
    }

    pub fn payment_fee(self, bytes: usize) -> Result<u64> {
        Ok(self.fee(bytes)?.max(MIN_FEE))
    }
}

pub fn effective_rate(fee: u64, bytes: usize) -> u64 {
    u64::try_from((u128::from(fee) * 1000) / bytes.max(1) as u128).unwrap_or(u64::MAX)
}

pub struct Selection {
    pub rate: FeeRate,
    pub minimum: FeeRate,
    pub details: Value,
}

impl Selection {
    pub fn from_quotes(
        quotes: &Value,
        priority: &str,
        custom: &str,
        interval: u64,
    ) -> Result<Self> {
        let minimum = FeeRate::parse(quotes["minimumRate"].as_str().ok_or("fee-quote-invalid")?)?;
        let lookup = |name: &str| -> Result<FeeRate> {
            let rate = FeeRate::parse(
                quotes["quotes"][name]["rate"]
                    .as_str()
                    .ok_or("fee-quote-invalid")?,
            )?;
            if rate.0 < minimum.0 {
                return Err("fee-quote-invalid");
            }
            Ok(rate)
        };
        let (rate, target, provisional, warning) = if priority == "custom" {
            let rate = FeeRate::parse(custom)?;
            let mut target = None;
            for &(name, blocks) in TARGETS.iter().rev() {
                if quotes["quotes"][name]["provisional"] == false && rate.0 >= lookup(name)?.0 {
                    target = Some(blocks);
                    break;
                }
            }
            let low = lookup("economy")?.0;
            let high = lookup("priority")?.0.max(10_000);
            let warning = if rate.0 < low {
                Some("Below the Economy estimate")
            } else if rate.0 > high.saturating_mul(3) {
                Some("Well above the Priority estimate")
            } else {
                None
            };
            (rate, target, target.is_none(), warning)
        } else {
            let &(_, blocks) = TARGETS
                .iter()
                .find(|(name, _)| *name == priority)
                .ok_or("fee-priority")?;
            let provisional = quotes["quotes"][priority]["provisional"] != false;
            (lookup(priority)?, Some(blocks), provisional, None)
        };
        Ok(Self {
            rate,
            minimum,
            details: json!({
                "priority":priority, "requestedRate":rate.0.to_string(), "targetBlocks":target,
                "targetSeconds":target.map(|blocks| interval.saturating_mul(u64::from(blocks))),
                "provisional":provisional, "warning":warning,
            }),
        })
    }
}

pub(crate) fn samples(rows: impl IntoIterator<Item = (u64, usize)>) -> Vec<(u64, usize)> {
    let mut rows: Vec<_> = rows
        .into_iter()
        .map(|(fee, bytes)| (effective_rate(fee, bytes).min(MAX_RATE), bytes + 4))
        .collect();
    rows.sort_unstable_by(|a, b| b.cmp(a));
    rows
}

pub(crate) fn historical_floor(rows: &[(u64, usize)]) -> Option<u64> {
    let bytes: usize = rows.iter().map(|(_, size)| *size).sum();
    if rows.len() < 12 || (bytes < BLOCK_TX_BYTES / 2 && rows.len() < BLOCK_TX_COUNT / 2) {
        return None;
    }
    let mut used = 0;
    rows.iter().find_map(|(rate, size)| {
        used += size;
        (used >= bytes * 3 / 4).then_some(*rate)
    })
}

pub(crate) fn estimates(
    pool: &[(u64, usize)],
    mut history: Vec<u64>,
    minimum: FeeRate,
    fresh: bool,
    interval: u64,
) -> Value {
    history.sort_unstable();
    let sufficient = fresh && history.len() >= 3;
    let mut quotes = serde_json::Map::new();
    for (position, &(name, target)) in TARGETS.iter().enumerate() {
        let blocks = target as usize;
        let mut used = 0;
        let mut pressure = None;
        for (index, &(rate, size)) in pool.iter().enumerate() {
            used += size;
            if used > BLOCK_TX_BYTES * blocks || index >= BLOCK_TX_COUNT * blocks {
                pressure = Some(rate.saturating_add(1).min(MAX_RATE));
                break;
            }
        }
        let past = if sufficient && pressure.is_some() {
            let quantile = (history.len() - 1) * (position + 1) / 4;
            history[quantile].min(pressure.unwrap_or_default().saturating_mul(2))
        } else {
            0
        };
        let rate = minimum.0.max(pressure.unwrap_or_default()).max(past);
        quotes.insert(name.into(), json!({
            "rate": rate.to_string(), "targetBlocks": target, "targetSeconds": interval * u64::from(target),
            "provisional": !sufficient,
        }));
    }
    json!({"unit":RATE_UNIT,"quotes":quotes,"mempoolCount":pool.len(),
           "mempoolBytes":pool.iter().map(|(_, framed)| framed - 4).sum::<usize>(),
           "minimumFee":MIN_FEE.to_string(),"minimumRate":minimum.0.to_string(),"stale":!fresh})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pricing_rounds_up_and_rejects_out_of_range_input() {
        let rate = FeeRate::parse("1001").unwrap();
        assert_eq!(rate.fee(1).unwrap(), 2);
        assert_eq!(rate.fee(1000).unwrap(), 1001);
        assert_eq!(rate.payment_fee(195).unwrap(), MIN_FEE);
        assert_eq!(effective_rate(1000, 195), 5128);
        assert!(FeeRate::parse("100000001").is_err());
        assert!(FeeRate::parse("1.0").is_err());
        assert!(FeeRate::new(MAX_RATE).unwrap().fee(usize::MAX).is_err());
    }

    #[test]
    fn maximum_excludes_inputs_that_cost_more_than_they_add() {
        let fee = crate::wallet::PaymentFee::Rate(FeeRate::new(20_000).unwrap());
        assert_eq!(fee.maximum([10_000, 1_000]).unwrap(), 6100);
        assert!(fee.maximum([1000]).is_err());
    }

    #[test]
    fn estimates_handle_empty_and_congested_pools_without_a_single_outlier() {
        let floor = FeeRate::new(0).unwrap();
        let empty = estimates(&[], vec![], floor, false, 300);
        assert_eq!(empty["quotes"]["standard"]["rate"], "0");
        assert_eq!(empty["quotes"]["standard"]["provisional"], true);
        let mut pool = vec![(5000, 2000); 700];
        pool[0].0 = MAX_RATE;
        let quotes = estimates(&pool, vec![4000, 4500, MAX_RATE], floor, true, 300);
        assert_eq!(quotes["quotes"]["priority"]["rate"], "5001");
        assert_eq!(quotes["quotes"]["economy"]["rate"], "0");
    }
}
