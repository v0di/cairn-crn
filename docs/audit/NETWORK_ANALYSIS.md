# Peer transport and synchronization

## Evidence and changes

The starting release held both connections in all 108 samples during 120.28 seconds of idle loopback operation. It reconnected in 108 ms after the deliberate restart. This run establishes a stable local baseline. The user's intermittent network conditions were not available for reproduction.

In the old implementation each outstanding block aged from the beginning of its batch. A single missing body, or a later body delayed by a paced batch, terminated the whole session even when transport continued to work. The candidate measures progress since the last matched body, releases the bounded reservations after 25 seconds without block progress, and keeps the existing 30-second transport inactivity check. A late response remains attributable to a bounded prior request set and takes the same validation path. Another connected source can claim a released prefix. The stalled peer has a short retry cooldown. `CAIRN_LOG_PEER_ERRORS` emits the resource-neutral `peer-sync-stalled` event and number of outstanding objects.

Same-chain discovery used to request overlapping copies from each source. A 96-block baseline downloaded 74,253 TCP payload bytes from one source and 148,475 from two equivalent sources. The candidate reserves ordered unknown block prefixes by active connection and generation. It uses up to all 16 block IDs already available per locator reply. An intermediate eight-ID window reduced duplicate traffic and still took longer than 10 seconds in some single-peer runs. Its extra inventory exchanges also used more slots in the 10-second frame window. Using the whole reply saves control exchanges while retaining the aggregate frame and byte budgets. Services queue at most 64 object identifiers and one encoded object per connection. The protocol magic, message schema, object validation, body limits, and inbound budgets carry forward.

Disjoint branch prefixes may progress concurrently. Multiple peers serving the same prefix give the node fallback without requesting later blocks ahead of a reserved parent. TCP sockets still use existing bounded frame and write deadlines. The portable fixture models delay and loopback recovery. It does not measure NAT behavior or Internet paths.

## Node status contract

`node status` and the TLS wallet endpoint include a `sync` object. The `phase` values represent local evidence. `waiting-peers` means zero active connections. `checking` means the current tip is being compared. `downloading` means bodies are actually outstanding. `stalled` means a body request ran out of progress while transport remained present. `caught-up` means each current peer returned an empty inventory for a locator anchored on the current tip recently. Clients label that result **Peers checked**. Pruning or a remote peer's limited view can produce an empty inventory, so the label makes no global assertion. `offline` describes local shutdown.

`peers`, `respondingAtTip`, `pendingBlocks`, and `lastProgress` report bounded local observations. Last progress is the Unix time of the latest peer-delivered block that advanced the selected chain. The current protocol offers no independently validated remote height before bodies arrive. Percentage and ETA are omitted. Wallets indicate that balances come from the connected node's local chain during incomplete synchronization.
