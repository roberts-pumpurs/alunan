#!/bin/sh
set -eu
umask 077
release=openssl-3.5.10
fixture=$(cd "$(dirname "$0")" && pwd)
case "$#:${2-}" in
    1:|2:memory) ;;
    *) echo "usage: $0 PRIVATE_DIR [memory]" >&2; exit 1 ;;
esac
cd "${1:?expected a private build directory}"
export HOME="$PWD" TMPDIR="$PWD" PATH=/usr/bin:/bin:/usr/sbin:/sbin
[ "$(uname -sm)" = "Darwin arm64" ] || { echo "Requires arm64 macOS" >&2; exit 1; }

if [ ! -f "$release.tar.gz" ]; then
    curl -q --proto '=https' -fsSL -o "$release.tar.gz" \
        "https://github.com/openssl/openssl/releases/download/$release/$release.tar.gz"
fi
shasum -a 256 -c "$fixture/$release.tar.gz.sha256"
mkdir "$release"
tar -xzf "$release.tar.gz"
cd "$release"
if [ "${2-}" = memory ]; then
    patch -f -F 0 -p1 < "$fixture/$release-memory.patch"
fi

cc=$(xcrun --find clang)
sdk=$(xcrun --sdk macosx --show-sdk-path)
env -i HOME="$HOME" TMPDIR="$TMPDIR" PATH="$PATH" SDKROOT="$sdk" CC="$cc" \
    perl Configure darwin64-arm64-cc no-shared no-dso no-autoload-config no-sock \
        no-stdio no-posix-io no-ui-console no-thread-pool --with-rand-seed=getrandom
epoch=$(stat -f %m VERSION.dat)
env -i HOME="$HOME" TMPDIR="$TMPDIR" PATH="$PATH" SDKROOT="$sdk" \
    SOURCE_DATE_EPOCH="$epoch" ZERO_AR_DATE=1 make -j2 build_libs > ../build.log 2>&1 || {
    tail -30 ../build.log >&2
    exit 1
}
chmod -R a-w .
shasum -a 256 libssl.a libcrypto.a
pwd
