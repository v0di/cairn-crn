# Cairn Wallet — desktop and phone

A shared, original wallet interface with a native Electron desktop app and an installable phone web app (PWA). Real balances, mining rewards, receiving QR codes, payment review, signed transfers, confirmation history, encrypted backups, local locking and recovery. No account, exchange prices or external analytics. The original phone deliverable is a PWA for iPhone/Android. Native Android APK/AAB and iOS Xcode projects are now supplied under mobile/; iOS remains uncompiled on this Windows host. See ../SETUP.md for the guided local desktop-to-Android workflow.

Use Node **26.13.1** from the project root. This workspace includes the pinned runtime; the root README shows how to add it to PowerShell's PATH.

```sh
npm --prefix apps ci --ignore-scripts
node apps/tools/install-desktop-runtime.mjs
node apps/tools/build.mjs
node apps/tools/demo.mjs
```

The last command starts an isolated regtest node and a loopback wallet preview at **http://localhost:39480**. It prints the node directory and the protected pairing file's location, never the code. Stop it with Ctrl+C. It creates no new wallet until you do so in the app. All demo data lives in `var/wallet-app-demo/`.

In a second terminal launch the desktop app connected to that node:

```sh
npm --prefix apps run desktop -- --node-dir ../var/wallet-app-demo/node
```

Because npm runs in `apps`, that example's node path starts with `../`. For a stable path from any working directory, use an absolute `--node-dir`. Alternatively launch the packaged `apps/release/Cairn-Wallet-0.3.1-m16-sync-fix-win32-x64/CairnWallet.exe` and choose **Connect your node**, then select the node's data folder. The desktop connects directly to the authenticated loopback RPC; it doesn't need browser pairing. Its normal encrypted-wallet profile lives in Electron's user-data directory. `--profile PATH` selects a separate profile.

For the web preview, read the protected `var/wallet-app-demo/node/wallet-access/pairing.json` locally and enter its one-time `code` in **Connect your node**. Code expires after 10 minutes, session after 8 hours. Restart the gateway for another one-use code; existing unexpired sessions survive restart. Each browser origin has separate encrypted wallet storage. Changing localhost to an IP, port, or HTTPS creates another storage origin; import the backup there.

## Create, mine, send and recover

1. Create a wallet with a strong password, or import an existing CLI `.wallet` backup. At least 12 password bytes are required. There is no reset or recovery phrase.
2. Use **Backup & recovery / Download**. Keep independent copies of that encrypted file and its password. Browser storage can be cleared or evicted; it is not a backup. Verify recovery before depending on it.
3. Open **Receive**, copy its address or share its QR code. For isolated regtest funds, run from the workspace root, substituting the displayed address:

```sh
node src/cli.mjs mine local --network regtest --dir var/wallet-app-demo/node --address <receiving-address> --count 12
```

Refresh the app. Twelve 50 CRN rewards total 600 CRN; with regtest maturity 3, 500 CRN is spendable for the next block and 100 CRN is immature.

Create a second wallet, copy its receiving address, switch to the funded wallet, then **Send**. Enter e.g. **12.5 CRN**, unlock locally, review the **network, address, amount, actual fee and transaction ID**, then confirm. The default fee is 0.00001 CRN; change below the dust threshold is added to the reviewed fee. The normal minimum payment is 0.00001 CRN. Mine one more block to confirm. Confirmations are probabilistic; they change with the node's selected chain.

If a reply is lost, activity preserves the signed payment and reservations. Open it and **Rebroadcast same transaction**. Never create a replacement merely because a reply didn't arrive. Reservations are atomic across tabs in one profile; they do not coordinate separate devices or CLI wallets. Use one sending device at a time for a shared key. Conflicting spends are still rejected by consensus. Permanently unresolved reservations can be inspected and managed through the CLI's explicit intent/recovery workflow after reconciling the transaction; app intents are local to the app profile and are not copied by the encrypted-key backup. Preserve that profile while resolving an uncertain payment.

Lock from the top bar or Settings. The worker is terminated, auto-locks after five idle minutes, and locks after 15 seconds in background. For restoration on a new device, pair it, choose **Import backup**, select the file and enter its password. History and balances scan from your node. The CLI reads app backups and the apps read CLI backups unchanged. The backup contains the key, not labels, transaction reservations or device settings.

## Install on a phone

A phone needs a trusted **HTTPS** origin on its LAN; loopback HTTP works only on the same computer. Keep the admin RPC bound to loopback. Do not expose this experimental gateway to the public internet.

