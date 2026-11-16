# Pinned desktop runtime

The candidate uses official Electron45.3.3 with embedded Node24.22.3 and Chromium156.0.8078.100. This addresses the Node security-release mismatch identified as M14-13. Full-node and gateway listeners still require the separately pinned Node26.13.1; desktop phone setup starts that verified executable.

The exact Electron45.3.3 npm wrapper was unavailable at the registry endpoint during validation (404), while its official GitHub release archives/checksum manifest were available. No package version was fabricated. The project directly pins the official installer's existing general-purpose libraries, @electron/get5.1.0 and @electron-internal/extract-zip1.0.8, and an explicit runtime archive lock in electron-runtime.lock.json. The old npm runtime wrapper was removed from the dependency lock. An already-running older app is left untouched.

From the project root with the pinned Node on PATH:

```sh
npm --prefix apps ci --ignore-scripts
node apps/tools/install-desktop-runtime.mjs
node apps/tools/build.mjs
npm --prefix apps run desktop -- --node-dir ../var/YOUR_ISOLATED_NODE --profile ../var/YOUR_DESKTOP_PROFILE
```

The installer verifies the exact publisher SHA256 before native extraction, stages a new runtime under var/runtime, inventories payload hashes, checks the version file and probes the actual Electron/Node versions. A failed staging directory is preserved and never selected. Existing runtime directories are verified and never silently overwritten. The selector rejects changed/missing/extra files and unsafe paths; the main process rejects an unexpected Electron/Node version before loading a wallet profile. It installs no OS trust roots, system service or firewall rule. Keep private runtime caches out of source archives.

Native extraction is an explicit unsafe dependency boundary supplied by the official installer library. Only exact pinned publisher artifacts reach it. These checks establish byte identity, not publisher honesty or an independent native-code audit. Optional platform binaries for the extractor are npm-lock checksummed. Node/Electron native toolchains are downloaded rather than independently rebuilt. Runtime notices are copied into portable packages and the actual runtime is recorded separately in apps/SBOM.json.

Windows x64 installation, full payload validation, real application flows and portable packaging were executed. Pinned Linux/macOS/ARM archives and CI provisioning are supplied; those platforms remain untested here. Portable packaging currently supports Windows only. macOS signing/notarisation, production signing/update distribution and independent-host reproducibility remain external work.
