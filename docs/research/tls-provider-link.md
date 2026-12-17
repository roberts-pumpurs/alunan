# What the native TLS libraries can reach

The arm64 macOS test machine has OpenSSL 3.5.9. The
[OpenSSL release list](https://openssl-library.org/source/) gives the
3.5 LTS series support through 8 April 2030. The installed patch predates
3.5.10. Use the local copy for the experiment only.

## Inspect the local build

The Nix development package records the matching library directory.
Use that path even if the shell finds a different `openssl`.

```sh
pc=$(echo /nix/store/*-openssl-3.5.9-dev/lib/pkgconfig/libcrypto.pc)
lib=$(sed -n 's/^prefix=//p' "$pc")/lib
/nix/store/*-openssl-3.5.9-bin/bin/openssl version -a
otool -L "$lib/libssl.3.dylib" "$lib/libcrypto.3.dylib"
nm -u "$lib/libcrypto.3.dylib" | rg '^_(CCRandomGenerateBytes|dlopen|open|socket|getaddrinfo|time|getenv|connect)$'
strings "$lib/libcrypto.3.dylib" | rg '^/dev/(u?random|hwrng|srandom)$'
```

`libssl` depends on `libcrypto`. Both depend on `libSystem`. All eight
imports match. The library contains paths for `/dev/urandom`,
`/dev/random`, `/dev/hwrng` and `/dev/srandom`. These checks show what
the library includes. They cannot tell us which calls a handshake made.

The build reports `os-specific` seeding. In OpenSSL 3.5.9,
[OS seeding](https://github.com/openssl/openssl/blob/openssl-3.5.9/providers/implementations/rands/seeding/rand_unix.c#L192-L198)
enables both the system call and device paths. The
[Apple branch](https://github.com/openssl/openssl/blob/openssl-3.5.9/providers/implementations/rands/seeding/rand_unix.c#L342-L347)
calls `CCRandomGenerateBytes`. If the pool still lacks entropy,
[the next loop](https://github.com/openssl/openssl/blob/openssl-3.5.9/providers/implementations/rands/seeding/rand_unix.c#L591-L649)
can open a device. Alunan's [Entropy.fill](../../src/adr_0071_host_environments/native.c)
uses `getentropy` on macOS. Calling it once cannot control later
[OpenSSL draws](https://docs.openssl.org/3.5/man3/RAND_bytes/).

## First build to examine

For the optional host, start with a reviewed patch of 3.5 LTS.
Test the [build options](https://github.com/openssl/openssl/blob/openssl-3.5.9/INSTALL.md)
`no-shared no-dso no-autoload-config no-sock --with-rand-seed=getrandom`
in the distribution build. Inspect the generated configuration, link map
and imports. Check the system call on each target. Force the entropy
source to fail at initial seed and reseed. Require failure without a
device read. The local shared libraries give no evidence that this
build passes. Reject it if it needs undeclared authority.
