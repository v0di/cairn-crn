#!/bin/sh
# Rust ThreadSanitizer requires a Linux GNU environment for this runner.
set -eu
if [ "$(uname -s)" != Linux ] || [ "$(uname -m)" != x86_64 ]; then
    printf '%s\n' 'Run this suite on x86-64 Linux with glibc.' >&2
    exit 2
fi

cd -- "$(dirname -- "$0")/.."
toolchain=nightly-2026-11-20
target=x86_64-unknown-linux-gnu
# This runner uses nightly. Keep the 4.1.3 AVX-512 backend out of the run.
# https://rustsec.org/advisories/RUSTSEC-2026-0620.html
export RUSTFLAGS='-Zsanitizer=thread --cfg=curve25519_dalek_backend="serial"'
export RUSTDOCFLAGS="$RUSTFLAGS"
export TSAN_OPTIONS="halt_on_error=1"
cargo "+$toolchain" test -Zbuild-std --locked --target "$target" --release -- --test-threads=1
export CAIRN_TEST_BIN="$PWD/target/$target/release/cairn-rust"
cargo "+$toolchain" test -Zbuild-std --locked --target "$target" --release \
    --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures \
    -- --test-threads=1
cargo "+$toolchain" test -Zbuild-std --locked --target "$target" --release \
    --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures \
    operator::tests -- --ignored --test-threads=1
cargo "+$toolchain" test -Zbuild-std --locked --target "$target" --release \
    --manifest-path mobile/rust/Cargo.toml -- --test-threads=1
