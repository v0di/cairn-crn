# Cairn 0.1.0-rc.1 validation report

Wallet applications added in the subsequent scope: see [apps/VALIDATION_REPORT.md](apps/VALIDATION_REPORT.md) for Windows native/PWA releases, real UI transfer/restore/reorg tests, HTTPS pairing, benchmarks, exact artifact hashes and physical-mobile limitations. Core rules remain unchanged; the 33-test chain suite was rerun and passed after the app additions.

Date: 2026-11-14. This report distinguishes actual local evidence from supplied configurations and unavailable checks. The implementation is an experimental release candidate, not an independently audited or mainnet-ready cryptocurrency. The full cross-platform/external-assessment completion gate is not claimed satisfied.

## Environment and exact commands

Workspace: `<original-workspace>`. Windows10.0.26200 x64, Intel Core i5-8265U @1.60GHz, 8 logical CPUs, 21361287168 bytes RAM. Initially Rust/cargo and a native linker were absent, installed Node was26.13.0, sandbox DNS and loopback connects failed. Approved elevated execution enabled loopback and official dependency downloads. An official Node26.13.1 Windows x64 archive was downloaded over HTTPS and checked against the official SHASUMS256 manifest: SHA256 `e2edda75bfb089654705cf65a13b58933bfd5f57148e8ebda916f58a2474f1f7`. Final commands use that local runtime. OpenSSL3.5.9, SQLite3.54.1; full component inventory is RUNTIME_SBOM.json. No runtime binary was rebuilt from source.

PowerShell runtime selection and reproducible developer commands:

```powershell
$env:Path = (Resolve-Path 'var/runtime/node-v26.13.1-win-x64').Path + ';' + $env:Path
node --version
npm ci --ignore-scripts --cache var/npm-cache
node tools/check.mjs
node --test test/*.test.mjs
node tools/demo.mjs
node tools/fuzz.mjs --seconds 30
node tools/bench.mjs
node tools/workload.mjs --seconds 60
node tools/sbom.mjs
node tools/audit.mjs
node tools/reproduce.mjs
node tools/release.mjs
```

The aggregate command is `node tools/validate.mjs` or `npm run validate`. `evidence/validation.json` records exact executable paths, arguments, elapsed time, exit codes and per-command log files. These machine records are authoritative for the final rerun. `tools/check.mjs` also binds all reviewed source files to REVIEWED_FILES.json; subsequent documentation-only edits require explicit review and manifest regeneration.

## Executed evidence

- Final core/unit/property/model/network/wallet/fault suite:33/33 passed,0 failed,0 skipped on26.13.1. Eight additional independent simultaneous-send trials passed after the wallet SQLite setup repair. Exact aggregate test duration18.364s; full TAP-style output is evidence/validation-1.log.
- Five-process CLI demo plus sixth new full node passed. Discovery, mature rewards, signed transfer/change/fees/relay, invalid signatures/targets/rewards, conflicting spends, bootstrap loss, forced crash/restart, partition/reconnection, shorter harder fork, reorg mempool/history, fresh genesis sync, encrypted backup/restore/rescan and full replay all asserted.
- In the final partition demo, incumbent height13/work126 lost to height9/work163. Reconnect/startup/convergence2080ms; fresh-node genesis sync including startup2224.61ms. Final height10 theoretical/observed supply50000000000 grains (500 CRN). Independent wallet equations: Alice24920000000, Bob79999000, Carol25000001000 grains; sum50000000000. A further empty node also synced/verified history from a surviving peer while the original bootstrap process was absent, then shut down. This strengthened demo was rerun after the aggregate suite, without changing production code.
- Final timed fuzz campaign on26.13.1:30.934793 seconds,1502142 executions, parsers375536, tx375536, block375535, P2P375535; zero unexpected exceptions/findings. Mutation is deterministic and not coverage-guided. Corpus is committed under fuzz/corpus. Extended campaigns/native instrumentation remain unperformed.
- Final sustained five-node workload on26.13.1:100 blocks,9 signed transfers,67.2213 seconds total, four forced peer crashes/restarts and repeated oversized traffic. Maximum observed node RSS76722176 bytes, largest observed write queue1171 bytes. Final convergence check296.46ms. Transfer construction+KDF+CLI+relay observations426.47–812.77ms. All5 nodes replayed supply=500000000000 grains and recipient balance=900000 grains. Final per-node disk bytes1247528/1218760/1218760/1218760/1218760. Expected connection-error counters from churn/refused stale endpoints5/6/2/5/0, malformed traffic rejections2 on the attacked peer (cooldown drops subsequent connections); these are not hidden as zero errors. Raw100 samples and actual metrics are in evidence/workload.json.
- Fault tests executed actual SQLite page-quota SQLITE_FULL, corrupt/truncated database records, UTXO/index corruption, failed commit/reorg transaction, lock contention, lost successful broadcast response and independent simultaneous wallet CLI processes. A process was killed during a multi-block mining request and restarted successfully. This is not a physical power-cut or a filled host volume.
- Strict ESLint zero-warning check, Prettier check, module syntax checks, limited local secret-pattern scan, licence allowlist and SBOM generation passed. Registry audit returned0 advisories for79 pinned development packages. There are no production npm dependencies; npm's prod count includes the root package. Audit does not inspect bundled native runtime code.

