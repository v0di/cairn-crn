# Original Cairn client restoration

## Source

The source of record is `e70c5768a81be485ff48777e846a71252334fb5b`. It is the parent of the protocol cutover, `dec38a8`. The working baseline for this change was `12fa990`. The historical reference was exported to a separate verification directory. Production packaging points to the restored native Rust client and the existing Android application.

## Source inventory

| Source | Treatment |
| --- | --- |
| Desktop `backdrop.rs`, `node_view.rs`, `statement.rs`, branding and font assets | Reused directly. These implement the OpenGL lock backdrop, node sorting and filters, the balance statement, and bundled branding. |
| Desktop `main.rs` | Restored the actual native application, its dashboard and Activity layouts, navigation, balance masking, original fixtures, and centered authentication. Adapted the workspace startup, profile root, local smoke command, and asynchronous refresh to the current core. |
| Desktop `style.rs` | Restored the original palette, spacing, icons, surfaces, controls, modal framing and responsive primitives. Removed the unused graphics-card glyph entry. Adjusted the headless tests to consume texture deltas without changing widget styling. |
| Desktop `dialogs.rs` | Restored the original chooser, wallet dialogs, and centered connection windows. The node form now accepts the current required fingerprint and connection identity. The QR dialog encodes the current connection invitation directly. |
| Desktop `routes.rs` | Restored the original wallet rows, node cards and details, payment review, Receive, and Settings. Updated trust labels, listener information, persistence calls, and authorization for retrying an uncertain transaction. |
| Desktop `operator.rs` | Reused the original launch and stop dialog, Mining settings, session panel, and header treatment. Uses the embedded operator and current CPU worker, listener and admission settings. Removed the old launcher, GPU controls, and settings for the previous miner. |
| Desktop `qr.rs` | Retained the original encoder and texture rendering. Updated its Rust result type to the current core. |
| Desktop `model.rs` | Retained the original view-formatting helpers. Replaced the earlier service implementation with a bounded worker around the current `Workspace` and `RunningNode` APIs. Profiles, wallet scope and trust validation are handled by those APIs. |
| Desktop `local_profiles.rs` and `preferences.rs` | Kept current-format profile and settings persistence. The adapter supplies the original card and detail fields from current local status. Existing archives are opened through the current format check. |
| Android `SavedNodeCard.java` | Restored the actual original component file, including its collapsed layout, selected state, details, copy control, and disclosure interactions. |
| Android `Controls.java` | Restored the original network card composition and test-result bindings. Retained mandatory connection identity and fingerprint controls, QR reuse, and in-place payment result updates. |
| Android `WalletActivity.java` | Restored the original wallet chooser, screen width behavior, and node-test UI contract. Retained the current native bridge, authorization, QR inspection, and conditional refresh. |
| Android `Ink.java`, `QrReader.java`, `WalletDialog.java`, original Android assets | Already match the pre-cutover visual sources. |
| Android `WalletPane.java` and `ActivityPagination.java` | Continue to use the pre-cutover source with the existing keyboard-inset and activity scroll-anchor fixes. |
| iOS `clients/ios` | Existing source is based on the original Swift client. The cutover adaptations for identity, refresh and payment authorization remain in place. The old Notifications screen depended on commands absent from the current workspace API. |

The active desktop source tree no longer contains the replacement `app.rs`, `screens.rs`, `fixture.rs`, or `presentation.rs`. The desktop manifest builds `src/main.rs`. Existing wallet envelopes, node profiles, and databases remain under the current format and data root.

## Compatibility boundaries

The protocol implementation, consensus parameters, wallet encryption, node transport and authentication libraries remain those of the current core. Wallet connection invitations contain current endpoints and public identity fingerprints. Wallet and node identity passwords go to the current verification APIs. Local node cards use the database archive's current network, and selecting a saved archive does not launch it automatically.

The old client could show some telemetry and configuration for services that had different interfaces, including separate listeners, transfer counters, and miner-specific batch controls. Where the current core does not report a value, the interface retains its unavailable state. Mining options use the current worker count and memory budget. No new sync or transfer metrics are inferred.

## Validation evidence

The initial desktop test run found seven inherited headless assertions stopping at eframe's unapplied texture-delta guard. The test harness now consumes those deltas explicitly. The real renderer still handles its textures through the native viewport. The second run passed those seven checks. It exposed two wallet fixtures competing for the current KDF's single slot, so the fixtures now serialize their independent calls. Production KDF admission is unchanged.

