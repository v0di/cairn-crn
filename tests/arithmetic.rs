use cairn_rust::{
    consensus::MAX_MONEY,
    fees::{FeeRate, MAX_RATE, effective_rate},
};
use num_bigint::BigUint;

fn oracle_fee(rate: u64, size: usize) -> Option<u64> {
    let product = BigUint::from(rate) * BigUint::from(size);
    let divisor = BigUint::from(1000u32);
    let whole = &product / &divisor;
    let rounded = if &product % divisor == BigUint::default() {
        whole
    } else {
        whole + 1u32
    };
    u64::try_from(rounded).ok().filter(|fee| *fee <= MAX_MONEY)
}

#[test]
fn fee_rounding_matches_wide_oracle_and_does_not_wrap() {
    let check = |rate, size| {
        let fee = FeeRate::new(rate).unwrap();
        assert_eq!(fee.fee(size).ok(), oracle_fee(rate, size));
    };
    for rate in [0, 1, 999, 1000, 1001, MAX_RATE - 1, MAX_RATE] {
        for size in [0, 1, 999, 1000, 1001, 1_048_576, usize::MAX - 1, usize::MAX] {
            check(rate, size);
        }
    }
    let mut bits = 0x5e11_ded0_1294_b29du64;
    for index in 0..4096 {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        let rate = bits % (MAX_RATE + 1);
        let size = if index % 2 == 0 {
            (bits & 0x1f_ffff) as usize
        } else {
            usize::try_from(bits).unwrap_or(usize::MAX)
        };
        check(rate, size);
    }
    for input in [
        "",
        "-1",
        "1.0",
        "100000001",
        "999999999999999999999999999999",
    ] {
        assert!(FeeRate::parse(input).is_err());
    }
    assert_eq!(effective_rate(0, 0), 0);
    assert_eq!(effective_rate(1, 0), 1000);
    assert_eq!(effective_rate(u64::MAX, 1), u64::MAX);
}
