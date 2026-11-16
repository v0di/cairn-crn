# Cairn (CRN)

An original, standalone SHA-256 Proof-of-Work payment cryptocurrency. The node validates its own UTXO ledger from an unspendable genesis, signs payments with Ed25519, synchronises over real TCP, selects greatest cumulative work with integer ASERT, and stores validated blocks and UTXOs atomically in SQLite. The local CLI wallet uses scrypt and AES-256-GCM; private keys never enter the node or P2P service.

Provisional name/ticker, no trademark clearance. Experimental release candidate; no public network, independent audit or mainnet-readiness claim. Read [VALIDATION_REPORT.md](VALIDATION_REPORT.md), [THREAT_MODEL.md](THREAT_MODEL.md) and [REVIEW.md](REVIEW.md) before using it.

**Current candidate:** core0.1.0-rc.4 and wallet0.3.1. The [M16 sync repair](M16_SYNC_FIX.md) fixes the reported demo timeout; dist/M16_RELEASE.json records current source/artifacts/checksums. The Windows candidate uses m16-sync-fix. [M15 qualification](M15_READINESS.md) and native artifacts retain their earlier scope. iOS/store/public-operation gates remain incomplete.

**Desktop and phone wallets:** see [apps/README.md](apps/README.md) for the native Windows desktop app, responsive installable iPhone/Android web app, screenshots, local signing, receiving QR codes, transfers and CLI-compatible backups. Start an isolated wallet preview with `node apps/tools/demo.mjs` after the app build. App dependencies are isolated in `apps/`; the node still has no production npm dependency.

## Build and quick start

Install the exact Node version in `.node-version` (26.13.1). No production npm dependencies and no compiler are needed. Rust was the preferred language, but the initial host lacked Rust and a native linker; the implemented alternative and native boundaries are documented in DECISIONS.md.

```sh
npm ci --ignore-scripts
npm run build
npm test
npm run demo
```

`npm run demo` is the single-command local demonstration: creates fresh random encrypted wallets and five independent node processes, mines, transfers, partitions, selects a shorter harder fork, restores a wallet and syncs a sixth node from genesis. It exits after shutting down every node, reports assertions, and writes evidence and private test data under `evidence/` and `var/demo-*`. Passwords are generated in memory and discarded. Demo wallets are disposable and excluded from releases. Never use demo addresses for value.

On this Windows workspace, a verified runtime is available locally. In PowerShell, select it before running the commands above:

```powershell
$env:Path = (Resolve-Path 'var/runtime/node-v26.13.1-win-x64').Path + ';' + $env:Path
node --version
```

Build means strict syntax/lint/format/secret checks of executable modules; JavaScript has no native compilation step. The portable source release needs Node installed separately. See BUILD.md for clean build, release, provenance and reproducibility limitations.

## Operate two local nodes

All values are integer grains: 100000000 grains = 1 CRN. Explicit `--network regtest` confines easy development mining to that network. The commands below run in project root. Keep the first command running in its terminal:

```sh
node src/cli.mjs node start --network regtest --dir var/n1 --port 39371 --rpc-port 39372 --allow-local
```

In another terminal, optionally run a second node:

```sh
node src/cli.mjs node start --network regtest --dir var/n2 --port 39373 --rpc-port 39374 --peer 127.0.0.1:39371 --allow-local
```

Wallet creation prompts securely for a password (12..1024 bytes). Use independent passwords and preserve them. These commands finish immediately after writing the encrypted wallet:

```sh
node src/cli.mjs wallet create --network regtest --wallet var/alice.wallet
node src/cli.mjs wallet create --network regtest --wallet var/bob.wallet
node src/cli.mjs wallet address --network regtest --wallet var/alice.wallet
node src/cli.mjs wallet address --network regtest --wallet var/bob.wallet
```

Copy each returned address into the corresponding command. In PowerShell, capture the addresses and mine/transfer without editing them manually:

```powershell
$alice = (node src/cli.mjs wallet address --network regtest --wallet var/alice.wallet | ConvertFrom-Json).address
$bob = (node src/cli.mjs wallet address --network regtest --wallet var/bob.wallet | ConvertFrom-Json).address
node src/cli.mjs mine local --network regtest --dir var/n1 --address $alice --count 4
node src/cli.mjs wallet balance --network regtest --dir var/n1 --wallet var/alice.wallet
node src/cli.mjs tx transfer --network regtest --dir var/n1 --wallet var/alice.wallet --address $bob --amount 100000000 --fee 1000 --yes
node src/cli.mjs mine local --network regtest --dir var/n1 --address $alice --count 1
node src/cli.mjs wallet balance --network regtest --dir var/n2 --wallet var/bob.wallet
node src/cli.mjs wallet history --network regtest --dir var/n2 --wallet var/bob.wallet
node src/cli.mjs node peers --network regtest --dir var/n1
node src/cli.mjs node shutdown --network regtest --dir var/n2
node src/cli.mjs node shutdown --network regtest --dir var/n1
```

The transfer prompts for the password. `--yes` authorises the specified destination/amount/fee; the returned JSON clearly includes network, destination, actual fee (including dust change), txid and signed bytes. For automation, add `--password-stdin` and supply a protected pipe or secret-manager stream. Never put passwords in arguments, environment variables, URLs or shell history.

For a separate miner using template/solution RPC (all networks):

```powershell
node src/cli.mjs mine work --network regtest --dir var/n1 --address $alice --count 1
node src/cli.mjs mine template --network regtest --dir var/n1 --address $alice --out var/template.block
node src/cli.mjs mine status --network regtest --dir var/n1
```

