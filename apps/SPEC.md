# Cairn wallet apps

Deliver a native Electron desktop client and an installable responsive phone PWA, sharing an original polished interface. Keep the existing consensus unchanged. Both clients create/import/export existing-format encrypted wallets, unlock/lock locally, receive/copy/QR addresses, show real balances/history and confirmation changes, and construct/review/sign/broadcast payments with change and fees. No exchange prices or fabricated financial data.

Phone keys stay in a dedicated local worker and encrypted IndexedDB; desktop uses the same worker in a sandboxed isolated renderer. Neither node nor access gateway receives passwords or private keys. Backup .wallet files interoperate with the CLI. Local signed intents reserve outpoints atomically across tabs, survive uncertain broadcasts and can be reconciled/rebroadcast. Auto-lock after five minutes idle or fifteen seconds in background; explicit lock terminates the worker.

Desktop: no Node integration in renderer, context isolation/sandbox, fixed local protocol, sender-validated allowlisted IPC, blocked navigation/windows/permissions, native directory picker for node connection. Package a runnable Windows app; other platforms only where available.

Phone: manifest, real PNG icons, offline static shell, install instructions for iOS/Android, same-origin restricted gateway (read wallet data and submit signed tx only). Admin RPC remains loopback. Gateway binds loopback by default; LAN requires explicit TLS certificate/key. Pair by one-use code from a restricted local file, never URL credentials; bounded authenticated HttpOnly SameSite sessions and same-origin checks. No public hosting or app-store publishing.

Acceptance: desktop 1440px/tablet 768px/phone 390px and320px without horizontal overflow; keyboard/focus/accessibility/reduced motion; working empty, locked, offline, error and pending states. Cross-runtime signatures/encryption compatible with core; real regtest create/mine/send/confirm/restore app flows; security tests for gateway limits/auth and session expiry; screenshots and actual Windows package execution. Physical iOS/Android and macOS testing, signing/notarisation/store distribution must be distinguished from local emulation.

Performance targets before measurement: initial local dashboard under 3 seconds excluding password KDF; encryption/decryption under 3 seconds on this development host; bundled JS plus worker under 600 KiB uncompressed. Record observed environment and results; phone battery, mobile hardware and internet latency require physical testing.
