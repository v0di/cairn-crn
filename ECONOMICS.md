# Cairn monetary policy

See the [37 million CRN economic study and issuance tables](docs/ISSUANCE_37M.md) for the current candidate. It retains five-minute blocks and uses an exact grain-level issuance budget.

## Historical assessment of the five-minute target

The proposal changes block frequency and keeps the existing ledger monetary rules. The coin cap is the sum of all positive subsidies with integer grain rounding. Rewards still begin at 50 CRN, halve every 210,000 blocks, terminate at height 6,930,001, and can produce at most 20,999,999.97690000 CRN. Fees redistribute coins. Underclaimed issuance permanently reduces the realized total.

| Quantity at target pace | Previous two-minute chains | Five-minute chains |
| --- | ---: | ---: |
| Blocks per day | 720 | 288 |
| Initial issuance per day | 36,000 CRN | 14,400 CRN |
| Reward maturity at 100 blocks | 3h 20m | 8h 20m |
| First halving | 291.67 days | 729.17 days |
| Last positive subsidy at height 6,930,000 | ~26.35 years | ~65.88 years |
| Maximum raw blocks at 1 MiB per block | 720 MiB/day | 288 MiB/day |

The existing block space per block stays fixed. At sustained full utilization the five-minute schedule provides 40% of the previous payload capacity per day. The extra time between blocks can reduce lost work from propagation. A useful illustration assumes Poisson discoveries and fixed propagation delay of two seconds. The chance that a second block is found during that window is `1 - exp(-2 / interval)`, about 1.65% at two minutes and 0.66% at five. This is a model of overlapping discoveries. Actual stale rates depend on how quickly work reaches miners, competing tips, and hashrate distribution. [Gervais et al.](https://ethz.ch/content/dam/ethz/special-interest/infk/inst-infsec/system-security-group-dam/research/publications/pub2016/ccs16_gervais.pdf)

Six confirmations shift from roughly 12 minutes to 30 minutes at target pace. Equivalent confirmation counts have no general security equivalence across different hashrates or attacker fractions. At the same CRN price and before fees, the early subsidy revenue per day falls by 60%. That can reduce hash participation. Fee income, miner operating costs, coin purchasing power, and market concentration are unmeasured. A low-hashrate SHA-256 launch remains vulnerable. The unchanged fixed monetary cap means rewards eventually rely on fees alone, for which fee concentration and undercutting are residual incentive risks. [Carlsten et al.](https://economics.princeton.edu/working-papers/on-the-instability-of-bitcoin-without-the-block-reward/)

The 300-second interval sets the ASERT schedule. The same two-day half-life doubles expected work for each two days that the chain is ahead of schedule, before target clamping and integer rounding. First-block expected work remains 65,536 hashes on Mainnet and 256 on Testnet, with easiest permitted work of 4,096 and 16 respectively. Fast launch blocks remain possible. Changing the schedule alone does not calibrate startup difficulty to unknown mining participation. [Bitcoin Cash Node ASERT specification](https://upgradespecs.bitcoincashnode.org/2020-11-15-asert/)

Use elapsed time, cumulative work, hash participation, observed reorgs, propagation and fee pressure when assessing the rollout. Regtest retains fast local validation at its original timing. See [the transition specification](FIVE_MINUTE.md) for the deliberate chain separation and storage compatibility.