`mine work` actually hashes in a worker thread; mainnet/testnet local generation through `mine local` is rejected. The standalone worker is CPU software, with no ASIC resistance claim.

## Wallet and recovery

```sh
node src/cli.mjs wallet backup --network regtest --wallet var/alice.wallet --out var/alice-backup.wallet
node src/cli.mjs wallet restore --network regtest --file var/alice-backup.wallet --wallet var/alice-restored.wallet
node src/cli.mjs wallet rescan --network regtest --dir var/n1 --wallet var/alice-restored.wallet
node src/cli.mjs wallet reconcile --network regtest --dir var/n1 --wallet var/alice.wallet
node src/cli.mjs wallet intents --network regtest --wallet var/alice.wallet
```

Restore verifies password/authentication before writing a new destination. Only one random-key mode exists; the encrypted backup plus password recovers every receiving/change output for that key by scanning validated history. There is no mnemonic or derivation mode. Preserve `.wallet.state.sqlite` and its WAL alongside a stopped wallet workflow if you also need durable pending-intent recovery. The wallet key file alone restores confirmed funds, but cannot know an uncertain pending transaction absent from the current node. Keep original intent data until resolved. Backups must be stored on an independently protected device and periodically restored for testing.

`wallet unlock` opens a local 60-second TTY session with `address`, `sign <fee-grains> <binary-file>` and `lock` commands; it has no network listener. One-shot operations erase their seed buffers on return. A standalone `wallet lock` errors because it cannot erase another process's memory. `tx construct --out file` creates unsigned, unreserved binary bytes; `tx inspect --file file`, `tx sign --file file --out signed-file`, and `tx broadcast --file signed-file` support separate steps. CLI construction/signing/transfer verifies selected input values and owners against hash-committed previous transaction bytes from the selected node. `tx sign` now requires a running matching node and an exact `--fee` (default1000 grains); specify the actual fee including any dust change. Blind offline file signing is no longer supported by the CLI. Inspect destination/amounts before signing. `tx transfer` performs online selection, signing, durable reservation and broadcast together.

First accepted conflicting spend wins mempool policy. Concurrent sends reserve outpoints in a SQLite transaction: one may fail with a conflict instead of silently spending twice. Fees >=1000 grains and outputs >=1000 grains are policy; smaller change becomes additional fee. If submission loses its response, the intent remains `uncertain` and reserved. Query `tx status --txid ID`, reconcile, or use `wallet rebroadcast --txid ID --yes`. `wallet cancel --txid ID --yes` releases a local reservation and explicitly warns that it cannot revoke a signed transaction. Never infer failure merely from a timeout.

## Verification, reindex and operating notes

```sh
node src/cli.mjs chain verify --network regtest --dir var/n1
node src/cli.mjs chain integrity --network regtest --dir var/n1
node src/cli.mjs chain reindex --network regtest --dir var/n1
node src/cli.mjs chain export --network regtest --dir var/n1 --out var/validated-blocks
node src/cli.mjs chain import --network regtest --dir var/rebuilt --file var/validated-blocks
node src/cli.mjs genesis show --network regtest
node tools/genesis.mjs
```

Stop the node before offline chain commands; exclusive lease failures are intentional. Verification replays history from genesis and checks stored blocks/index/work/UTXOs. Reindex validates raw block records and reconstructs indexes/UTXOs, with no trust in corrupt work metadata. If canonical records are corrupt, preserve the old directory and rebuild a fresh one from exported valid blocks or permissionless peer sync. Never delete a live WAL/SHM file. SQLite transactions recover committed state after crashes, subject to local filesystem guarantees; use local filesystems, not network shares.

Atomic wallet writes use fsync, rename and a cooperating-writer directory lock. If a crash leaves `FILE.write-lock` or `FILE.<random>.tmp`, stop wallet processes, preserve all files, validate any complete encrypted temporary file using `wallet restore --file ... --wallet <new-path>`, compare addresses, then remove only the stale empty lock directory. Do not overwrite the sole surviving backup. Windows lacks a portable directory-fsync API, so verify backups after abnormal power loss.

Disk/state capacity stops are local errors, never altered consensus. Default block history cap is 10000 blocks/256MiB canonical bytes, SQLite main-file cap512MiB, state cap100000 UTXOs/200000 ancestry tx IDs. This candidate is sized for experiments; larger public operation needs assessed storage/validation improvements. Deep-fork replay and whole-state persistence trade speed for simplicity. RPC history/UTXO pagination is automatic in wallet CLI; reorg during a paged scan produces a retry error instead of mixing tips. Pending mempool contents are not durable; rebroadcast wallet intents after restart.

Network identities/ports/genesis are distinct for mainnet, testnet and regtest. Runnable examples are in `configs/`, selected with `node tools/run-config.mjs configs/regtest.json`. Main/test configurations still bind loopback. Independently operated peers may expose only the P2P port using `--bind 0.0.0.0` and add multiple explicit IP bootstrap sources via repeated `--peer`. No public seeds exist in this repository. Peers discovered from bootstrap sources keep communicating after sources disappear. `--connect-only` suppresses discovery and accepts only configured listening endpoints; useful for controlled partitions, but it reduces diversity. Keep RPC local and preserve its token permissions.

Run `node src/cli.mjs --help` for the full command list. See PROTOCOL.md for consensus, WIRE.md for network/API bounds, BUILD.md for validation/release and TRACEABILITY.md for requirement evidence.

Mainnet/testnet candidate: see [MAINNET_TESTNET.md](MAINNET_TESTNET.md) for isolated qualification, independent operator setup, app/gateway pairing, capacity and public-launch gates. The current release is experimental, not publicly launched or independently audited.
