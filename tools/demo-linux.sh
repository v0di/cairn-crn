#!/bin/sh
set -eu
umask 077

binary=${1:-./cairn-rust}
work=$(mktemp -d "${TMPDIR:-/tmp}/cairn-regtest.XXXXXXXX")
primary="$work/primary"
peer="$work/peer"
miner="$work/miner.wallet"
receiver="$work/receiver.wallet"
restored="$work/restored.wallet"
primary_pid=
peer_pid=

cleanup() {
    for pid in "$peer_pid" "$primary_pid"; do
        if [ -n "$pid" ]; then
            kill "$pid" 2>/dev/null || :
            wait "$pid" 2>/dev/null || :
        fi
    done
    rm -rf -- "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

call() {
    profile=$1
    shift
    "$binary" "$@" --network regtest --dir "$profile"
}

notice() {
    log=$1
    pid=$2
    remaining=100
    until grep -q '"ready":true' "$log"; do
        if [ "$remaining" -eq 0 ] || ! kill -0 "$pid" 2>/dev/null; then
            cat "$log" >&2
            exit 1
        fi
        remaining=$((remaining - 1))
        sleep 0.2
    done
}

"$binary" node start --network regtest --dir "$primary" --bind 127.0.0.1 --port 0 --rpc-port 0 --allow-local >"$work/primary.log" &
primary_pid=$!
notice "$work/primary.log" "$primary_pid"
port=$(sed -n 's/.*"port":\([0-9][0-9]*\).*/\1/p' "$work/primary.log")
test -n "$port"
"$binary" node start --network regtest --dir "$peer" --bind 127.0.0.1 --port 0 --rpc-port 0 --allow-local --peer "127.0.0.1:$port" >"$work/peer.log" &
peer_pid=$!
notice "$work/peer.log" "$peer_pid"

password=$(od -An -v -tx1 -N32 /dev/urandom | tr -d ' \n')
test "${#password}" -eq 64
alice=$(printf '%s\n' "$password" | call "$primary" wallet create --wallet "$miner" --password-stdin)
bob=$(printf '%s\n' "$password" | call "$peer" wallet create --wallet "$receiver" --password-stdin)
alice=$(printf '%s\n' "$alice" | sed -n 's/.*"address":"\([^"]*\)".*/\1/p')
bob=$(printf '%s\n' "$bob" | sed -n 's/.*"address":"\([^"]*\)".*/\1/p')
test -n "$alice"
test -n "$bob"
call "$primary" mine local --address "$alice" --count 4 >/dev/null
printf '%s\n' "$password" | call "$primary" tx transfer --wallet "$miner" --address "$bob" \
    --amount 100000000 --fee 1000 --yes --password-stdin >/dev/null
call "$primary" mine local --address "$alice" >/dev/null

status=$(call "$primary" node status)
tip=$(printf '%s\n' "$status" | sed -n 's/.*"tip":"\([0-9a-f]*\)".*/\1/p')
test "${#tip}" -eq 64
remaining=150
while :; do
    status=$(call "$peer" node status)
    if printf '%s\n' "$status" | grep -q "\"tip\":\"$tip\""; then
        break
    fi
    if [ "$remaining" -eq 0 ]; then
        printf '%s\n' 'Regtest peers did not converge' >&2
        exit 1
    fi
    remaining=$((remaining - 1))
    sleep 0.2
done
call "$peer" wallet backup --wallet "$receiver" --out "$work/backup.wallet" >/dev/null
restore=$(printf '%s\n' "$password" | call "$peer" wallet restore --wallet "$restored" --file "$work/backup.wallet" --password-stdin)
unset password
printf '%s\n' "$restore" | grep -q "\"address\":\"$bob\""
balance=$(call "$peer" wallet balance --wallet "$restored")
printf '%s\n' "$balance" | grep -q '"spendable":"100000000"'
call "$peer" node shutdown >/dev/null
wait "$peer_pid"
peer_pid=
call "$primary" node shutdown >/dev/null
wait "$primary_pid"
primary_pid=
for profile_dir in "$primary" "$peer"; do
    verified=$(call "$profile_dir" chain verify)
    printf '%s\n' "$verified" | grep -q '"verified":true'
done

printf '{"network":"regtest","nodes":2,"tip":"%s","receiverSpendableGrains":"100000000","backupRestored":true,"bothProfilesReplayed":true}\n' "$tip"
