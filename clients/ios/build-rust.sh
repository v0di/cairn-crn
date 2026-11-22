#!/bin/sh
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
root="$(cd "$SRCROOT/.." && pwd)"
project="$(cd "$root/.." && pwd)"
export CARGO_TARGET_DIR="$DERIVED_FILE_DIR/cargo"
mkdir -p "$CARGO_TARGET_DIR"
flag="$(printf '\037')"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$project=/cairn"
if [ -n "${CARGO_HOME:-}" ]; then
    CARGO_ENCODED_RUSTFLAGS="$CARGO_ENCODED_RUSTFLAGS${flag}--remap-path-prefix=$CARGO_HOME=/cargo"
else
    CARGO_ENCODED_RUSTFLAGS="$CARGO_ENCODED_RUSTFLAGS${flag}--remap-path-prefix=$HOME/.cargo=/cargo"
fi
unset output
for arch in $ARCHS; do
    case "$PLATFORM_NAME:$arch" in
        iphoneos:arm64) target=aarch64-apple-ios ;;
        iphonesimulator:arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator:x86_64) target=x86_64-apple-ios ;;
        *) printf '%s\n' "Unsupported target $PLATFORM_NAME:$arch" >&2; exit 1 ;;
    esac
    cargo +1.100.0 build --locked --offline --release --target "$target" --manifest-path "$project/mobile/rust/Cargo.toml"
    lib="$CARGO_TARGET_DIR/$target/release/libcairn_mobile.a"
    if [ -z "${output:-}" ]; then
        cp "$lib" "$DERIVED_FILE_DIR/libcairn_mobile.a"
        output=yes
    else
        xcrun lipo -create "$DERIVED_FILE_DIR/libcairn_mobile.a" "$lib" -output "$DERIVED_FILE_DIR/libcairn_mobile.merge.a"
        mv "$DERIVED_FILE_DIR/libcairn_mobile.merge.a" "$DERIVED_FILE_DIR/libcairn_mobile.a"
    fi
done
test -s "$DERIVED_FILE_DIR/libcairn_mobile.a"
