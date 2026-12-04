# Cairn cutover status

The replacement protocol builds from the repository root. The node, CLI, Windows wallet, Android bridge and iOS bridge share one Rust core. The staging checkout descends from `e70c5768a81be485ff48777e846a71252334fb5b`. Earlier development chains never shared a genesis or wire identity with this protocol.

- Implemented disk-backed archival chain state, atomic indexes and undo records, full replay comparison, verified copy recovery, and paginated wallet activity.
- Connected the desktop package and native bridges to the revised storage, keys, consensus and transport. Android and iOS keep their previous presentation packages. The staged desktop presentation uses the same application name and package, with a replacement Rust entry point.
- Use the [validation report](VALIDATION_REPORT.md) for commands and measured results. The previous prototype reports are historical and qualify only the revisions they describe.
- Existing installations and wallet and node directories have not been changed during staging. New wallet state uses a separate directory. Existing development wallets from the earlier signature scheme are incompatible.
- Release promotion requires qualification of the exact packages. Track outstanding work in the [cutover record](docs/CUTOVER.md).