The verification matrix includes the original layout tests, a current-format wallet backup and restore round trip, a local profile and invitation integration test, the current core test suite, Android Live and Preview checks, and a native fixture comparison where the environment supports it. Screenshots and release artifacts use disposable profiles and synthetic data.

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` and `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml --check` | Passed. |
| `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --all-targets --features visual-fixtures --target x86_64-pc-windows-gnu --locked --offline -- -D warnings` | Passed. |
| `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures --locked --offline -- --test-threads=1` | 22 passed after the final layout fixes. Wallet backup and recovery, a pinned current-format invitation, graceful local node stop and the restored layout assertions passed. The measurement test was run separately. |
| `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures --locked --offline activity_render_measurement -- --ignored --nocapture` | Passed. On Windows x64 with an Intel Core i5-8265U, the headless debug test painted 104 shapes at each of 50, 100 and 1,000 entries. Observed p95 was 7.007, 11.182 and 9.716 ms respectively, over 100 measured frames per case. This measures the Activity layout and paint list, excluding GPU presentation and input-device latency. |
| `tools/smoke-desktop.ps1 -Executable <release.exe> -NewProfile <unused-directory>` | The first restored non-fixture executable rendered the disposable Regtest workspace and exited cleanly in 3.99 seconds. The final package smoke is recorded below. |
| `gradlew.bat --offline --no-daemon --max-workers=1 assembleLiveDebug bundleLiveRelease lintLiveRelease testLiveDebugUnitTest testPreviewDebugUnitTest` | Passed. 16 tests per variant. A prior parallel Gradle run failed during its local test worker handshake. The successful rerun used the same app sources. |
| `tools/verify-android.ps1 -Ndk <ndk> -Directory <staging> -BundleTool <bundletool.jar> -Evidence <file>` | Passed APK signature, archive hygiene, ARM64 and x86-64 native payload, and 16 KiB alignment checks. Bundletool validated the unsigned AAB. |

The first full core run hit a Windows connection abort after the competing branch was mined and synchronized. This phase can exceed the existing 30-second authenticated session idle budget. The network fixture explicitly opens new authenticated sessions on either side of that phase. `cargo test --test network --locked --offline -- --test-threads=1` passed all three cases, including the five-node relay and shorter greater-work fork. Production transport and the chain and balance assertions are unchanged.

The historical fixture executable was built from the exact exported commit. Its comparison screenshots are outside the repository. Each fixture uses matching dimensions and scale, excluding the operating system's title bar. Wallet setup, lock, payment and node dialogs contain synthetic data.

The first comparison captured 18 states at 1228×865 and 420×820 in both themes, with 39 of 72 pairs pixel-identical. Inspection found that the original compact header could paint a long title under the wallet control. The final header measures the remaining gap and clips the title to it. Inspection also found that the new identity form skipped drawing its action until a password was entered. The action is now always visible and becomes enabled when entered. The database and cryptographic interfaces were untouched by these corrections.

iOS source packaging was verified for 45 files with zero privacy-scanner findings. No Xcode or iOS runtime was available. ADB detected no physical Android device, and the software emulator could not reach a usable ADB state, so device layout, camera and physical installation remain unverified.

### Final desktop candidate

Source revision `0591afc3aaabb0d3c5fdb5c0232ad79fb5d06d49`. The final visual comparison has all 72 pairs, with no dimension mismatches or missing outputs. Eighteen pairs are pixel-identical. The compact header adjustment changes the 420-point captures. Current addresses, node listener settings, identity authentication and CPU settings account for the largest remaining differences. The capture matrix covers fixture stills. It does not measure motion or cover every native picker and operating-system dialog.

The exact non-fixture Windows binary rendered and exited cleanly in 3.53 seconds. SHA-256 `a69e7ad34dc41af0c11d16cc32a9721a48c749684696e16563917f77fe4dc387`. The original CLI smoke covered the earlier core binary. The CLI actually bundled in the restoration package was smoke-tested separately during the peer setting update. That build checked all three genesis blocks, mined one disposable Regtest block, independently replayed and recovered the chain, and confirmed 5,000,000,000 immature grains.

The debug core reruns exposed a second idle-session gap before the initial balance check and a separate timeout waiting for the shorter chain to converge while other workloads were active. The fixture now renews its sessions at each mining and synchronization boundary. The debug evidence includes both passing and failing five-node runs. Release-profile test evidence is recorded separately.

The optimized five-node suite passed all three tests in 63.13 seconds, including authenticated sync, transaction relay, the shorter greater-work fork, seed shutdown and recovery. The earlier debug convergence timeout remains recorded. No timeout or protocol limit was relaxed.

`cargo test --release --workspace --locked --offline -- --test-threads=1` passed all 32 core tests on Windows x64. This includes the five-node suite, canonical encoding and signature vectors, chain replay and recovery, shared wallet payments, authenticated transport, and signed release metadata policy.

The Windows installer verified all package checksums and installed the candidate in a separate verification directory. The Desktop and Start menu shortcuts now resolve to the matching executable. It passed the disposable launch smoke in 1.26 seconds. The release ZIP and its checksum are in the Desktop project's `dist` folder.

### Desktop node setup default

The Create a node dialog enables authenticated public peers on Mainnet, Testnet and Regtest. The checkbox is in Advanced settings, which starts collapsed. Saved profiles retain their peer admission setting when reopened. The default listen address remains loopback, and wallet admission follows the separately authorized wallet identities. The desktop regression tests check both the launch setting and the checkbox's visibility in the two dialog states.

Formatting and strict Clippy passed. The desktop suite passed 24 tests, including both peer setting regressions. The separate manual rendering benchmark was left out of this targeted run.

The Windows build from `20fb632` installed successfully. Both shortcuts point to the verified executable, which rendered a disposable Regtest workspace and shut down cleanly. The collapsed Create a node dialog was captured with synthetic data.
