# Licences and dependency boundaries

First-party code/documentation: MIT, LICENSE. No ledger, consensus engine or cryptocurrency source tree is vendored, translated or renamed. Published algorithms and constants are attributed in SOURCES.md. Standard public RFC test vectors are fixtures, not secret wallets.

Node is an external runtime under MIT with bundled third-party notices: [official Node licence](https://github.com/nodejs/node/blob/v26.13.1/LICENSE). It includes OpenSSL (Apache-2.0), SQLite (public domain), V8 (BSD-style), libuv (MIT) and other dependencies; consult the full runtime distribution licence for exact notices. RUNTIME_SBOM.json captures the runtime tested, component versions and executable hash. No first-party unsafe/native code exists. Native dependencies are trusted boundaries, not audited anew by this project.

ESLint and Prettier are pinned development-only tooling. SBOM.json lists every package/version, licence identifier and lockfile integrity. `node tools/sbom.mjs` checks installed metadata against the reviewed licence allowlist and rejects unexpected production packages. The lockfile and registry audit are additional evidence, not proof of a clean supply chain. Install with `--ignore-scripts`.

Development licence texts inspected include MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC and [Blue Oak Model License 1.0.0](https://blueoakcouncil.org/license/1.0.0) (minimatch and @isaacs/nonrecursive-glob-match). The source release contains their locked references rather than redistributing node_modules; installed packages include their respective notices.

ASERT authors are Mark Lundeberg and the specification contributors listed in SOURCES.md. This project uses the published algorithm in independently written BigInt code and independent oracle tests; it does not include source from another cryptocurrency implementation. Cryptographic operations are delegated to maintained general-purpose native libraries.

M14 desktop provisioning: @electron/get5.1.0 and @electron-internal/extract-zip1.0.8 (MIT, including native extractor optional platform bindings) are direct pinned development dependencies. Exact official Electron45.3.3 archives are locked separately with publisher SHA256 and verified before native extraction. Actual Electron/embedded Node versions and all payload hashes are verified. Runtime LICENSE/LICENSES.chromium.html remain bundled. This boundary is not independently audited or rebuilt. See apps/DESKTOP_RUNTIME.md and apps/SBOM.json.
