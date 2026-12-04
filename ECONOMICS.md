# Cairn monetary policy

Cairn authorizes exactly 37,000,000 CRN across all mining rewards if every reward is claimed in full. Fees redistribute existing grains. Mainnet and Testnet target 300 seconds per block. At that pace the initial 50 CRN reward issues 14,400 CRN per day and matures after 100 blocks, approximately 8 hours and 20 minutes. Underclaimed rewards reduce realized issuance.

The 370,000-block reward epochs target a first halving about 3.52 years after genesis. The final positive subsidy is one grain at height 12,640,736, about 120.17 years after genesis at the target pace. The exact grain arithmetic and the treatment of fees are in [PROTOCOL.md](PROTOCOL.md).

At the initial targets, a Mainnet proof takes 2,048 attempts in expectation and a Testnet proof takes 128. At the easiest permitted targets those figures become 32 and four. Each attempt uses the profile's memory-hard proof. Hashrate changes, the starting difficulty and chance can make actual block intervals differ substantially from the target. ASERT adjusts work using ancestral timestamps.

The [economic comparison](docs/ISSUANCE_37M.md) gives the modeled supply and miner revenue at different levels of demand and fees. Its earlier hash-rate scenario represents a share of aggregate mining output. Use measured Argon2d throughput to assess hardware costs. Supply arithmetic cannot predict CRN's purchasing power, liquidity or mining participation.
