#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

[ "$(uname -ms)" = "Darwin arm64" ] || { echo "expected arm64 macOS" >&2; exit 1; }
clang=$(xcrun --find clang)
sdk=$(xcrun --sdk macosx --show-sdk-path)
tools="$(rustc --version)
$(cargo --version)
$("$clang" --version | head -1)
macOS SDK $(xcrun --sdk macosx --show-sdk-version)"
if [ "$tools" != "$(cat scripts/macos-toolchain.txt)" ]; then
    printf 'Release tools differ from scripts/macos-toolchain.txt\n%s\n' "$tools" >&2
    exit 1
fi

export SDKROOT="$sdk" CC="$clang" CXX="$(xcrun --find clang++)"
export CARGO_TARGET_DIR="$PWD/target/package-build"
export CFLAGS="-ffile-prefix-map=$HOME=/builder"
export CXXFLAGS="$CFLAGS"
export RUSTFLAGS="--remap-path-prefix=$HOME=/builder"
cargo build --locked --release
python3 scripts/package-macos.py "$CARGO_TARGET_DIR/release/alunan"
