# Security

Report suspected issues privately to the project maintainer. Include the affected version, commands, network, observable behaviour and a minimal defensive test where useful. Keep private keys, passwords, wallet backups, invitation codes and authentication tokens private. See the [validation report](VALIDATION_REPORT.md) for the verification scope of each build.

For suspected wallet compromise, preserve the encrypted recovery materials and inspect the selected history using a trusted node. Use a fresh machine and an uncompromised key for any recovery transfer. For suspected consensus or database corruption, preserve the old profile and reconcile using an archival replay in a separate directory before sending payments.

Node administration stays inside the operator process. Wallets and peers authenticate on one listener with independent authorization for each service. See [threat model](THREAT_MODEL.md) and [cutover findings](docs/REVIEW_CUTOVER.md).

Public operation requires qualified builds, reachable bootstrap peers operated by multiple people, independent full nodes and mining participation, and monitoring for divergent tips, unhealthy peer counts, slow sync, excessive storage growth and prolonged outages. Publish release checksums through an authenticated channel. Exercise backup recovery and incident response on Testnet before enabling public Mainnet services.
