# M16 transaction-request / block-sync race

The user reported tools/demo.mjs:152 timing out during the partition's eight-block download. Both preserved user runs show source height13 while followers stop at5/6. A fresh isolated reproduction captured ready peers, zero protocol rejections and one unanswered object request on each stalled follower.

Root cause: an announced transaction can be mined before its get request is served. Version1 sends no reply once it is absent from the mempool. Block synchronization incorrectly required every pending request, including that transaction, to finish. The transaction timeout and reconnect exceeded the demo's15-second bound.

Acceptance: deterministic real-TCP race regression must fail before the fix and catch up within5s afterwards while the unanswered request remains pending. Reserve4 block slots and allow at most28 pending transactions within the existing32 total; per-kind limits apply cumulatively across inventories. Preserve wire version1, consensus validation, the demo's15s convergence gate, peer rate/queue limits and personal services/data. Run the complete suite, repeated real demos, source review and clean-source verification, then produce a new candidate with explicit evidence. No public launch or phone installation.

Current work and evidence: evidence/m16 (private), new isolated var/test-* and var/demo-* data only. No wallet/ledger repair on personal data is needed.

A repeated full demo also caught a separate orchestration race: peer4 had recovered the payment, but miner3 had not yet received it when the next block was mined. The demo now waits for that exact transaction in miner3's mempool before mining. All original balance/fee/supply assertions and15s limits remain. The intermediate failing run is retained; it is not counted as a successful demo.

## Completed verification

The deterministic real-TCP race and capacity tests both failed on rc.3, then passed without changing their assertions. Focused race/network/egress9/9 passed13.139s. Complete core72/72 passed62.467s and app24/24 passed47.996s. After correcting the final-miner wait, all5 consecutive full CLI demonstrations passed the original15s convergence gate and every invalid-object/payment/reorg/fee/supply/backup/restore/rescan assertion. Greater-work shorter-fork convergence measured3402–4585ms across those runs. P2P mutation fuzz30.027s/1198752 executions/0 findings; no coverage guidance or sanitizer.

A separate Windows portable candidate at apps/release/Cairn-Wallet-0.3.1-m16-sync-fix-win32-x64 passes125 payload hashes, comparison of all current src files, actual Electron45.3.3/Node24.22.3 launch and authenticated RPC. Its privacy scan found0 matches; private scan evidence is now candidate-scoped. Source/current checksums and final clean-source proof are consolidated in dist/M16_RELEASE.json. Native app bytes and dependencies were not modified; M15 native/platform evidence keeps its original scope.

This repairs the reported test failure; it does not establish public-network readiness. The version1 transaction timeout/retry policy remains. No personal wallet, node/gateway service, phone installation, system trust/firewall/router or public network was modified. Original user failures, the failing-before-fix regressions and the intermediate demo sequencing failure remain under excluded evidence/m16.
