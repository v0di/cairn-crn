# M16 sync repair delivered — 2026-11-16

Current core0.1.0-rc.4 repairs a mined-before-request transaction race that blocked history download. Block sync now reserves4 slots within32 total, caps transactions28 and depends only on outstanding block requests. The demo also waits for the recovered payment at its actual confirming miner. All original validation/balance assertions and15s convergence gates remain.

Evidence:72/72 core,24/24 app, targeted before/after real-TCP regression,5 consecutive complete demos and30s P2P fuzz/0 findings. Separate125-file Windows candidate verified. Current source/checksums/clean-checkout proof are in dist/M16_RELEASE.json; details in M16_SYNC_FIX.md. Earlier M15 artifacts/evidence are historical and preserved. Public/all-platform/independent review and operational launch gates remain incomplete. Personal services, wallet, phone and system protections remain unchanged.

Resume from M16_SYNC_FIX.md, NETWORK_READINESS.md and MAINNET_TESTNET.md. Use isolated var/test-* and var/demo-* data for further tests, never personal funds/setup. Private evidence and session helpers are excluded from releases. No public publishing/mining/store upload, OS trust/firewall changes or personal app installation is authorised by this bug repair.
