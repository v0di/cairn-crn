# Cairn monetary policy and mining review

Keep the protocol 1 issuance schedule and two-minute Mainnet and Testnet target. Existing protocol vectors, stored chains, and installed clients enforce these rules. No evidence from a shared test network supports invalidating compatible histories to change the cap or cadence.

| Measure | Cairn protocol 1 | Illustrative 10-million, five-minute schedule |
| --- | ---: | ---: |
| Starting subsidy | 50 CRN | 25 CRN |
| Blocks between halvings | 210,000 | 200,000 |
| First halving at the target pace | 291.67 days | 694.44 days |
| Initial subsidy per target day | 36,000 CRN | 7,200 CRN |
| Exact maximum, including grain rounding | 20,999,999.97690000 CRN | 9,999,999.97800000 CRN |
| 100-block coinbase maturity at the target pace | 200 minutes | 500 minutes |

The cap sums `era length × floor(initial subsidy in grains / 2^era)` over every nonzero era. It counts possible subsidies only. Fees recycle existing coins, and underclaimed rewards reduce realized issuance. The existing schedule reaches one grain per block in era 32, then zero at height 6,930,001. This is about 26.35 years at the target pace. Regtest has the same amounts and a separate ten-second test cadence.

## Security budget and distribution

Nominal coin count does not determine miner purchasing power. The alternative issues one fifth as many CRN per target day early on and spreads roughly the first half of issuance over a longer period. Its effect on actual hash participation depends on CRN purchasing power, available SHA-256 hardware, energy costs, fees, and mining participation. A lower cap provides no evidence of higher demand or a sufficient security budget.

At an unchanged byte limit, a longer interval provides fewer block slots per day and more time for messages to propagate. PoW security research finds that propagation, interval, and stale work interact. Measure propagation percentiles and competing tips on independently operated Testnet nodes before considering a change. More confirmations at a shorter interval should be assessed together with elapsed time, actual work and the risk of a low-hashrate branch. [Gervais et al., On the Security and Performance of Proof of Work Blockchains](https://eprint.iacr.org/2016/555.pdf)

Fees become more significant as subsidy declines. A fee-only regime can create incentives to remine unusually valuable blocks under modeled conditions. A tail subsidy could soften that transition, at the cost of ending the fixed cap. Cairn keeps the stated hard cap and treats fee sufficiency as an open economic risk. [Carlsten et al., On the Instability of Bitcoin Without the Block Reward](https://www.cs.princeton.edu/~arvindn/publications/mining_CCS.pdf)

## Launch decisions

ASERT smooths deviations from scheduled production. Its two-day half-life is an adjustment parameter. Even at the easiest Mainnet target, blocks depend on actual mining. Compare time to first block, cumulative work, observed stale rates, and mining concentration in a measured Testnet rehearsal. Treat any future economic redesign as a protocol change with a declared activation and migration strategy. [Published aserti3-2d specification](https://bitcoin-cash-node.gitlab.io/bchn-sw/bitcoincash-upgrade-specifications/2020-11-15-asert/)

Protocol 1 starts at an average of 65,536 hashes per block on Mainnet, 256 on Testnet, and 16 on Regtest. At their easiest allowed targets, the averages are 4,096, 16, and 2 respectively. These figures are exact for those targets. Each hash succeeds with probability `(target + 1) / 2^256`. The two-minute Mainnet and Testnet interval is the schedule ASERT uses to adjust difficulty, so blocks on a fresh chain can arrive much faster. `mine status` reports `nextTarget` and `nextBlockWork` for the current tip. `nextBlockWork` is the rounded-down expected hash count derived from that target.
