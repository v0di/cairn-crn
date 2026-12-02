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

When two sessions have the same advertised endpoint and process nonce, both nodes prefer the connection initiated by the lower nonce. A single session can run in either direction. A replaced session can only remove its own registry entry when it exits. The handshake nonce identifies a process for duplicate handling and does not provide authentication. Failed outbound sessions use bounded exponential backoff with jitter. Standalone nodes continue to answer the existing periodic inventory exchange. Recent accepted transactions also use the existing `inv` format for prompt relay, subject to the same egress budget.

## Local administrative API

Protocol `CRNA` uses the same frame with an independent magic. It accepts exactly one authenticated call per loopback connection. A request contains `version:1`, `network`, `token`, `method`, and `params`. The reply contains either `result` or `error`. The token is 32 bytes of OS randomness and changes on every start. The profile's private descriptor identifies the current address and network. Concurrent administration is capped at eight connections.

Operators have status, peers, shutdown, UTXO and history pages, transaction lookup, signed transaction submission, block template and block submission. The authenticated local `phone-info` method returns the advertised wallet address, chain, SHA-256 certificate fingerprint and whether a certificate was configured. The local API never unlocks wallets or accepts passwords or keys.

The optional `wallet-change` method accepts `{"known":null}` or the last revision as 32 lowercase hexadecimal characters. It returns `{"revision":"…"}`. A different or unknown revision returns immediately. An equal revision waits up to four seconds for a selected-chain or mempool change, including an expiry when detected. The revision incorporates a process epoch so a restarted node causes reconciliation. Two waits can hold slots concurrently across both transports. Additional equal-revision requests return `wallet-events-busy`. Clients still obtain balances and history through the ordinary validated query. The revision is a node-wide hint and contains no wallet address or balance. Older nodes reject the optional method and clients retain their scheduled refresh.

## Rust phone transport

The optional listener uses TLS 1.3 with ALPN `cairn-wallet/2` and the independent `CRNW` framing. A request contains exactly `version:2`, `network`, `method`, and `params`. The network value is the exact protocol network identifier. A wrong version or network prevents dispatch.

The client verifies the certificate chain and the connected DNS name or IP against the pinned Mozilla roots bundle, or verifies an operator-supplied SHA-256 fingerprint of the exact leaf DER certificate. Both policies require a valid TLS proof of key possession. Name and CA checks are replaced by explicit certificate identity in fingerprint mode. There is no fallback between policies. Self-signed identities are generated once and held in a private profile file. Operators can also specify a PEM chain and private key.

Clients verify chain status before saving an address. The wallet listener takes no enrollment credentials. Reachable clients can query status, UTXOs, wallet views, wallet revisions, paginated history, fee estimates and transaction lookup, or submit already-signed transactions through the normal mempool. The listener rejects other methods. Admin authentication remains on its separate loopback listener. Version 1 invitation clients must upgrade and add the node by address.

Eight connections and three per address are allowed, with an eight-second absolute transport deadline. Requests are capped at a maximum signed transaction in hex plus 1024 bytes. Each connection accepts one request. History pages contain 50 entries; an opaque cursor must be accompanied by the tip from the previous page to prevent mixing fork histories.