## Performance scope

Final patched-runtime measurement:6688.68 Ed25519 verifications/s (2000 samples),5892.91 one-input tx validations/s (2000),16933.91 empty-block consensus validations/s (2000, no mining/storage),59.32 mine+validate+SQLite FULL empty-block commits/s (100),116.35 complete100-block replay/verifications/s (10),77777.37 prepared-per-operation indexed block lookups/s (10000). The100-block chain had19224 canonical block bytes and1218784 database/WAL bytes while open. Measurement process RSS ended at68689920 bytes.

Targets in SPEC.md (100 verifications/tx validations per second,20 durable empty-block commits/s, local partition recovery<15s, workload RSS<256MiB) were met on this small workload. `evidence/bench.json` and `evidence/demo.json` provide final rerun measurements, including isolated block validation and fresh-node startup/sync. Results are one-host warm-runtime measurements, not independent replication, full blocks, adversarial maximum history, global scalability, ASIC resistance, energy efficiency or mining profitability evidence.

## Repairs and unsuccessful checks retained

Initial hard-link file installation failed with EPERM in the sandbox; replaced by cooperating-writer lock/fsync/rename and tested. Initial loopback test failed EACCES; successfully rerun through authorised elevated execution. The first fuzz harness misclassified an expected RuleError because its error name was not set; fixed error typing and preserved evidence/fuzz-initial-harness.json and the malformed input. This was a harness defect, not a discovered consensus bypass.

The first full31-case run had29 passes and2 worker startup failures under inherited test-runner flags. Fixed explicit worker argv and preserved evidence/validation-worker-failure.json/.log; the wallet/network regressions then passed. An interim clean-copy build failed strict lint on newly edited packaging code while review was still in progress; fixed formatting/braces without disabling rules/tests, retaining evidence/validation-interim-clean-lint-failure.json/.log. A later concurrent-send run had both children return SQLite initialisation errors; wallet setup no longer races an initial journal-mode transition before setting the busy timeout, closes failed constructors and reports nonsecret backend detail. Eight post-repair repeated races and the final33-case suite passed. Substantive review findings/fixes R01–R20 are in REVIEW.md, including strict UTF-8, Unicode RPC comparison, bounded responses, side-fork cursor, pre-replay header rejection and durable wallet reorg reservations.

## Final packaging gate

The supported aggregate suite completed 9/9 commands with exit 0: strict build,33 tests, CLI demo,30-second fuzz, benchmark,60-second workload, licence/SBOM, live npm audit and clean-build reproduction. See evidence/validation.json and validation-0.log through validation-8.log. The subsequent strengthened bootstrap-loss demo also passed and is in evidence/demo.json.

Two clean local Git checkouts installed locked dependencies, passed documented builds, and produced byte-identical deterministic source archives. Checkout A ran the complete33-case suite; B ran committed consensus vectors. Both used the same Windows host/runtime, so this does not establish independent-environment or native runtime reproducibility. After the final documentation refresh the clean-checkout comparison and packaging are repeated; final commit/hashes are recorded in evidence/reproducibility.json, dist/MANIFEST.json and dist/SHA256SUMS, avoiding a self-referential checksum inside this source report. Source packaging uses fixed timestamps/modes/owners and a reviewed file allowlist; no byte-difference cause was observed in the successful comparison. No test wallet, token or node database is included.

## Not executed or externally required

