#!/bin/sh
set -eu
umask 077

# Run as an unprivileged user against the disposable VM mount.
volume=/cairn-full
binary=$(realpath "${1:-./cairn-rust}")
test "$(id -u)" = 65534
awk '$2 == "/cairn-full" && $3 == "tmpfs" { found=1 } END { exit !found }' /proc/mounts
work=$(mktemp -d "$volume/cairn.XXXXXXXX")
scratch=$(mktemp -d /tmp/cairn-full.XXXXXXXX)
profile="$work/node"
wallet="$scratch/original.wallet"
backup="$work/original.wallet"

call() {
    "$binary" "$@" --network regtest --dir "$profile"
}

password=$(od -An -v -tx1 -N32 /dev/urandom | tr -d ' \n')
test "${#password}" -eq 64
origin=$(printf '%s\n' "$password" | call wallet create --wallet "$wallet" --password-stdin)
call wallet backup --wallet "$wallet" --out "$backup" >/dev/null
call node init >/dev/null
sha256sum "$backup" "$profile/chain.redb" > "$scratch/before"

if dd if=/dev/zero of="$work/filler" bs=4096 count=4096 2>"$scratch/space.log"; then
    printf '%s\n' 'Disposable filesystem did not fill' >&2
    exit 1
fi
grep -qi 'No space left on device' "$scratch/space.log"
if call wallet backup --wallet "$wallet" --out "$work/interrupted.wallet" 2>"$scratch/wallet.log"; then
    printf '%s\n' 'Wallet backup unexpectedly succeeded on a full filesystem' >&2
    exit 1
fi
grep -qi 'No space left on device' "$scratch/wallet.log"
test ! -e "$work/interrupted.wallet"
if "$binary" node init --network regtest --dir "$work/faulted-node" 2>"$scratch/node.log"; then
    printf '%s\n' 'Node initialization unexpectedly succeeded on a full filesystem' >&2
    exit 1
fi
grep -qi 'No space left on device' "$scratch/node.log"
sha256sum -c "$scratch/before"

rm -- "$work/filler"
call chain verify | grep -q '"verified":true'
"$binary" node init --network regtest --dir "$work/retry-node" >/dev/null
call wallet backup --wallet "$wallet" --out "$work/retried.wallet" >/dev/null
restored=$(printf '%s\n' "$password" | call wallet restore --wallet "$scratch/restored.wallet" \
    --file "$work/retried.wallet" --password-stdin)
test "$origin" = "$restored"
printf '%s\n' 'CAIRN_DISK_FULL=backup_and_init_rejected_originals_preserved_recovery_verified'
