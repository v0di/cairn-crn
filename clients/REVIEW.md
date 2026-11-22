# Wallet workspace source review

| Source or boundary | Review focus and disposition |
| --- | --- |
| `src/wallet_client.rs` | Per-network indexes have field, size, count and path checks. Replacements are atomic with an exclusive revision guard. Removing a saved reference leaves the encrypted wallet file available. |
| `src/phone_wallet.rs`, `src/wallet.rs` | Exact amount and fee review, one-time approval, signing after password verification, and interrupted submission recovery. Each retry sends the durable signed bytes for the same ID. |
| `src/store.rs` | History timestamps come from active headers in the same transaction used to read history rows. Existing wallet-envelope and chain-database formats are retained. |
| `mobile/rust/src/lib.rs`, Android and iOS bridge code | JNI and C adapters enforce input bounds, maintain a bounded handle table and map internal errors to stable identifiers. The new clients select the workspace through the original ABI. Existing C pointer ownership is unchanged. |
| Desktop rendering and QR import | Private state is hidden before lock motion. QR input is bounded before image detection. Mac and Linux rendering require their own native checks. |
| Android activity, camera, vault, resources, and packaging | Backup streams use the API 29-compatible bounded reader. Cloud and device-transfer rules exclude wallet storage. The flag protecting activity screenshots also applies to the lock and camera flows. The isolated recovery test uses a temporary application cache path. |
| iOS SwiftUI, camera and Xcode project | Inactive scenes cover private views and background locks the wallet. Camera image import uses bounded input. The source and project metadata have been checked locally. Xcode must compile and run the native validation. |
| Candidate workflow and packaging | Build steps keep source and release payloads separate. Archives enumerate checksums and are scanned for file extensions, credentials, and build paths. Publication credentials and signing keys are outside the project. |

Residual concerns include native screen-reader and motion testing, camera behavior across devices, and the effect of older node responses on the history fields available in the clients. Node status reports what the selected node knows. The client cannot establish global synchronization from a single view. The desktop QR reader supports images and paste. Desktop webcam support is open.