- Linux/macOS CI configurations supplied; neither platform is available here. WSL executable reports no installed WSL, Docker/Clang are absent. No claim that remote CI ran.
- No ASan/UBSan/TSan-instrumented native Node/OpenSSL/SQLite build, coverage-guided native fuzzing, multiday soak, hardware fault/power-cut campaign, real block-device ENOSPC, multi-host Internet load/eclipsing or independent implementation interoperability campaign ran. These require additional environments/assessment.
- Hidden TTY password/unlock-session UI is implemented; automated execution used protected stdin pipes and library session lock/expiry tests. That UI was not exercised interactively here.
- Source distribution is portable and reproducibly packaged on this host; independently compiled native runtime and independent OS reproducibility are not established. External runtime provenance was checksum-over-HTTPS, not an independently verified signing ceremony.
- Deep valid forks and whole-state rewrites remain resource/scaling risks; local caps are explicit experimental limits. There is no pruned/large-history production storage implementation, robust ASN diversity system, encrypted/authenticated transport or mnemonic wallet mode. These are not silently advertised as present.
- Public operation requires independent security/cryptographic review, actual independent nodes/miners, monitored bootstrap endpoints, operational alerts/incident handling and a real private vulnerability reporting channel. None has been deployed or fabricated, and no real-value mining or public network launch occurred.

Implemented-and-tested versus supplied/external mappings are in TRACEABILITY.md. All remaining limitations must accompany this candidate; the requested complete validation is not represented as finished merely because local tests pass.

Native mobile follow-up0.3.0: see [apps/mobile/VALIDATION_REPORT.md](apps/mobile/VALIDATION_REPORT.md). Android APK/AAB compilation and existing33 chain tests passed again. iOS/device/store distribution gaps and Android build-tool advisories are explicitly recorded there; they do not change consensus.

Guided local setup follow-up: SETUP.md and tools/local-setup implement persistent launchers with an existing-node gateway-only mode and an optional isolated owned regtest node. Actual desktop profile/backup and public-address agreement were checked; encrypted backup was copied to the authorized phone. Selected var/n1 height189, HTTP200, verified TLS and live public balance were recorded in evidence/setup. Local private control parser/authentication/lifecycle tests passed2/2. Actual Android compilation/JVM/lint and hardware3/3 tests are detailed in apps/mobile/VALIDATION_REPORT.md. The original broad user-CA development policy was removed from current source in favor of app/domain-scoped trust; the user reported removing the global CA. No test substitutes for pending private user pairing/import/password entry or payment confirmation. Historical release artifacts/checkouts remain those previously reported; this personalized local APK is not a newly validated public release.

Final QR/M11 follow-up: canonical JSON app17/17, core35/35 and browser/Electron5/5 pass. Packaged110-file desktop launch/checksums and gateway automatic renewal/recovery/real app exit/graceful Windows stop passed, without touching the full node. Generic Android241 tasks/3m16s, JVM10/10/lint/bundle/signature pass; personalized physical3/3 and optical address capture remain separately scoped. Two clean app-source installs produced15 identical browser assets. First paint325ms/dashboard1033ms on one local i5-8265U Windows host. Actual selected chain recovered at height190; TLS/current invitation checks passed. Full commands/artifact hashes/retained49 build advisory occurrences and pending optical pairing/iOS/store/external gates: [mobile validation report](apps/mobile/VALIDATION_REPORT.md). Source checks and final archive results are under evidence/setup, not inferred from these test counts.

2026-11-15 scoped appearance/Send privacy follow-up: see apps/APPEARANCE_UPDATE.md for exact commands/evidence.6 UI,22 app,10 JVM and3 actual device tests pass;113-file Windows package verified. Final Android update installed, iOS asset sync only. Earlier broad release-readiness limits remain.

Current Mainnet/Testnet engineering revision: [M14_VALIDATION.md](M14_VALIDATION.md) supersedes older performance/storage/dependency scope descriptions. [MAINNET_TESTNET.md](MAINNET_TESTNET.md) contains setup and launch gates. Existing earlier evidence/artifacts are retained as history.

M14 final implementation closeout (2026-11-16): complete supported core 9/9,63/63 tests; app24/UI6, clean Android213/JVM10, actual Mainnet/Testnet qualification and verified portable124 pass. See M14_VALIDATION.md for precise evidence, reproducibility scope and remaining incomplete public/all-platform/native/independent gates. Current hashes live in dist/M14_RELEASE.json. Older results/artifacts remain historical.

M15 (2026-11-16) supersedes current counts:70 core/24 app;241-task native build;233 observed selected dependencies/0 matches with102 historical matches retained. Frozen10-minute rich run4481 transfers/285 blocks/4 crashes and6-node replay/oracle comparisons passed. See M15_READINESS.md and dist/M15_RELEASE.json. Overall public/all-platform completion remains unsatisfied.

M16 rc.4: reported demo sync race reproduced and repaired, plus a final-miner demo sequencing fix.72 core/24 app,5 complete demos with unchanged15s gate,30s P2P fuzz and125-file portable verification pass. See M16_SYNC_FIX.md/dist/M16_RELEASE.json for actual clean-source hashes, evidence and remaining external limitations.
