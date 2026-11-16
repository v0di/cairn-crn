# Primary sources and dependencies

Consulted 2026-11-14 before choosing wallet-sensitive dependencies and runtime configuration:

- [Electron security guidance](https://www.electronjs.org/docs/latest/tutorial/security): sandbox, isolation, no Node in renderer, narrow IPC, navigation/permission restrictions. [ES module lifecycle](https://www.electronjs.org/docs/latest/tutorial/esm) and [app readiness](https://www.electronjs.org/docs/latest/api/app/). Electron **45.3.2**, pinned official distribution, includes third-party native runtime notices. It is not a blockchain framework.
- [Noble curves official repository](https://github.com/paulmillr/noble-curves): Ed25519 APIs, strict point handling, audit and timing limitations. **2.4.0**, MIT.
- [Noble hashes official repository](https://github.com/paulmillr/noble-hashes): SHA-256/scrypt APIs, memory parameters, audits and JavaScript limitations. **2.4.0**, MIT. An upstream library audit does not audit this app.
- [RFC8032](https://www.rfc-editor.org/rfc/rfc8032): Ed25519 deterministic signing vector; unchanged core/OpenSSL signatures are the independent interoperability oracle.
- [MDN WebCrypto AES-GCM](https://developer.mozilla.org/en-US/docs/Web/API/AesGcmParams) and [Web Cryptography specification](https://www.w3.org/TR/WebCryptoAPI/): authenticated metadata, fresh nonce and native authenticated encryption. Existing Cairn CLI format remains unchanged.
- [PWA installation guidance](https://web.dev/learn/pwa/installation): installed standalone experience and platform installation differences. Physical device support varies by browser/OS; no store acceptance claimed.
- [`node-qrcode` official source](https://github.com/soldair/node-qrcode): QR encoding, **1.5.4**, MIT.
- [Manrope font](https://github.com/sharanda/manrope): locally bundled variable font, **@fontsource-variable/manrope 5.3.0**, OFL-1.1. Notices included with the built app.
- esbuild **0.28.2**, MIT; Playwright **1.65.1**, Apache-2.0; build/test tools only. Electron's runtime is distributed with its own native library license bundle.

`apps/package-lock.json` pins npm versions/integrities including optional platform packages. `apps/SBOM.json` enumerates them and licences. `npm --prefix apps audit --json` checked the current advisory service: zero reported vulnerabilities at execution, with all levels included. This cannot detect undisclosed issues or replace native/runtime review. Root cryptocurrency dependencies and runtime disclosures remain in the root SBOM/security documentation.
