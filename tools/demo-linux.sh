#!/bin/sh
set -eu
cd -- "$(dirname -- "$0")/.."
exec cargo test --locked --release --test network -- \
    --exact five_nodes_sync_mine_relay_and_reorganize_over_authenticated_transport --nocapture
