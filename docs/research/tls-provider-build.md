# What does the static TLS client import on arm64 macOS?

The client links only `libSystem`. Its first import outside Alunan's
ordinary profile is `CCRandomGenerateBytes`. The built-in file store
also keeps directory access in the executable. [ADR 0522](../adr/0522-static-tls-provider.md)
keeps this build out of the compiler.

## Reproduce the build

Run these commands from the repository root on arm64 macOS. Use a
private temporary directory without spaces. The test machine ran
macOS 27.0.1, Apple Clang 21.0.0, macOS SDK 27.2, Perl 5.34.1,
GNU Make 3.81, Go 1.26.8 with cgo and pkg-config 0.29.2. The
[peer fixture](tls-provider-native.md#reproduce-the-exchange) lists
the Nix paths for Go and pkg-config. Skip its system OpenSSL setup.

```sh
set -eu
work=$(mktemp -d)
export TMPDIR="$work"
sh tests/tls-provider/build.sh "$work"
lib="$work/openssl-3.5.10"
sh tests/tls-provider/inspect.sh "$lib"
sh tests/tls-provider/entropy.sh "$lib"
```

The [build script](../../tests/tls-provider/build.sh) downloads the
release archive only if it is absent. For an offline run, copy
`openssl-3.5.10.tar.gz` into `$work` first. Both paths check the
[pin](../../tests/tls-provider/openssl-3.5.10.tar.gz.sha256) before
extraction. A changed archive failed before the source directory
existed. The script runs `make -j2 build_libs` and installs nothing.
Use the resulting private tree for both checks. Each script checks
the [archive hashes](../../tests/tls-provider/openssl-3.5.10-darwin64-arm64-cc.sha256)
before linking. Both still trust the local tools and headers.

The first two builds differed in archive dates and one object,
`libcrypto-lib-cversion.o`. The build now sets `ZERO_AR_DATE=1` and
uses the release archive's `VERSION.dat` timestamp for
[`SOURCE_DATE_EPOCH`](https://github.com/openssl/openssl/blob/openssl-3.5.10/util/mkbuildinf.pl#L17-L19).
Two clean builds in separate directories then produced byte-identical
archives. After I appended one byte to a copy of `libcrypto.a`, both
scripts rejected it before linking. The hashes apply to this toolchain.
A different compiler or SDK can change the bytes and requires a new review.

The [inspection script](../../tests/tls-provider/inspect.sh) prints
the directory with the link maps and symbol lists. Its private
`openssl.pc` names both archives by absolute path. Go uses a fresh
cache with module and toolchain downloads off. All exchanges use
`net.Pipe`. Only the source download needs the network.

All eight [peer cases](tls-provider-native.md#what-crossed-the-connection)
passed. The peer decrypted the exact 36-byte request on success.
The client received 40 response bytes on a clean close and 38 on
truncation. Wrong issuer, wrong DNS name, common name alone and both
invalid times each produced zero request bytes at both ends.

## Source and seed selection

The [OpenSSL release list](https://openssl-library.org/source/) names
3.5.10 as the 1 December 2026 release of the 3.5 LTS branch. The
[published checksum](https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz.sha256)
and the [release metadata](https://api.github.com/repos/openssl/openssl/releases/tags/openssl-3.5.10)
agree on SHA-256
`809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03`.
The 53,337,293 bytes of the release archive matched before extraction.
This check trusts the release metadata. It does not verify a signature.

The [build options](https://github.com/openssl/openssl/blob/openssl-3.5.10/INSTALL.md#seeding-the-random-generator)
distinguish `os` from `getrandom`. In
[`rand_unix.c`](https://github.com/openssl/openssl/blob/openssl-3.5.10/providers/implementations/rands/seeding/rand_unix.c#L205-L211),
`os` enables both the system call and the device loop.
With only `getrandom`, the [Apple branch](https://github.com/openssl/openssl/blob/openssl-3.5.10/providers/implementations/rands/seeding/rand_unix.c#L364-L369)
calls `CCRandomGenerateBytes`. The [entropy pool](https://github.com/openssl/openssl/blob/openssl-3.5.10/providers/implementations/rands/seeding/rand_unix.c#L637-L702)
compiles the device loop only for `OPENSSL_RAND_SEED_DEVRANDOM`.

## Which imports belong to the client?

The inspection keeps the cgo object that defines `step`. It links
the object again with a stub `main` and the same archives. The linker
keeps `start`, `step`, `end_input` and `release` as roots and strips
unused code. This second executable isolates the client's dependencies.
Only the Go executable runs the exchanges.

```sh
cd "$work"/tls-inspect.*
wc -l *.imports
cat client.dependencies dependencies
rg 'libdefault-lib-rand_unix|_ossl_pool_acquire_entropy|_SSL_write$|_file_open$|_OPENSSL_DIR_read$' client.map
rg 'CCRandom|time|open|getenv|sysctl|pthread' client.imports
grep -c 'libssl.a(' probe.map
grep -c 'libcrypto.a(' probe.map
```

The counts below refer to distinct undefined symbols in one build.
For each archive the script subtracts symbols defined by either archive.
The lists overlap.

| Input | Count | What the list shows |
| --- | ---: | --- |
| C adapter | 33 | The two archives define every reference. |
| `libssl.a` | 20 | The library imports `time`. |
| `libcrypto.a` | 99 | The seed object imports `CCRandomGenerateBytes`. No device path appeared in the archive. |
| C link | 81 | Only `libSystem` supplies imports. |
| Go test | 170 | The executable also links libresolv, CoreFoundation and Security. |

The Go link map lists 41 members from `libssl.a` and 859 from
`libcrypto.a`. Neither archive imports `dlopen`, `dlsym`, `socket`,
`connect` or `getaddrinfo`. The generated header disables automatic
configuration and TLS key logging. The client also supplies
[`OPENSSL_INIT_NO_LOAD_CONFIG`](https://docs.openssl.org/3.5/man3/OPENSSL_init_crypto/).

The [first configuration](tls-provider-link.md#first-build-to-examine)
with `no-apps` left 108 imports in the C link. Replacing `no-apps`
with `no-stdio no-posix-io no-ui-console no-thread-pool` removed 27,
including `fopen`, `tcgetattr` and `pthread_create`. The narrower link still imports
`getenv`, `sysctlbyname`, `time`, `gettimeofday`, process and user IDs,
allocation functions and pthread locks. For example, [CPU detection](https://github.com/openssl/openssl/blob/openssl-3.5.10/crypto/armcap.c#L263-L300)
checks `OPENSSL_armcap`. Disabling configuration files does not isolate
the process environment.

The [default provider](https://github.com/openssl/openssl/blob/openssl-3.5.10/providers/stores.inc#L14)
still registers the file store. Its [open function](https://github.com/openssl/openssl/blob/openssl-3.5.10/providers/implementations/storemgmt/file_store.c#L264-L286)
can call `stat` and choose a directory. The C map retains
`_file_open` and `_OPENSSL_DIR_read`. The imports include `opendir`,
`readdir` and `closedir`. The [file BIO](https://github.com/openssl/openssl/blob/openssl-3.5.10/crypto/bio/bss_file.c#L434-L439)
returns null with standard I/O disabled. The import list cannot tell
us which calls ran during an exchange.

## What counts as refusal?

OpenSSL can make several calls for one session. During
[context setup](https://github.com/openssl/openssl/blob/openssl-3.5.10/ssl/ssl_lib.c#L4156-L4173)
a failed ticket key draw disables tickets. A failed cookie key draw
aborts setup. The [random generator](https://docs.openssl.org/3.5/man7/EVP_RAND/)
can request fresh entropy after a successful seed. Its
[reseed checks](https://github.com/openssl/openssl/blob/openssl-3.5.10/providers/implementations/rands/drbg.c#L663-L689)
include a request count and elapsed time. The certificate time supplied
by the [client](../../tests/tls-provider/client.c) does not control
these internal clock reads.

The [entropy script](../../tests/tls-provider/entropy.sh) starts one
process per case. The [test](../../tests/tls-provider/entropy_test.go)
locks the client to one OS thread for OpenSSL's error queue and
thread-local generators. Only this test links the
[fixture](../../tests/tls-provider/entropy.c). It forwards allowed
requests to the real `CCRandomGenerateBytes` through `dlsym`. It returns
`kCCRNGFailure` on every monitored draw after refusal starts.

The initial case refuses the first draw and every retry. The other
cases first seed the primary generator, require the ready state and
set [the reseed interval](https://docs.openssl.org/3.5/man7/EVP_RAND-CTR-DRBG/)
to one request. The control allows the next draw. The reseed case
refuses it and requires `PROV_R_RESEED_ERROR` in the error queue.
This tests sustained refusal during setup. A transient OS failure or
an outage after the handshake falls outside the test.

| Case | OS calls allowed | OS calls refused | Bytes offered | Bytes decrypted by peer |
| --- | ---: | ---: | ---: | ---: |
| Control | 7 | 0 | 36 | 36 |
| Initial seed | 0 | 2 | 0 | 0 |
| Reseed | 1 | 2 | 0 | 0 |

These are observations from one run per case. The tests require an
actual refusal and zero application data on failure. They allow the
library to retry. Both failures stopped client setup. Closing the pipe
let the Go peer report EOF.

During those three cases the fixture saw no direct calls to `open`,
`fopen`, `opendir`, `stat`, `lstat` or `chmod` on the monitored client
thread. Adding a `stat` call on entry to `start` in a temporary
copy stopped the control with `unexpected stat(tls-file-monitor-control)`.
The monitor cannot rule out calls inside system libraries, other
threads, direct system calls or use of existing descriptors.
