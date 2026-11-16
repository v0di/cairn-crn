# QR scanning and node pairing

The native Android/iOS application offers **Send → Scan QR** for a receiving address and **Connect your node → Scan desktop QR** for enrollment. Camera permission is requested by the native scanner after the user taps a scan button. Manual address/URL/code entry remains available. Desktop displays the pairing QR under **Set up the phone app**; desktop/PWA camera capture is not enabled by this change.

The Android capture screen is original first-party Java using pinned CameraX1.5.1 and ZXing3.5.3. iOS uses Apple's AVFoundation QR metadata API. No scanner-wrapper SDK, ML Kit or Play Services component occurs in the selected runtime dependency graph. First-party code never saves or uploads camera images. Android analyses at most five latest frames per second, with a two-megapixel bound, one decoding thread and no queued image history; temporary luma copies are cleared. Both camera screens stop after two minutes or cancellation/result. Lifecycle/background handling stops capture. Native framework/image-decoder behavior still needs physical QA and independent assessment.

Android's merged manifest requests only CAMERA and INTERNET, plus the app's own signature-protected receiver permission. There is no microphone, location, contacts, network-state or broad file-storage permission. Camera hardware is optional; manual entry works without a camera. iOS explains camera use through NSCameraUsageDescription. The camera native code does not receive wallet passwords, signing keys or node-session tokens.

An initial wrapper experiment bundled ML Kit/Play Services with additional terms/metrics requirements; it was removed before installation. Its build is not a release candidate. Historical checksum records remain labelled as historical/test entries in the SBOM; the selected runtime graph is authoritative.

## Address data

Accept only a canonical, checksummed Cairn receiving address on the selected wallet network, up to256 text characters. Surrounding whitespace is trimmed. Re-encoding the decoded public key must equal the scanned text exactly. A `cairn:` payment URI, URL, embedded amount, HTML, wrong-network address or invalid key/checksum is rejected. Scanning fills the destination field, preserves the amount draft and requires ordinary payment review, local unlocking/signing and confirmation. It never broadcasts a transaction.

## Pairing data version1

The QR is a local enrollment invitation, separate from blockchain consensus. It is fixed-order canonical JSON, not a navigation URL. The following is a committed test vector, not a live credential:

```json
{
  "type": "cairn-pair",
  "version": 1,
  "network": "regtest",
  "endpoint": "https://localhost:39491",
  "code": "abababababababababababababababab",
  "expires": 1800000600000
}
```

Exactly these six fields, in that order, are required. Unknown/duplicate fields, alternative escaping/whitespace, unsupported versions and wrong field types are rejected by strict checks and exact re-encoding equality. Payload is at most1024 printable ASCII characters. Endpoint is at most256 characters and must be a normalized HTTPS root origin without credentials, query, fragment, path or control characters. The one-time enrollment code is its own JSON field and never enters a URL, browser navigation or process argument. Normal platform TLS trust/hostname validation applies; the private local debug build trusts only its public CA for localhost.

The invitation contains the gateway's existing random128-bit one-use code and13-digit Unix-millisecond expiry, never wallet seeds, passwords or administrative/session tokens. Phone parsing rejects expired invitations, expiries more than11 minutes ahead and a different selected wallet network. Gateway time/one-use consumption remains authoritative. Scanning fills visible fields and shows network/endpoint; Pair this phone is a separate explicit action. Expiry is checked again before submitting scanned fields. Manual edits use the existing manually verified pairing path.

Anyone able to view the desktop QR can attempt to consume the invitation during its short lifetime. Treat it as private. Do not publish screenshots containing a live pairing QR. A paired node can provide wallet public data and relay signed transactions; it does not receive wallet keys. A malicious QR can point to a hostile node, so review the displayed gateway. Clock disagreement can cause QR rejection; correct the clocks or refresh the code, without bypassing TLS.

## Use and recovery

When the Android phone is adequately charged, reconnect it with a USB data cable, unlock it and run from the project root:

```powershell
./tools/local-setup/connect-android.ps1
```

The helper verifies known artifact hashes/signing identity and updates with `adb install -r`, preserving app data. It never uninstalls an unknown app or clears a wallet. Build output/private metadata lives under LocalAppData/CairnWallet/LocalSetup/regtest/android. Version0.3.1 is the QR update; old0.3.0 artifacts remain historical. The personalized local debug build has its own measured checksum.

Close/reopen the desktop wallet through **Start Wallet.cmd** to load its updated main process and assets, preserving its profile. Open **Set up the phone app**. Managed local setup automatically prepares gateway-only access and renews used/expired/missing invitations; an externally managed valid HTTPS invitation is preserved. Errors are visible with Retry. `refresh-phone.ps1` remains an optional command-line recovery tool. Phone **Settings → Reconnect → Scan desktop QR**, allow camera use privately, point at the desktop QR, review the displayed network/URL and tap **Pair this phone**. USB forwarding/cable/computer are needed for this localhost setup. In Send, **Scan QR** reads a recipient's receiving QR, followed by normal payment review.

Keep the encrypted `.wallet` backup and password independently. App updates do not replace a recovery backup. No account/store publication or public network operation is performed here.

## Validation scope

Adversarial parser tests cover size, canonical address, selected network, unsupported versions, duplicate/unknown fields, credentials, cleartext URLs, control characters, expiration and clock bounds. Browser/native-adapter contract tests exercise real wallet/TLS behavior with a simulated capture result, verify no automatic enrollment or payment, and cover cancellation/denied permission. The desktop's actual Electron view renders a QR and displays the corresponding one-use code. These are not optical camera tests. The user confirmed optical receiving-address capture on the Galaxy A05s. Three final-version hardware crypto/privacy/TLS tests also passed. Optical pairing on the final canonical JSON format remains pending user verification; iOS compilation and optical testing remain external.
