set -eu
case ${1-} in
    /*) ;;
    *) echo "usage: sh $0 /absolute/path/to/openssl-3.5.10" >&2; exit 1 ;;
esac
if [ "$(uname -sm)" != "Darwin arm64" ]; then
    echo "requires arm64 macOS" >&2
    exit 1
fi
for file in include/openssl/configuration.h libssl.a libcrypto.a; do
    test -s "$1/$file" || { echo "missing $1/$file" >&2; exit 1; }
done

cd "$(dirname "$0")"
work=$(mktemp -d "${TMPDIR:-/tmp}/entropy.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export GO111MODULE=off GOPROXY=off GOTOOLCHAIN=local GOENV=off
export HOME="$work" GOCACHE="$work/cache" TMPDIR="$work"
CC=$(xcrun --find clang)
SDKROOT=$(xcrun --sdk macosx --show-sdk-path)
export CC SDKROOT CGO_ENABLED=1 GOMAXPROCS=1
export CGO_CFLAGS="\"-I$1/include\""
unset CGO_LDFLAGS
go test -p 1 -tags entropy -c -o "$work/probe" \
    -ldflags "-extldflags '\"$1/libssl.a\" \"$1/libcrypto.a\"'"
otool -L "$work/probe" > "$work/links"
cat "$work/links"
if grep -E 'lib(crypto|ssl).*\.dylib' "$work/links"; then
    exit 1
fi
for mode in control initial reseed; do
    ENTROPY_CASE=$mode "$work/probe" -test.v -test.run '^TestEntropy$' -test.timeout=30s
done
