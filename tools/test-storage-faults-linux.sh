#!/bin/sh
set -eu
umask 077

test "$(id -u)" = 65534
binary=$(realpath "$1")
recovery=${2:-recover}
work=$(mktemp -d /tmp/cairn-storage.XXXXXXXX)
cd "$work"

node() {
    "$binary" --network regtest "$@"
}

reject() {
    if node "$@" > result.log 2>&1; then
        printf 'Unexpected success in %s\n' "$1" >&2
        return 1
    fi
    test -s result.log
}

node init source.redb
node verify source.redb > expected
sha256sum source.redb > source.hash

mkdir read-only
chmod 500 read-only
reject init read-only/new.redb
reject "$recovery" source.redb read-only/new.redb
test -z "$(ls -A read-only)"
chmod 400 source.redb
node "$recovery" source.redb from-read-only.redb
node verify from-read-only.redb > actual
cmp expected actual
chmod 600 source.redb

for bytes in 16 4096; do
    head -c "$bytes" source.redb > truncated.redb
    sha256sum truncated.redb > truncated.hash
    reject verify truncated.redb
    reject "$recovery" truncated.redb output.redb
    test ! -e output.redb
    sha256sum -c truncated.hash
done

ln -s source.redb destination.redb
reject "$recovery" source.redb destination.redb
test "$(readlink destination.redb)" = source.redb
ln -s absent.redb dangling.redb
reject "$recovery" source.redb dangling.redb
test "$(readlink dangling.redb)" = absent.redb
test ! -e absent.redb
mkdir target
ln -s target linked-directory
reject "$recovery" source.redb linked-directory/output.redb
test -z "$(ls -A target)"
sha256sum -c source.hash
node verify source.redb > actual
cmp expected actual
printf '%s\n' 'CAIRN_STORAGE_FAULTS=read_only_truncated_and_links_passed'
