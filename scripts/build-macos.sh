#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

[ "$(uname -ms)" = "Darwin arm64" ] || { echo "expected arm64 macOS" >&2; exit 1; }

# Nix supplies the build tools. Use the selected Xcode for the SDK and linker.
unset SDKROOT DEVELOPER_DIR
SDKROOT=$(/usr/bin/xcrun --sdk macosx --show-sdk-path)
CC=$(/usr/bin/xcrun --find clang)
CXX=$(/usr/bin/xcrun --find clang++)
AR=$(/usr/bin/xcrun --find ar)
export SDKROOT CC CXX AR CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER="$CC"
tools="$(rustc --version)
$(cargo --version)
$("$CC" --version | head -1)
macOS SDK $(/usr/bin/xcrun --sdk macosx --show-sdk-version)"
if [ "$tools" != "$(sed '/^LLVM version /d' scripts/macos-toolchain.txt)" ]; then
    printf 'Release tools differ from scripts/macos-toolchain.txt\n%s\n' "$tools" >&2
    exit 1
fi

. ./scripts/llvm-tools.sh

export CARGO_TARGET_DIR="$PWD/target/package-build"
export CFLAGS="-ffile-prefix-map=$HOME=/builder"
export CXXFLAGS="$CFLAGS"
export RUSTFLAGS="--remap-path-prefix=$HOME=/builder"
cargo build --locked --release --features mlir-only
python3 scripts/package-macos.py "$CARGO_TARGET_DIR/release/alunan"
