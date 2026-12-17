# TLS client inputs on arm64 macOS

## Reproduce the memory build

Use the [ADR 0522 toolchain](tls-provider-build.md#reproduce-the-build)
with Go and pkg-config on `PATH`. Start in the repository root.
For an offline build, copy the pinned `openssl-3.5.10.tar.gz` into
`$work` before running `build.sh`.

```sh
set -eu
work=$(mktemp -d)
export TMPDIR="$work"
sh tests/tls-provider/build.sh "$work" memory
lib="$work/openssl-3.5.10"
sh tests/tls-provider/inspect.sh "$lib" memory
sh tests/tls-provider/entropy.sh "$lib" memory
cat "$work"/tls-inspect.*/client.imports
```

To reproduce the [comparison](tls-provider-build.md), use a second
empty directory and omit `memory` from all three commands.
Both variants check the same [release digest](../../tests/tls-provider/openssl-3.5.10.tar.gz.sha256).
The two test scripts check the [memory archive digests](../../tests/tls-provider/openssl-3.5.10-darwin64-arm64-cc-memory.sha256)
before linking in this mode.

Two clean builds produced byte-identical archives. An incremental
rebuild of `libssl.a` reused 50 objects after `build.sh` made them
read-only. Their archive modes changed from `0600` to `0400`. The
extracted objects matched, but the archive failed the digest check.

## What crossed the connection

All eight [peer cases](../../tests/tls-provider/peer_test.go) passed.
With the correct DER root, the Go peer decrypted the exact 36-byte
request and the client received 40 response bytes. Cutting the last
record left the client with the 38-byte header and a truncation error.
The wrong issuer, wrong DNS name, common name alone and times outside
either validity bound each produced zero bytes at the client write
boundary and at the peer. Invalid roots and a negative time failed
during setup.

The [entropy test](../../tests/tls-provider/entropy_test.go) ran each
case in a fresh process. The control allowed seven draws and delivered
the request. Initial refusal denied two draws. Forced reseeding allowed
one draw, denied two and reported `PROV_R_RESEED_ERROR`. Both failures
stopped setup with zero request bytes at both ends. The counts describe
one run. The [refusal test](tls-provider-build.md#what-counts-as-refusal)
allows retries.

## Why the file store alone was insufficient

The [patch](../../tests/tls-provider/openssl-3.5.10-memory.patch) removes
the `file` registration in `providers/stores.inc` and drops `storemgmt`
from the provider build. That removed `stat`. The first link still
imported `opendir`, `readdir` and `closedir`. The SSL configuration
table kept `RequestCAPath` and `ClientCAPath` alive. Both commands
reach `SSL_add_dir_cert_subjects_to_stack` in `ssl/ssl_cert.c`.
Removing both entries and their handlers let the linker discard that
function and `OPENSSL_DIR_read`. The archive still contains directory
code. A new entry point or different link flags require a new check.

Without `-dead_strip`, the Go peer executable retained both functions.
The memory tests now use the same linker flag as the standalone C
link. Check the live addresses in `probe.map`. A symbol under
`# Dead Stripped Symbols:` no longer contributes code.

The existing `no-posix-io` option excludes `lstat` and `stat` in
`crypto/x509/by_dir.c`. With `no-stdio`, `BIO_new_file` returns
null in `crypto/bio/bss_file.c`. The patch leaves these paths alone.

On Darwin, `ossl_safe_getenv` now treats every name as absent.
The ARM CPU probe and its diagnostic string also read `OPENSSL_armcap`
directly. The patch removes those two reads and keeps Apple's CPU
feature queries. No change touches the certificate checks, algorithms
or entropy source.

```sh
rg -n 'storemgmt|CAPath|getenv|armcap' tests/tls-provider/openssl-3.5.10-memory.patch
rg -n 'SSL_add_dir_cert_subjects_to_stack|OPENSSL_DIR_read' "$lib/ssl/ssl_cert.c"
rg -n 'NO_POSIX_IO|l?stat\(' "$lib/crypto/x509/by_dir.c"
rg -n 'NO_STDIO|BIO_new_file' "$lib/crypto/bio/bss_file.c"
rg 'Dead Stripped|_SSL_add_dir_cert_subjects_to_stack$|_OPENSSL_DIR_read$' "$work"/tls-inspect.*/*.map
```

## Remaining imports

The standalone C client links only `/usr/lib/libSystem.B.dylib`.
The [inspection script](../../tests/tls-provider/inspect.sh) compares
the complete Mach-O names against [71 imports](../../tests/tls-provider/memory-client.imports).
The baseline had 81. In addition to `stat`, `opendir`, `readdir`,
`closedir` and `getenv`, the link lost `calloc`, `getuid`, `geteuid`,
`getgid` and `getegid`. No new imports appeared.

The table groups the imports that need review for host authority.
Imports alone cannot establish which calls ran or what libSystem does
internally. Native code still has process authority.

| Resource | Direct imports |
| --- | --- |
| Randomness | `CCRandomGenerateBytes` |
| Time and process identity | `time`, `gettimeofday`, `gmtime`, `getpid` |
| CPU features | `sysctlbyname` for `hw.optional.armv8_2_sha512`, `hw.optional.armv8_2_sha3` and conditionally `machdep.cpu.brand_string` |
| Memory | `malloc`, `realloc`, `free`, `munmap` |
| Thread state and synchronization | pthread identity, keys, once initialization, mutexes, condition variables and read-write locks |
| Execution and cleanup | `getcontext`, `makecontext`, `setcontext`, `_setjmp`, `_longjmp`, `atexit`, `abort` |

The certificate time only controls verification. In the pinned source,
`ssl/ssl_sess.c` calls `ossl_time_now`, which uses `gettimeofday` in
`crypto/time.c`. The random generator calls `time` to check its reseed
interval. The nonce also incorporates the process ID, thread ID and a
timestamp. OpenSSL credits those inputs with zero bits of entropy.

```sh
cd "$lib"
rg -n 'sysctl_query|sysctlbyname' crypto/armcap.c
rg -n 'ossl_time_now|gettimeofday' ssl/ssl_sess.c crypto/time.c
rg -n 'reseed_time|time\(NULL\)' providers/implementations/rands/drbg.c
rg -n 'CCRandomGenerateBytes|data\.(pid|tid|time)|sizeof\(data\), 0' providers/implementations/rands/seeding/rand_unix.c
```
