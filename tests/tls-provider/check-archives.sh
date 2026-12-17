case "$#:${2-}" in
    1:) suffix= strip= ;;
    2:memory) suffix=-memory strip=-Wl,-dead_strip ;;
    *) echo "usage: $0 BUILD_TREE [memory]" >&2; exit 2 ;;
esac
lib=$(cd "${1:?expected the OpenSSL build tree}" && pwd -P)
cd "$(dirname "$0")"
pin=$PWD/openssl-3.5.10-darwin64-arm64-cc$suffix.sha256
(cd "$lib" && shasum -a 256 -c "$pin")
