# Cairn client state and release

Wallet and connection identities are separate. A wallet starts locked. Network selection, payment review, and private wallet reads are scoped to the live session. A failed connection candidate leaves the working selection available. A review authorizes one exact transaction, and an uncertain submission can be checked by its transaction ID.

The node, CLI, desktop and native bridges use the current archive and wallet formats described in [PROTOCOL.md](../PROTOCOL.md) and [CONNECTION.md](../CONNECTION.md). Use an encrypted `.cpw` backup and its password for restoration. Consult [VALIDATION_REPORT.md](../VALIDATION_REPORT.md) for platform-specific test results.
