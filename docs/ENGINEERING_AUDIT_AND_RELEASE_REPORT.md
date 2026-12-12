# Cairn engineering audit and release report

## Source and preservation

The baseline is Desktop `main` at `3df7a353646c96d7091e2d4b95fd64f98ea5fa94` plus 36 existing working-tree changes. The audit captured hashes for 402 files in a separate source copy. Those hashes cover the existing address-only connection work. Build evidence and disposable profiles are kept outside the source copy and release payloads.

The test host is Windows x86-64 build 26300 with eight logical processors. The repository pins Rust 1.100.0. The existing distribution includes Windows desktop executables, Windows and Linux CLI packages, an Android development APK and unsigned AAB, and a source archive. These are baseline artifacts associated with earlier evidence. This report will identify the exact candidate artifacts and verification results separately.

## Initial observations

| Check | Observed result | Evidence |
| --- | --- | --- |
| BASE-01 | Source and working copy verified | `baseline-source.json`, `git status --porcelain --untracked-files=all`, and `git diff --check` |
| BASE-02 | Obsolete network verification command reproduced | `tools/verify-networks.ps1 -Exe` with a current `cairn.exe` exited before startup. The recorded error is `unknown command or incorrect arguments`. See `baseline-verify-networks.log`. |
| CORE-01 and CORE-03 | Independent genesis generation passed on all networks | `tools/reference-genesis.ps1` with the Argon2 C reference executable reproduced the committed header bytes, challenge, salt, proof and ID on Mainnet, Testnet, and Regtest. See `independent-genesis.json`. |
| BASE-03 | 45 optimized Rust baseline tests passed after a fresh Cargo build | `cargo test --locked --offline --release --all-targets --all-features` with `RUST_TEST_THREADS=1`, in `baseline-core-isolated.log`. An earlier executable rerun under concurrent builds passed 43 and failed two node-start deadlines. The successful build ran all four network tests in 78.56 seconds. |
| BASE-03 | 34 Windows desktop baseline tests passed | The test executables came from the previous matching build. The run verified 94 source and input hashes first. One optional rendering measurement was ignored. See `baseline-desktop-reused-binaries.log`. |
| CORE-02 through CORE-05, STORE-01 and STORE-03 | 24 focused candidate tests passed | `cargo test --locked --offline --release --test conformance --test chain --test parsers --test kem -- --nocapture`. Evidence in `candidate-consensus.log` includes six independent ASERT fixtures, issuance rounding, future-block reconsideration, equal-work forks, and recovery checks. |
| NET-01 and NET-04 | Repaired script reached the loopback suite, which had a timeout | The script initialized and verified the three archives before running the suite. Two network tests passed. The five-node test timed out during a block submission. See `network-profile-smoke/network-integration.log`. The suite deadline is unchanged. |
| SECURITY-04 and SECURITY-05 | The privacy regressions passed | The former scanner accepted a synthetic `.cpw` file. The current `tools/test-privacy.ps1` passed six fixtures covering allowed and rejected content. A separate scan of 50 existing distribution files examined 2,050 entries and found zero matches. The ZIP-family scanner does not expand tarballs. |

The Windows runner initially blocked Git's helper. The isolated clone succeeded with regular file permissions. Cargo attempts using the previous cache waited on its package lock. Follow-up runs use a separate cache lock directory and the existing offline dependency registry. Baseline execution also validates the prior executables against SHA-256 hashes for the matching native source inputs.

## Confirmed fixes

- Archive recovery now rejects an existing destination before opening the source or starting replay. The final non-overwriting publication still handles races. The old command returned a missing-source error when given an occupied destination and a missing source. The regression verifies the explicit destination error and preservation of the file. Another check exercises a live writer, successful replay after close, and preservation of the source archive.
- `verify-networks.ps1` now uses the current CLI and compares genesis work and foreign-network rejection against known results. It runs the current loopback integration test binary and reports a failure when that suite fails.
- The release privacy check rejects Cairn wallet and identity file types and recognizes the corresponding envelope headers even after renaming. It also inspects ZIP-family entries within explicit depth and size limits. Synthetic tests cover compressed machine paths and unsafe archive member names.
- All three Cargo manifests and lockfiles now pin `serde_json` 1.0.157. An OSV scan on 2026-12-12 matched 471 distinct locked package versions against the advisory database. The initial scan matched three advisories against 1.0.149. The rescan at 17:33 UTC returned no matches for `serde_json`. The only remaining matches were maintenance notices for `zvariant`, `zbus_names`, and `zvariant_derive` in the desktop lockfile. Evidence includes `osv-rust-locks.json`, `osv-rust-locks-patched.json`, and `update-serde-json-online.log`. The advisory matches establish affected dependency versions. Cairn-specific exploitability was not established. [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html) · [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) · [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html)

## Staged distribution and privacy checks

- A local Git query verified that the private repository's default reference points to `main` and that its head matched the baseline revision at the time of the check. This establishes branch identity. Hosted Actions results, release assets and settings require separate evidence.
- The reachable-history pattern scan examined 1,885 blobs, comprising 36,792,409 bytes, and returned zero pattern candidates. It counted nine distinct author email identities without listing them. Review of author metadata requires a separate workflow. There has been no history rewrite.
- `tools/package-windows-installer.ps1` builds a per-user Windows x64 setup package from seven validated PE payloads. A test-only fixture compiled with NSIS 3.13. The final setup package requires its own artifact, install and signing evidence.
- `tools/check-wallet-release.ps1` matched version 0.9.0 and internal build 42. The iOS privacy and app property lists passed XML property-list parsing. `tools/package-ios-source.ps1` staged a 58-file source archive with SHA-256 `f0210d17a7445ac368f2e32297c77f83cb5d2d284d42939e1a870e909467bf5b`. This is source-only evidence.

The audit remains in progress. This record only credits observed outcomes. Remaining test and release results will be added as the relevant stage completes.
