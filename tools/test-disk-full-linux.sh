#!/bin/sh
set -eu
umask 077

volume=/cairn-full
binary=$(realpath "${1:-./Linux/cairn}")
recovery=${2:-recover-db}
case "$recovery" in
    recover|recover-db) ;;
    *) exit 2 ;;
esac
test "$(id -u)" = 65534
awk '$2 == "/cairn-full" && $3 == "tmpfs" { found=1 } END { exit !found }' /proc/mounts
work=$(mktemp -d "$volume/cairn.XXXXXXXX")
scratch=$(mktemp -d /tmp/cairn-full.XXXXXXXX)
original="$work/original.redb"

call() {
    "$binary" --network regtest "$@"
}

call init "$original" >/dev/null
sha256sum "$original" > "$scratch/before"
if dd if=/dev/zero of="$work/filler" bs=4096 count=4096 2>"$scratch/space.log"; then
    printf '%s\n' 'Disposable filesystem did not fill' >&2
    exit 1
fi
grep -qi 'No space left on device' "$scratch/space.log"

if call init "$work/interrupted.redb" 2>"$scratch/node.log"; then
    printf '%s\n' 'Node initialization unexpectedly succeeded on a full filesystem' >&2
    exit 1
fi
grep -qi 'No space left on device' "$scratch/node.log"
test ! -e "$work/interrupted.redb"

if call "$recovery" "$original" "$work/recovered.redb" 2>"$scratch/recovery.log"; then
    printf '%s\n' 'Recovery unexpectedly succeeded on a full filesystem' >&2
    exit 1
fi
grep -qi 'No space left on device' "$scratch/recovery.log"
test ! -e "$work/recovered.redb"
sha256sum -c "$scratch/before"

rm -- "$work/filler"
call verify "$original" > "$scratch/original-tip"
call "$recovery" "$original" "$work/recovered.redb" >/dev/null
call verify "$work/recovered.redb" > "$scratch/recovered-tip"
cmp "$scratch/original-tip" "$scratch/recovered-tip"
call init "$work/interrupted.redb" >/dev/null
printf '%s\n' 'CAIRN_DISK_FULL=init_and_recovery_rejected_original_preserved_retry_verified'
