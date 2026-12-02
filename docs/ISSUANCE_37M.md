# Cairn monetary policy study

Decision recorded on 2026-12-02 against source revision `936d09b`, before editing consensus.

Retain the 50 CRN initial reward and the 300-second Mainnet and Testnet target. Raise maximum subsidy issuance to exactly 37 million CRN by budgeting 370,000-block epochs. Release the final sub-block-budget remainder as successive one-grain subsidies. The change keeps the initial subsidy per day and avoids making block arrivals slower to achieve a longer issuance schedule. It keeps the reward higher than the old schedule at many later heights and extends the period during which miners receive a subsidy.

## Issuance comparison

The baseline pays `floor(5,000,000,000 / 2^e)` grains per block in each 210,000-block epoch. Summing those rewards independently through epoch 32 produces 2,099,999,997,690,000 grains. With the same arithmetic and 370,000-block epochs the total would be 3,699,999,995,930,000 grains, which leaves 4,070,000 grains unissued. The exact-budget arithmetic below allocates those grains under the same public schedule as all other issuance. The smaller-reward alternative uses that same budget algorithm with 740,000-block epochs.

| At target pace | Previous | A, selected | B |
| --- | ---: | ---: | ---: |
| Initial reward (CRN) | 50 | 50 | 25 |
| Blocks per halving epoch | 210,000 | 370,000 | 740,000 |
| Initial issuance (CRN/day) | 14,400 | 14,400 | 7,200 |
| Maximum issuance (CRN) | 20,999,999.9769 | 37,000,000 | 37,000,000 |
| First reduced reward (height) | 210,001 | 370,001 | 740,001 |
| First halving (years) | 2.00 | 3.52 | 7.03 |
| 50% issued (years) | 2.00 | 3.52 | 7.03 |
| 90% issued (years) | 6.79 | 11.96 | 23.92 |
| 99% issued (years) | 13.42 | 23.64 | 47.27 |
| Last subsidy (height) | 6,930,000 | 12,640,736 | 24,541,473 |
| Last subsidy (years) | 65.88 | 120.17 | 233.30 |

The model assumes 288 blocks per day, 365.25 days per year, and a miner claiming every subsidy. Divide a block height by 105,192 for its expected time after genesis in years. Issued supply is an upper bound for circulating supply. Lost coins, underclaims, and coinbase maturity can make realized or spendable circulation lower. Inflation is issuance during the year divided by issuance outstanding at its start. The first year has no opening balance for that calculation. [Full annual grain-level series](issuance-37m-annual.csv)

| Year | Previous annual / cumulative (CRN) | A annual / cumulative (CRN) | B annual / cumulative (CRN) | Annual inflation previous / A / B |
| --- | ---: | ---: | ---: | ---: |
| 1 | 5,259,600 / 5,259,600 | 5,259,600 / 5,259,600 | 2,629,800 / 2,629,800 | — |
| 3 | 2,629,800 / 13,139,400 | 5,259,600 / 15,778,800 | 2,629,800 / 7,889,400 | 25.02% / 50.00% / 50.00% |
| 5 | 1,314,900 / 17,074,500 | 2,629,800 / 22,399,000 | 2,629,800 / 13,149,000 | 8.34% / 13.30% / 25.00% |
| 10 | 325,725 / 20,346,750 | 1,314,900 / 31,649,000 | 1,314,900 / 22,399,000 | 1.63% / 4.33% / 6.24% |

## Value, distribution, and mining

Increasing the maximum supply changes the fraction of eventual supply represented by one CRN. It does not determine the purchasing power of that fraction. Demand, the ability to trade, miner operating costs, and the availability of willing counterparties jointly affect prices and realized selling pressure. Miners can sell part of newly issued supply to pay operating costs. Schedule A increases that potential flow relative to the baseline after the old first halving. The gentler early cliff may sustain participation for longer, but more issuance can put pressure on thin order books if demand fails to grow. A longer issuance period can broaden distribution when new miners enter, while concentrated hash power can still direct most rewards to a small set of operators. Observed relationships between liquidity, volatility and market activity on established markets do not estimate an effect for pre-launch Cairn. [Brauneis et al. on exchange liquidity](https://madoc.bib.uni-mannheim.de/64079/1/Bitcoin-unchained--Determinants-of-cryptocurrency-_2022_Journal-of-Empirical.pdf)

The following scenarios are arithmetic illustrations at the end of year 5. Assume a hypothetical market valuation, divide it by the fully claimed supply, then multiply the resulting price by 288 times subsidy plus average fee per block. The 10 TH/s miner's expected gross revenue is scaled by its share of network hash rate. Costs, stale work, slippage, outages, and exchange access are excluded. None of the market valuations, fee rates, or hash rates is a forecast.

| Implied market value | Fees (CRN/block) | Network hash rate | Model $/CRN previous / A / B | 10 TH/s gross $/day previous / A / B |
| ---: | ---: | ---: | ---: | ---: |
| $1m | 0 | 0.1 PH/s | 0.0586 / 0.0446 / 0.0761 | 21.08 / 32.14 / 109.51 |
| $5m | 0.25 | 1 PH/s | 0.2928 / 0.2232 / 0.3803 | 10.75 / 16.23 / 55.03 |
| $20m | 1 | 10 PH/s | 1.1713 / 0.8929 / 1.5210 | 4.55 / 6.69 / 22.34 |

The illustration can yield lower price and higher gross revenue under A than under the baseline because A still pays 25 CRN per block in year 5. Scenario B has a higher year-five price at the same hypothesized valuation because its circulating supply is smaller, but initially gives miners only half the subsidy per block at the same coin price. A preserves the existing starting subsidy in a period where participation is uncertain. Hash rental and repurposable SHA-256 hardware matter on a low-hash-rate network. Five-minute blocks and a larger eventual cap alone establish no security threshold. If fees eventually dominate, fee clustering and reorg incentives can matter even before the formal final subsidy. The cited work models other networks and informs the risk, rather than predicting outcomes for Cairn. [Budish on proof-of-work security economics](https://www.nber.org/papers/w24717) · [Carlsten et al. on fee-dominated mining](https://economics.princeton.edu/working-papers/on-the-instability-of-bitcoin-without-the-block-reward/)

## Arithmetic decision

In complete epoch `e`, let `R = floor(cap / 2^e)` denote the remaining authorized grains and `B = R - floor(R / 2)` its epoch budget. Divide `B` by the epoch length. Every block receives the quotient and the first remainder-many blocks receive one additional grain. Once the budget first fits within one grain per block, pay one grain per block until all remaining grains are exhausted. For A that begins at height 12,210,001 and pays 430,736 one-grain subsidies. The last subsidy before this tail is also one grain.

The complete budgets telescope to the cap less the remaining grains, and the tail exactly exhausts that remainder. Within each epoch the extra grains occur at the start. The next complete epoch starts with at most the previous epoch's ending reward because its budget is at most half of the previous budget rounded up, and complete epochs have a quotient of at least one. The implementation and independent wide-integer oracle must verify monotonicity over all heights. Genesis and heights after exhaustion pay zero. Monetary arithmetic is integer-only. Calendar and price arithmetic appear only in this study.

Keep Cairn's existing ASERT half-lives and target limits. Difficulty follows observed production relative to the target. It does not set the total issuance budget. [ASERT specification and integer reference](https://documentation.cash/protocol/forks/2020-11-15-asert.html)
