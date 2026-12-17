#!/bin/sh
set -eu
umask 077
export LC_ALL=C
lib=$(cd "${1:?expected the OpenSSL build tree}" && pwd -P)
cd "$(dirname "$0")"
grep -Fx 'PLATFORM=darwin64-arm64-cc' "$lib/Makefile"
grep -Fx 'VERSION=3.5.10' "$lib/Makefile"
grep -Fx 'SHLIBS=' "$lib/Makefile"
grep -Fx 'MODULES=' "$lib/Makefile"
header="$lib/include/openssl/configuration.h"
for option in NO_AUTOLOAD_CONFIG NO_DSO NO_SOCK; do
    grep -Fx "#  define OPENSSL_$option" "$header"
done
seed=$(grep '^#  define OPENSSL_RAND_SEED_' "$header")
echo "$seed"
[ "$seed" = '#  define OPENSSL_RAND_SEED_GETRANDOM' ]

work=$(mktemp -d "${TMPDIR:-/tmp}/tls-inspect.XXXXXXXX")
echo "Inspection files in $work"
mkdir "$work/objects"
trap 'rm -rf "$work/cache" "$work/objects"' EXIT
cat > "$work/openssl.pc" <<PC
Name: OpenSSL
Description: Static TLS probe
Version: 3.5.10
Cflags: -I$lib/include
Libs: $lib/libssl.a $lib/libcrypto.a
PC

cc=$(xcrun --find clang)
sdk=$(xcrun --sdk macosx --show-sdk-path)
"$cc" --version
env -i PATH="$PATH" HOME="$work" TMPDIR="$work" GOCACHE="$work/cache" \
    GO111MODULE=off GOPROXY=off GOTOOLCHAIN=local GOENV=off GOMAXPROCS=1 \
    CGO_ENABLED=1 CC="$cc" SDKROOT="$sdk" PKG_CONFIG_LIBDIR="$work" \
    go test -p 1 -c -o "$work/probe" \
    -ldflags="-linkmode=external -tmpdir=$work/objects -extldflags=-Wl,-map,$work/probe.map"

cd "$work"
for archive in libssl.a libcrypto.a; do
    grep -m1 -F "$lib/$archive(" probe.map
done
otool -L probe > dependencies
cat dependencies
if grep -E 'lib(crypto|ssl).*\.dylib' dependencies; then exit 1; fi

nm -AgU objects/[0-9]*.o > symbols
adapter=$(awk '$NF == "_step" {sub(/:$/, "", $1); print $1}' symbols)
nm -guj "$adapter" > adapter.imports

# Exclude references that either archive can satisfy.
nm -AgU "$lib/libssl.a" "$lib/libcrypto.a" > symbols
awk '{print $NF}' symbols | sort -u > definitions
for archive in libssl.a libcrypto.a; do
    nm -Agu "$lib/$archive" > symbols
    awk '{print $NF}' symbols | sort -u > references
    comm -23 references definitions > "$archive.imports"
done
nm -guj "$lib/providers/implementations/rands/seeding/libdefault-lib-rand_unix.o" > seed.imports
strings -a "$lib/libcrypto.a" | awk '/^\/dev\//'
nm -guj probe > probe.imports
for file in *.imports; do
    echo "$file"
    cat "$file"
done
env -i HOME="$work" TMPDIR="$work" "$work/probe" -test.v -test.timeout=30s
