# Security policy

Cairn is experimental original software. It has no independent professional audit, established mining security or public deployment. Use isolated test environments and disposable value. The delivered candidate is not a mainnet-readiness certification.

No reporting mailbox or organisation has been deployed. Report issues privately to the operator who supplied your build, with the version, network, minimal reproduction and affected files. Do not disclose private keys, passwords, RPC tokens or unredacted wallet files. No response SLA or bounty is promised. Operators must establish an actual private reporting channel before public operation.

See THREAT_MODEL.md, REVIEW.md and VALIDATION_REPORT.md. Security fixes must preserve old test cases, add regression evidence, update vectors/spec if consensus changes, and use a distinct network identity for incompatible changes. Do not silently change consensus under an existing network.

Private keys exist only in wallet CLI sessions. RPC cannot create, decrypt or sign wallets. RPC token is a 256-bit random secret held in a restricted file and authenticated with constant-time comparison. RPC binds IPv4 loopback, rejects browser Origin headers and has no CORS. Any local process with the user's privileges can steal the token or wallet; these controls do not defend a compromised account.

Native security boundaries: Node/V8/Buffer, OpenSSL Ed25519/SHA256/scrypt/AES-GCM/random, SQLite durability/parsing, libuv sockets/filesystem, Windows ACL utility. There is no first-party native or unsafe code. Dependency reviews cannot prove native code safe; binary runtime provenance and updates matter. The pinned 26.13.1 runtime addresses the November 2026 upstream security release; final tests must use it. JavaScript seed buffers are overwritten on lock, but managed strings, temporary crypto-import buffers, native KeyObjects, OS paging and crash dumps cannot be proven erased. Full-disk encryption, protected account access and disabling dumps are operator responsibilities.

M14 review and launch status: [NETWORK_READINESS.md](NETWORK_READINESS.md), [MAINNET_TESTNET.md](MAINNET_TESTNET.md), [STORAGE_DESIGN.md](STORAGE_DESIGN.md). Format2 migration and security fixes require fresh validated exports/backups before upgrades. Private personal-debug APKs, certificates, pairing/session files, machine evidence and data directories are not public distributions. An internal AI author review is not an independent audit.

M14-13 remediation update: the current patched desktop candidate uses Electron45.3.3/Node24.22.3; historical45.3.2 binaries remain older/unqualified. apps/DESKTOP_RUNTIME.md documents the direct publisher-checksummed archive installation and native dependency boundaries. The separate Node26.13.1 gateway guard remains in force. No general zero-vulnerability or independent-audit claim follows.