For a local development certificate, with OpenSSL installed (Windows helper uses Git's OpenSSL):

```sh
node apps/tools/dev-cert.mjs var/wallet-tls
node apps/server.mjs --dir var/wallet-app-demo/node --bind 0.0.0.0 --port 39481 --cert var/wallet-tls/wallet.crt --key var/wallet-tls/wallet.key
```

The helper creates private development TLS material. Generic phone builds require a certificate already trusted by the phone. For local Android Regtest use the guarded app-only exact-host debug workflow in SETUP.md; do not install a phone-wide development CA. Never bypass TLS validation. Keep all private key files outside source and release packages.

Open the printed `https://<LAN-IP>:39481` on the same network, pair using the protected pairing file or the desktop's **Set up phone** view, then create/import a wallet. A local firewall must allow the chosen gateway port; the app does not change firewall rules.

- iPhone/iPad: Safari Share → Add to Home Screen.
- Android: browser menu → Install app / Add to Home Screen.

Both get a standalone icon and responsive interface. The service worker caches only the static app shell, not API replies, secrets or signed transactions. Cached public balances/history live in IndexedDB and are marked offline; sends require a working node. Offline display is not authoritative. A malicious gateway that can replace the app's JavaScript can steal an unlocked browser wallet: run your own gateway, protect its host and updates, and use verified desktop releases where suitable.

## Build, package and test

```sh
node apps/tools/build.mjs
node --test apps/test/*.test.mjs
node apps/node_modules/@playwright/test/cli.js install chromium
npm --prefix apps run test:ui
node apps/tools/bench.mjs
node apps/tools/sbom.mjs
npm --prefix apps audit
node apps/tools/package-desktop.mjs
node apps/tools/verify-package.mjs
node apps/tools/validate.mjs
```

The package-desktop command produces the Windows portable directory and SHA-256 `CHECKSUMS.json`, refuses to overwrite an existing release, and includes the runtime and its notices. No system Node install is required to run the packaged app. It remains unsigned; signing, notarisation and stores require an operator's release process. Source can run Electron on macOS/Linux, but those builds and physical phones were not tested here. See [VALIDATION_REPORT.md](VALIDATION_REPORT.md) and [SECURITY.md](SECURITY.md).

Windows release archives can be rebuilt with normalized timestamps and sorted entries (choose new output files if these exist):

```powershell
./apps/tools/archive.ps1 -InputDirectory apps/release/Cairn-Wallet-0.2.0-win32-x64 -OutputFile apps/release/Cairn-Wallet-0.2.0-win32-x64.zip -Prefix Cairn-Wallet-0.2.0-win32-x64
./apps/tools/archive.ps1 -InputDirectory apps/dist -OutputFile apps/release/Cairn-Phone-0.2.0-web.zip
```

The phone ZIP contains static assets only. Serve them with the supplied gateway; opening index.html as a file cannot provide the secure wallet connection. The source lives in apps/ and the surrounding project; neither binary archive contains test wallets or node credentials.

## Troubleshooting

**No node:** start it first, select the correct data directory, and check `node status` in the CLI. **Wrong network:** connect a matching full node; mainnet/testnet/regtest keys and addresses remain separated. **No spendable balance:** distinguish maturity, unconfirmed and reserved funds. **Pairing fails:** codes are single-use and expire; restart only the gateway for a fresh code. **Offline or expired session:** restart the node/gateway or re-pair; preserve the encrypted backup before changing origins or clearing data. **History limit/rate limit:** the UI scans at most 4096 records/outputs and shows 40 recent transactions; use the CLI for larger wallets. **Wrong password/tampered backup:** authentication fails, no partial key is accepted. **Missing backup/password:** there is no recovery service.

Native Android/iOS store projects are now under [mobile/](mobile/README.md). Version0.3.0 supplies an actual Android APK/AAB and an iOS Xcode project; [mobile/VALIDATION_REPORT.md](mobile/VALIDATION_REPORT.md) records actual execution and remaining release gates. The 0.2.0 desktop/PWA artifacts and historical report remain available.

Appearance: open Settings → Appearance → Color theme and choose System, Light or Dark. The preference is saved locally on each device and does not travel with a wallet backup. System follows the operating-system preference. CRN denominations remain unbroken; mining rewards use a coin-and-spark icon. Hiding balances also hides Send available-balance summaries. Entered payment amounts, fees and the final payment review remain visible for approval.

Current native runtime installation, provenance and platform limits: [DESKTOP_RUNTIME.md](DESKTOP_RUNTIME.md). Do not use the historical npm Electron installer; run the pinned project installer shown above.
