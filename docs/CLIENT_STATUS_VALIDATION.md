# Client status and wallet stability

The Miner header distinguishes node connection, header verification, requesting work, and hashing. It shows the verified chain height, the node's reported height when available, and which node is being checked. The reported height is informational. Block candidates still require the locally verified tip and expected difficulty before hashing starts. Brief checks between batches retain the previous mining display.

The Windows and Android wallet headers distinguish wallet scanning from node transport state. The iOS source shows the same wallet sync states alongside the selected network. Wallet sync details show both heights. Public mode shows when it needs another wallet-sync node. A connected wallet with interrupted scanning shows that the scan is paused. A locked wallet continues to show node connectivity. Payment preparation still requires a fully verified and scanned tip.

Windows recorded an access violation in the 0.9.4 Wallet process. The recorded executable timestamp matched the packaged binary. The report did not identify a faulting module or provide a usable call stack. This release removes the wallet-only custom OpenGL framebuffer callback from the unlock dialog and uses the standard dimmed modal. The focused dialog and private-value suppression remain in place. This removes a native rendering path without establishing the cause of the original access violation.

The Windows installer smoke test opens and dismisses the unlock dialog twelve times while resizing the wallet window. A local miner fixture verifies that chain progress and the template request are reported before hashing. Desktop and Android tests cover the synchronization states shown by the headers.
