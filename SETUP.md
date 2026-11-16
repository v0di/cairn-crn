# Cairn local wallet and Android setup

This walkthrough uses Regtest and test CRN on your own computer. The provisional name and ticker have no asserted trademark clearance. No public network, store submission or real-value mining is started.

## 1. Open the desktop wallet

From Desktop, open **Cairn-CRN > tools > local-setup > Start Wallet.cmd**. Or run from the project root:

```powershell
./tools/local-setup/start-wallet.ps1
```

The launcher uses the pinned Node runtime, builds the UI when appropriate, prepares local TLS and opens the persistent desktop profile. It follows the saved desktop node connection. With an existing selected node, the gateway does not own or stop that node; it must already be running. A fresh setup instead manages its separate Regtest node. Startup never creates a user wallet or chooses its password.

Create a wallet in the app, enter your password privately and save its encrypted `.wallet` backup. Store the password separately. Restoration requires the encrypted backup and its password; there is no invented recovery phrase. The configured live profile is under `%LOCALAPPDATA%/CairnWallet/LocalSetup/regtest/desktop-profile`, outside source releases. Keep node data and backups out of release packages.

## 2. Connect the Android app

Requirements: Android10/API29 or newer, a sufficiently charged phone, current WebView, USB data cable, USB debugging authorized privately for this computer and File transfer selected. No password should be sent in chat. After the local build is available, double-click **Connect Phone.cmd** in tools/local-setup to verify the existing app and restore USB forwarding. For build/update or command-line use, run the guarded helpers:

```powershell
./tools/local-setup/build-local-android.ps1
./tools/local-setup/connect-android.ps1
```

The private debug APK and measured build record live under `%LOCALAPPDATA%/CairnWallet/LocalSetup/regtest/android/`. The installer verifies artifact hashes and matching signing identity, updates with `adb install -r` and preserves wallet data. It refuses an unknown differing installation instead of uninstalling it. More than one authorized physical phone requires `-Serial`; no device exits2. Development toolchain installation/build instructions are in [apps/mobile/README.md](apps/mobile/README.md).

The public development CA is embedded only in the personalized debug app and trusted only for exact **localhost**, with normal TLS hostname/chain validation. Ordinary and release builds use system roots. No private TLS key is copied to the phone. [Android per-app/domain trust documentation](https://developer.android.com/privacy-and-security/security-config).

**Do not install a phone-wide Cairn CA.** An earlier walkthrough used that broader development approach. If it is still installed, manually remove only **Cairn Local Development CA** from trusted **User** certificates. Do not clear all credentials or remove system/work certificates. A `.crt` file in Downloads is not itself a trusted installation. The user reported removing this CA during guided setup. [Google certificate removal instructions](https://support.google.com/pixelphone/answer/2844832?hl=en).

## 3. Pair and restore

Close and reopen the desktop wallet through **Start Wallet.cmd** after this source update. Open **Set up the phone app**. The desktop prepares the managed phone gateway and automatically renews a used, expired or missing invitation. If the gateway stopped, it starts only gateway access; the existing full node stays running. Loading and retryable errors appear in the same view.

On Android choose **Settings > Reconnect > Scan desktop QR**, or **Connect your node > Scan desktop QR**. Allow camera access, scan the desktop QR, check **Regtest** and **https://localhost:39491**, then tap **Pair this phone**. Manual URL/code entry remains available. The invitation is single-use and expires after ten minutes; opening desktop phone setup again renews it when needed. Review the endpoint before pairing. Never share a live pairing screenshot/code.

For troubleshooting only, `./tools/local-setup/refresh-phone.ps1` renews an invitation. It restarts only TLS access and preserves the full node and unexpired sessions. Restore USB forwarding after cable reconnection by rerunning `connect-android.ps1`. Keep the cable and computer connected for this localhost setup; it does not provide an Internet connection to the wallet gateway.

Copy your encrypted `.wallet` backup to phone Downloads, choose **Import backup**, and enter its password on the phone. Check the full receiving address and balances against the desktop. Use one sending device at a time for the same wallet: reservations do not coordinate across devices. Keep the independent backup after restoration. A data-preserving app update is not a recovery backup.

## 4. Practice mining and transfers

A fresh chain has no funds. Copy the public `rcrn1` address from **Receive** and mine actual Regtest PoW locally:

```powershell
./tools/local-setup/mine-test-coins.ps1 -Address '<your rcrn1 address>' -Count 12
```

Twelve fresh rewards are600 test CRN, with500 spendable and100 immature. An existing selected chain retains its real test balances; mining is not required to restore a wallet. The helper uses the desktop-selected Regtest node.

In **Send**, enter a second test wallet's receiving address or use **Scan QR**. Enter the amount, review destination/amount/fee, unlock locally and confirm. Scanning does not sign, send or pair automatically. Mine another block to confirm an accepted payment. No on-phone mining, exchange or public mining is included.

## Operations and recovery

- Start/reopen: `./tools/local-setup/start-wallet.ps1`; `-NoApp` starts just managed services.
- Stop: `./tools/local-setup/stop-wallet.ps1` or **Stop Node.cmd**. With an existing selected node this stops gateways only. Close/lock the wallet separately. A setup-owned node is stopped gracefully.
- Health: pinned Node26.13.1 running `tools/local-setup/check.mjs "$env:LOCALAPPDATA/CairnWallet/LocalSetup/regtest"`.
- Private state: `%LOCALAPPDATA%/CairnWallet/LocalSetup/regtest/`; an existing selected chain stays in its original directory.
- Service control is authenticated through private files, bounded512 bytes and serialized per client. A crashed client's `control.client-lock` requires verifying that no controller is running before removing that empty directory. Never remove a live database/chain lock.
- Logs/build evidence: `evidence/setup/` and private setup logs. Do not share wallets, passwords, TLS keys, control/session tokens or private profiles as diagnostics.

## Verification and limits

The user confirmed desktop backup, Android pairing/import, matching receiving address/balance and optical address scanning on the Galaxy A05s/API35. Three final-version device tests verify native worker/privacy/TLS scope. Final canonical QR app17/17, core35/35 and browser/Electron5/5 passed; those UI tests use simulated capture and are distinct from physical optics. Final optical pairing remains a private user check. See [apps/mobile/QR.md](apps/mobile/QR.md) and [validation report](apps/mobile/VALIDATION_REPORT.md).

This is an experimental test wallet. iOS compilation, owner signing/accounts, store declarations, upstream build-tool advisory assessment, independent security assessment and public network operations remain external release gates. No independent audit, store approval or public readiness is claimed.
