#!/bin/sh
set -eu
umask 077
lib=$(cd "${1:?expected the OpenSSL build tree}" && pwd -P)
if [ "$(uname -sm)" != "Darwin arm64" ]; then
    echo "requires arm64 macOS" >&2
    exit 1
fi
cd "$(dirname "$0")"
pin=$PWD/openssl-3.5.10-darwin64-arm64-cc.sha256
(cd "$lib" && shasum -a 256 -c "$pin")
work=$(mktemp -d "${TMPDIR:-/tmp}/entropy.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
cc=$(xcrun --find clang)
sdk=$(xcrun --sdk macosx --show-sdk-path)
env -i PATH="$PATH" HOME="$work" TMPDIR="$work" GOCACHE="$work/cache" \
    GO111MODULE=off GOPROXY=off GOTOOLCHAIN=local GOENV=off GOMAXPROCS=1 \
    CGO_ENABLED=1 CC="$cc" SDKROOT="$sdk" CGO_CFLAGS="\"-I$lib/include\"" \
    go test -p 1 -tags entropy -c -o "$work/probe" \
    -ldflags "-extldflags '\"$lib/libssl.a\" \"$lib/libcrypto.a\"'"
otool -L "$work/probe" > "$work/links"
cat "$work/links"
if grep -E 'lib(crypto|ssl).*\.dylib' "$work/links"; then
    exit 1
fi
for mode in control initial reseed; do
    env -i HOME="$work" TMPDIR="$work" ENTROPY_CASE=$mode \
        "$work/probe" -test.v -test.run '^TestEntropy$' -test.timeout=30s
done
