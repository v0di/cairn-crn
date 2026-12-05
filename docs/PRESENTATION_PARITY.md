# Pre-cutover presentation parity

The reference is Cairn revision `e70c576`, the last commit before the protocol cutover. The current node and wallet protocol remains the technical foundation.

## Restored desktop flows

- The Network page uses the old centered 1020-point width, separate connection and saved-node areas, pinned selection, status and type filters, and twelve-card pages.
- The compact **Connect to a local node** dialog offers **Create node** and **Open local profile** as independent actions. Opening checks an existing archive's network through a read-only database handle and saves it without starting it. The creation and start dialog restores the network buttons, name and folder controls, ordinary settings, and separate advanced options.
- Local profiles retain their names, folders and public launch settings between app restarts. A stopped profile can be configured and started from its details. Removing a profile stops its running node first and removes the catalog record only. The archive and encrypted identity remain in the data folder. The current desktop runtime allows one running local node per network.
- The details window puts the node name first and restores network, status, chain height, tip, peer sessions, queued transactions, cumulative work, next-block work, recent peer check, archive size, data folder and wallet connection actions where applicable. Peer sessions count authenticated inbound and outbound peer sessions. A peer check records a completed local comparison and carries no guarantee about global synchronization.
- The wallet chooser opens as a compact centered window with the selected wallet first, aligned actions, a scrollable list, and a separate **Add wallet** step. Receive, Settings, and the payment routes use the corresponding narrower card widths. Authorization shows the total debit before asking for a password.

## Android presentation

The Android client retains the pre-cutover fonts, colors and navigation. Its modal wallet picker has the same Close and Add wallet hierarchy, and wide layouts cap the application content width. Expanded node cards display the network, copyable endpoint and fingerprint, and the height and tip returned by the connected node or the last successful test. The connection form keeps the identity unlock action near the public ID.

The current wallet endpoint reports chain height and tip. Local operator statistics remain available in the desktop local-node view. The protocol's connection identity and fingerprint requirements apply to the restored screens.

## Verification

- The implementation revision is `09945d93ed785442c1c1baeca00b31b1649fa0a9`. The Windows installation and both shortcuts were checked against SHA-256 `61b72f2a838fe21b04b5bcf358642cd7f98e8bd7e1dbe9525e373e5af57192ca`.
- Core strict Clippy and the full release suite passed. The suite ran 32 tests, including loopback Mainnet and Testnet checks, a five-node Regtest synchronization and reorganization, and a wallet backup and payment workflow. The loopback network test binary completed in 54.89 seconds on the final run.
- The Windows package passed the privacy scan. Its final desktop executable rendered a fresh locked Regtest workspace and exited cleanly in 2.08 seconds. The packaged CLI matched the three genesis vectors, mined a Regtest reward, and independently reconciled the archive with a recovered copy.
- The desktop suite passed all 14 tests in 10.77 seconds. The added tests cover the compact Activity viewport, the separate local-node chooser and settings form, read-only profile registration and removal, and refusal to recreate a saved profile's missing archive.
- Native desktop fixtures covered Network, node details, the local picker and creation form, wallet selection, and Activity in both themes. The screenshots use synthetic balances, profiles and endpoints.
- Android Gradle ran `testLiveDebugUnitTest testPreviewDebugUnitTest lintLiveRelease assembleLiveDebug bundleLiveRelease`. Both flavors passed 16 tests. The development APK signature, both native ABIs and their 16 KiB alignment, and the unsigned bundle passed package checks. No Android target was available for on-device inspection or installation.
- Build the desktop with `cargo build --release --locked --manifest-path wallet-ui/desktop/Cargo.toml`. Re-run the desktop tests with `cargo test --locked --all-features --manifest-path wallet-ui/desktop/Cargo.toml`. Re-run the core tests with `cargo test --release --locked --all-targets --all-features -- --test-threads=1`.
