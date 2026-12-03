# Repository consolidation

The configured GitHub repository is [v0di/cairn-crn](https://github.com/v0di/cairn-crn). The initial remote default was `main` at `884117c`. The audit source started on `cairn-37m-candidate-2026-12-02` at `f3cbf64` and was clean. A separate local worktree retained `wallet-interface-0.6.0` at `936d09b`.

Remote inspection found `finance-desktop`, `m39-qualification`, `wallet-interface-0.6.0`, `wallet-release-0.3.7`, `wallet-release-0.3.8`, `wallet-release-0.3.9`, `wallet-release-0.4.0`, and `wallet-workspace-0.5.0`. Each remote tip was an ancestor of the initial audit source. The default branch can be advanced by fast-forward. Compare remote heads again immediately before any branch retirement. GitHub CLI was unavailable on this host, so Git's authenticated transport supplied the remote head evidence.

Git metadata, wallet files, diagnostic scratch profiles, and distribution binaries stay outside the tracked source tree. The source update uses a regular fast-forward and preserves historical commits and tags. The run record for the push, fresh checkout and branch verification is distributed separately so the committed report can describe the procedure without embedding its own revision hash.
