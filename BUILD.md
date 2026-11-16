# Build, test and release

Pin Node 26.13.1, ESLint 10.15.0 and Prettier 3.10.1. `package-lock.json` records transitive development dependencies/integrities. There are zero production npm packages and no blockchain framework, native addon, install script or generated consensus code.

```sh
npm ci --ignore-scripts
npm run build
npm test
npm run validate
npm run release
```

`npm run build` requires the exact runtime, syntax-checks every first-party module, runs ESLint with zero warnings, Prettier check, and limited local secret patterns. `npm run validate` also executes the multiprocess demo, 30-second mutation fuzz campaign, benchmarks, at least 60-second/100-block workload, licence/SBOM checks and clean-directory reproducibility comparison. Evidence is written to `evidence/validation.json` and per-step logs. Suite failure stops validation. Formatting repair: `node node_modules/prettier/bin/prettier.cjs --write .`; lint repair must be reviewed, never disable failed checks.

Individual commands:

```sh
node --test test/consensus.test.mjs test/chain.test.mjs test/wallet.test.mjs test/network.test.mjs test/fault.test.mjs
node tools/demo.mjs
node tools/fuzz.mjs --seconds 30
node tools/fuzz.mjs --target p2p --seconds 60 --seed 19781
node tools/bench.mjs
node tools/workload.mjs --seconds 60
node tools/sbom.mjs
node tools/reproduce.mjs
```

Fuzz targets cover canonical parsers, transaction validation against a funded UTXO, full block validation, wire framing and the actual P2P message handler. This is deterministic mutation with preserved seeds and unexpected-exception corpus; it is not coverage-guided libFuzzer and does not instrument the native runtime. Extend campaigns and native coverage before public operation. The initial harness classification defect and successful rerun are recorded in VALIDATION_REPORT.md.

Check registry advisories explicitly (network required):

```sh
npm audit --json
```

The audit includes development packages; it does not assess Node/OpenSSL/SQLite. Review Node security advisories and SBOM components independently. Official runtime download was verified against its HTTPS checksum manifest; no independent release-signing key trust was configured. Do not install a replacement binary from an unauthenticated mirror.

The portable release is `dist/cairn-0.1.0-rc.2-source.tar`, plus `dist/MANIFEST.json` (per-file SHA256) and `dist/SHA256SUMS`. It includes original code, tests, corpus, config, tooling and documentation. It excludes node_modules, runtime downloads, Git internals, credentials, test wallets, chain databases, private test directories and evidence logs. Source archive paths are sorted; modes, owner IDs and mtimes are fixed. Node runtime is an external dependency; no claim of a self-contained native executable or reproducibly built Node binary.

`tools/reproduce.mjs` creates two clean local Git checkouts from committed reviewed source when run inside a clean repository; from an extracted release without Git, it copies the release allowlist into two fresh directories. Each installs locked development dependencies, refreshes host SBOM output consistently, runs the documented build, and runs the complete suite in A/consensus vectors in B before comparing deterministic source archives. Only generated SBOM working-tree changes are tolerated; other source changes must be reviewed/committed. This tests source-package reproducibility on one host, not independent compiler/OS reproducibility. Linux/macOS/Windows CI is supplied, but only actual host results are claimed in VALIDATION_REPORT.md. No sanitizer-capable instrumented runtime or Rust concurrency checker was available; these checks remain external work.

Use `npm run validate` on distributions that install npm separately from the Node executable: it supplies `npm_execpath` to the audit/reproduction tools. The direct individual commands above work with the tested Windows distribution, which bundles npm beside node.exe.

To extract on systems with tar, create an empty directory and use `tar -xf <absolute-artifact-path>`, then run the build commands in that directory. No network is needed to run node/wallet/miner/demo once Node is installed; dev checks additionally need cached or downloaded locked development packages.

Desktop M14: packaging includes separately verified Node26.13.1 for gateway services (NODE_RUNTIME.lock.json) and official Electron45.3.3/embedded Node24.22.3 (apps/electron-runtime.lock.json). Follow apps/DESKTOP_RUNTIME.md for its project-local installer and verified payload selection; npm registry wrapper45.3.3 was unavailable, so the official publisher-checksummed release archive is provisioned using pinned installer libraries. Older45.3.2 packages remain historical. No native runtime was independently rebuilt.
