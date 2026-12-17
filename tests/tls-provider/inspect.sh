#!/bin/sh
set -eu
umask 077
export LC_ALL=C
. "$(dirname "$0")/check-archives.sh"
memory_imports=$PWD/memory-client.allowed-imports
grep -Fx 'PLATFORM=darwin64-arm64-cc' "$lib/Makefile"
grep -Fx 'VERSION=3.5.10' "$lib/Makefile"
grep -Fx 'SHLIBS=' "$lib/Makefile"
grep -Fx 'MODULES=' "$lib/Makefile"
header="$lib/include/openssl/configuration.h"
for option in NO_AUTOLOAD_CONFIG NO_DSO NO_SOCK NO_SSLKEYLOG \
    NO_STDIO NO_POSIX_IO NO_UI_CONSOLE NO_THREAD_POOL; do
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

# Keep the four client entry points without bringing in the Go peer or runtime.
echo 'int main(void) { return 0; }' | env -i PATH=/usr/bin:/bin HOME="$work" \
    TMPDIR="$work" SDKROOT="$sdk" "$cc" -x c - -x none "$adapter" \
    -Wl,-dead_strip,-u,_start,-u,_step,-u,_end_input,-u,_release,-map,client.map \
    "$lib/libssl.a" "$lib/libcrypto.a" -o client
otool -L client > client.dependencies
cat client.dependencies
[ "$(awk 'NR > 1 {print $1}' client.dependencies)" = /usr/lib/libSystem.B.dylib ]
nm -guj client > client.imports
grep -Fx _CCRandomGenerateBytes client.imports
if grep -E '^_(open|fopen|openat|read|tcgetattr|pthread_create)$' client.imports; then exit 1; fi
if [ "${2-}" = memory ]; then
    # Compare complete Mach-O names, including Darwin suffixes such as $INODE64.
    comm -23 client.imports "$memory_imports" > unexpected
    if [ -s unexpected ]; then
        echo "Unexpected memory client imports" >&2
        cat unexpected >&2
        exit 1
    fi
fi

# Exclude references that either archive can satisfy.
nm -AgU "$lib/libssl.a" "$lib/libcrypto.a" > symbols
awk '{print $NF}' symbols | sort -u > definitions
comm -23 adapter.imports definitions > unresolved
if [ -s unresolved ]; then cat unresolved >&2; exit 1; fi
for archive in libssl.a libcrypto.a; do
    nm -Agu "$lib/$archive" > symbols
    awk '{print $NF}' symbols | sort -u > references
    comm -23 references definitions > "$archive.imports"
done
nm -guj "$lib/providers/implementations/rands/seeding/libdefault-lib-rand_unix.o" > seed.imports
grep -Fx _CCRandomGenerateBytes seed.imports
if grep -E '^_(open|fopen|read|openat)$' seed.imports; then exit 1; fi
if grep -E '^_(dlopen|dlsym|socket|connect|getaddrinfo)$' *.a.imports; then exit 1; fi
strings -a "$lib/libcrypto.a" > strings
if grep -E '/dev/(urandom|random|hwrng|srandom)' strings; then exit 1; fi
nm -guj probe > probe.imports
for file in *.imports; do
    echo "$file"
    cat "$file"
done
env -i HOME="$work" TMPDIR="$work" "$work/probe" -test.v -test.timeout=30s
