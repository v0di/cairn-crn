# Desktop presentation restoration

The appearance reference is the desktop client at `e70c5768`, immediately before the protocol cutover. The restored desktop uses that client's Inter fonts, Phosphor glyphs, palette, card and button styling, sidebar sizing, and native OpenGL lock backdrop. The Overview again groups balance, payments, connection and activity using the original responsive columns. The payment flow has distinct entry, review and authorization steps. Wallet management, connection details and transaction details use centered dialogs. The compact sidebar and bottom status overlays preserve space without moving the page.

Desktop wallet and node actions go through the current Rust workspace. Password submission clears the text control and its undo state. Locking clears balances, activity, receive addresses and payment drafts before drawing the blurred background. Conditional refreshes run off the UI thread and retain a scoped balance while an endpoint is unavailable. The client distinguishes that cached balance from a current one. Managing the wallet directory on a different chain does not switch the active wallet or node.

The Android and iOS presentation packages carried forward through the cutover. Their common layouts and themes are separate from the desktop restoration. Their connection forms retain the new identity authorization fields. The desktop uses the current CPU miner and archival node. The retired GPU worker, remote sync diagnostics and saved local profile management from the old implementation do not carry forward automatically. Connection states and mining rates come from the current runtime.

## Verify

```powershell
cargo fmt --all --manifest-path wallet-ui/desktop/Cargo.toml --check
cargo clippy --locked --manifest-path wallet-ui/desktop/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --locked --release --manifest-path wallet-ui/desktop/Cargo.toml --all-features
```

The development-only fixture feature can capture the native desktop render with synthetic data. Give it a new absolute PNG path.

```powershell
cargo run --locked --release --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures -- --fixture overview light 1440 900 "$PWD/overview-light.png"
```

The desktop layout tests exercise both themes at 420 and 1440 points, icon rasterization at four display densities, hover fills, focus modal rendering, wallet data clearing and saved selection under filters. They evaluate the restored application components directly. Physical-device interaction and a side-by-side visual comparison require rendered evidence of the old and restored applications.

On Windows x64 with Rust 1.100.0, strict lint passed and all eight desktop tests passed with the fixture feature enabled. The native fixture review led to restoring the original activity column grid, compact dates, grouped CRN values and full-width unlock action. The shared core client integration test also passed. It exercises authorized connections, local mining, an exact fee-inclusive payment and pending balance refresh.
