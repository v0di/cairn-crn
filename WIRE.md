# Cairn protocol 1 transports

## Peer wire

The network uses the existing CRN1 framing. A frame begins with four ASCII magic bytes and a four-byte unsigned big-endian JSON payload length. Payload bytes are canonical sorted-key JSON, up to 2,100,000 bytes and depth 8. Integers are restricted to the signed JSON-safe range. Hashes and consensus bytes are lowercase hex. The application validates structure and declaration before interpreting payload fields.

| Message | Required fields besides `t` | Limit and semantics |
| --- | --- | --- |
| `hello` | `version`, `network`, `genesis`, `listen`, `nonce` | Must be first and match the local version, network and genesis. A 16-byte random process nonce detects self-connections. |
| `addr` | `addresses` | Up to 32 IP endpoints. Locally learned endpoints are filtered, grouped and kept in the persistent peer store. |
| `sync` | `locator` | Up to 64 distinct IDs. Reply starts after the first selected-chain match. |
| `inv` | `kind`, `ids` | Kind `b` or `t`. Up to 32 distinct IDs. |
| `get` | `kind`, `ids` | Request locally available objects. Up to 32 IDs. |
| `object` | `kind`, `id`, `data` | Only requested data accepted. Block bytes are up to 1 MiB, transactions up to 32 KiB. |

The service caps 16 active connections including up to eight initiated connections. There are up to four outstanding block requests and 28 transaction requests per peer with separate time budgets. The sliding ten-second ingress and egress windows hold at most 128 frames and 4 MiB. A partial frame is read for at most five seconds and only one is assembled at a time per connection. A fresh locator exchange every three seconds advances history and revisits previously unseen or future blocks. The service retains a bounded list of IP endpoints and per-endpoint outbound retry state.

A requested block that cannot be admitted because of a future timestamp, missing parent, or local capacity defers new block requests to that peer for one sync interval. Successful validated blocks advance the peer cursor. Other peers can continue syncing.

## Local administrative API

Protocol `CRNA` uses the same frame with an independent magic. It accepts exactly one authenticated call per loopback connection. A request contains `version:1`, `network`, `token`, `method`, and `params`. The reply contains either `result` or `error`. The token is 32 bytes of OS randomness and changes on every start. The profile's private descriptor identifies the current address and network. Concurrent administration is capped at eight connections.

Operators have status, peers, shutdown, UTXO and history pages, transaction lookup, signed transaction submission, block template and block submission. With the phone listener enabled, local operators may also issue an invitation and list or revoke devices. The local API never unlocks wallets or accepts passwords or keys.

## Rust phone transport

The optional listener accepts TLS 1.3 and verifies application requests inside the independent `CRNW` framing. Each client verifies the hostname or IP and trusts only the certificate transferred in the invitation from the operator. It uses the normal rustls verifier. The OS trust store is untouched. A fresh server key and certificate are generated whenever the listener starts.

Invitations carry the endpoint, selected network, expiry time, server certificate and an OS-random 128-bit code. They are encoded as `cairn-wallet:1:` followed by base64url JSON. At most one invitation is live. A successful call consumes it. The server's monotonic time governs its five-minute limit. An invitation should be reviewed for the expected hostname and network before pairing.

A successful enrollment issues a different 256-bit token for seven days and a public device identifier. The server stores hashes in memory. A restart invalidates all sessions. The native devices retain their own connection in application-private storage excluded from OS backup. The phone can query selected network status, UTXO and history pages, transaction proof and status, and submit signed transactions. The listener rejects all other methods. Node administration uses a separate secret and loopback listener.

Eight connections and three per address are allowed, with an eight-second absolute transport deadline. Requests are capped at a maximum signed transaction in hex plus 1024 bytes. Each connection accepts one request. History pages contain 50 entries; an opaque cursor must be accompanied by the tip from the previous page to prevent mixing fork histories.
