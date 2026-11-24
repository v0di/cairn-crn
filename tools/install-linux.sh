#!/bin/sh
set -eu

if [ "$#" -gt 0 ]; then
    if [ "$#" -ne 2 ] || [ "$1" != "--prefix" ]; then
        printf '%s\n' 'Usage: ./install.sh [--prefix /absolute/path]' >&2
        exit 2
    fi
    prefix=$2
else
    prefix=${HOME:?HOME is required}/.local
fi

case "$prefix" in
    /*) ;;
    *) printf '%s\n' 'Choose an absolute installation prefix.' >&2; exit 2 ;;
esac

if [ "$(uname -s)" != Linux ] || [ "$(uname -m)" != x86_64 ]; then
    printf '%s\n' 'This installer requires x86-64 Linux.' >&2
    exit 2
fi

cd -- "$(dirname -- "$0")"
sha256sum -c SHA256SUMS >/dev/null
install -d "$prefix/bin"
temporary=$(mktemp "$prefix/bin/.cairn-rust.XXXXXXXX")
trap 'rm -f -- "$temporary"' EXIT
trap 'exit 1' HUP INT TERM
install -m 755 cairn-rust "$temporary"
mv -fT -- "$temporary" "$prefix/bin/cairn-rust"
printf 'Installed %s\n' "$prefix/bin/cairn-rust"
