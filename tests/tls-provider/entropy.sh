#!/bin/sh
set -eu
umask 077
if [ "$(uname -sm)" != "Darwin arm64" ]; then
    echo "requires arm64 macOS" >&2
    exit 1
fi
. "$(dirname "$0")/check-archives.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/entropy.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
cc=$(xcrun --find clang)
sdk=$(xcrun --sdk macosx --show-sdk-path)
env -i PATH="$PATH" HOME="$work" TMPDIR="$work" GOCACHE="$work/cache" \
    GO111MODULE=off GOPROXY=off GOTOOLCHAIN=local GOENV=off GOMAXPROCS=1 \
    CGO_ENABLED=1 CC="$cc" SDKROOT="$sdk" CGO_CFLAGS="\"-I$lib/include\"" \
    go test -p 1 -tags entropy -c -o "$work/probe" \
    -ldflags "-extldflags '\"$lib/libssl.a\" \"$lib/libcrypto.a\" $strip'"
otool -L "$work/probe" > "$work/links"
cat "$work/links"
if grep -E 'lib(crypto|ssl).*\.dylib' "$work/links"; then
    exit 1
fi
for mode in control initial reseed; do
    env -i HOME="$work" TMPDIR="$work" ENTROPY_CASE=$mode \
        "$work/probe" -test.v -test.run '^TestEntropy$' -test.timeout=30s
done
