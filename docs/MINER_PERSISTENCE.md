# Miner persistence

Desktop Miner saves connected nodes and the selected network. Open **Connections** after reopening the app to find the saved nodes for that network. An offline node remains in the list until you remove it. Settings hold up to four connections per network. Each entry retains its endpoint and the exact identity pin established when the user approved it. Reopening Miner does not dial or reapprove nodes. A node presenting a different key still fails authentication and must be reviewed before it is added again. The CLI continues to take explicit `--node` arguments.

## Discovered mining nodes

The miner keeps up to 32 authenticated providers per network after header synchronization. Connections lists these under **Remembered fallbacks**. The worker tries configured nodes first and rotates the remembered list within its 12-attempt budget. A saved provider must still authenticate and serve a valid template for the independently verified tip. Forget removes the local record. New signed advertisements may introduce the provider again. Disabling discovery clears the cache.

## Verified headers

Desktop and CLI Miner keep an authenticated snapshot of the active header branch in their per-user `cairn/miner-v2/<network>` directory. This lives under Local AppData on Windows, or the system's XDG config directory on Linux and other Unix systems. CLI `--state-dir DIR` selects an isolated directory. Each network has its own local key and the authenticated record is bound to its genesis. Keep the directory private to the operating-system account. An actor with read access to the local key and write access to its cache can forge a local record. Treat those permissions as part of the local trust boundary.

On startup, the miner checks the record's authentication and reconstructs ancestry, expected targets, timestamps and cumulative work. Valid cached headers retain their previously checked proof of work. The miner still authenticates the node and verifies the proof of work of newly received headers. It checks the candidate template against the highest-work verified tip before hashing. A valid reorganization replaces the cached branch by block ID at the checkpoint height.

The miner saves initial progress, checkpoints at most once per 30 seconds while working, and attempts a final save on clean stop. Checkpoint writes run on the mining worker. An abrupt exit can lose progress since the last completed write. Cairn uses an atomic replacement so a partial write does not replace the prior checkpoint. A missing cache starts at genesis. An altered, truncated, or wrong-network cache is rejected and rebuilt by normal verification. If another miner holds the same cache lock, a second session can mine after verifying from genesis without writing to that cache. A bad key file also disables cache reuse. Stop Miner and move both the cache and its key out of that network directory to generate a new key and rebuild.

The current snapshot size limit is 64 MiB, shared with the wallet header checkpoint. The number of cached heights is the integer quotient of that limit and the encoded header length, currently 307,838 headers. Above that limit Miner resumes from the saved prefix and checks the remaining heights. The checkpoint stores headers only. Compatibility with existing node databases, wallet files, and the network protocol is preserved. A future change to proof-of-work verification under the same genesis must invalidate cached proofs by bumping its checkpoint domain.

## Validation commands

```powershell
cargo test --release --locked --offline --test clients miner_ -- --nocapture
cargo test --release --locked --offline --all-targets --all-features
cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings
cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --all-targets --all-features
cargo clippy --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --all-targets --all-features -- -D warnings
```

The miner restart regression uses a real local Regtest node and a disposable profile. It checks the first observed height on cold and warm startup, replaces the node's active chain with a higher-work branch, and verifies that the requested template uses the winning parent. It deliberately lets the serving connection expire after checking the new branch, then verifies recovery on a fresh authenticated session. It also exercises cross-network cache rejection, an altered authentication tag, and a truncated record. The connection tests reopen the catalog and desktop app over disposable settings, verify that disconnected endpoints retain their identities, and check duplicate rejection, removal, and failure on a damaged catalog.
