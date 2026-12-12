# Cairn wire format

The current wire format, role authorization, connection QR format and application frames are specified in [CONNECTION.md](CONNECTION.md). Canonical ledger objects and commitments are specified in [PROTOCOL.md](PROTOCOL.md).

The optional wallet-sync and mining roles, compact filter encoding and signed capability records are specified in [Independent services](docs/INDEPENDENT_SERVICES.md#added-wire-roles).

## Address-based connections

The [address-based connection protocol](docs/IP_CONNECTIONS.md) specifies
ALPN version 2, first-contact status bytes, the genesis commitment, and
the version-1 compatibility path.
