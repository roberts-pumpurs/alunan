set -eu
cd "$(dirname "$0")"
work=$(mktemp -d "$PWD/.native.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export GO111MODULE=off GOPROXY=off GOTOOLCHAIN=local GOENV=off
export HOME="$work" GOCACHE="$work/cache" TMPDIR="$work"
go version
pkg-config --modversion openssl
go test -c -o "$work/probe"
case $(uname -s) in
    Darwin) otool -L "$work/probe" ;;
    Linux) ldd "$work/probe" ;;
esac
"$work/probe" -test.v -test.timeout=30s
