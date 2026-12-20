# Modules and path dependencies

```alunan
use roles::{Role, encode, label};
use std::io::Stdout;

fn main() -> Int needs Stdout {
    let mut buffer = [0u8; 8];
    let Ok(n) = encode(label(Role.ReadOnly), &mut buffer) else { return 1; };
    discard Stdout.line(&buffer[0..n]);
    0
}
```

[Run this client](../../tests/conformance/modules/client/src/main.alu) from the repository root.

```sh
(cd tests/conformance/modules/client && alunan run --locked --bin client)
```

Expect `cmVhZA==`, the Base64 encoding of `read`. The [client manifest](../../tests/conformance/modules/client/alunan.toml) lists only `roles`. How does it get the encoder?

## Visibility

```alunan
pub use issue_auth::Role;
pub use base64_codec::base64 as encode;
```

The [roles library](../../tests/conformance/modules/client/roles/src/lib.alu) re-exports two names and defines `label` itself. The alias `encode` points to the original function. Remove `pub` from its import and the client loses access. An unmarked import or function stays private to its [module](../adr/0067-modules.md) and descendants.

## Check the session caller

```alunan
use issue_auth::{Role, Sessions, authorize, issue};
```

```sh
(cd examples/issue-auth/tests/caller && alunan check --locked)
```

This [caller](../../examples/issue-auth/tests/caller/src/main.alu) checks silently. Its [only dependency](../../examples/issue-auth/tests/caller/alunan.toml) is `issue_auth`. Try adding `use issue_auth::encode;` in a scratch copy. That library's own `encode` helper is private.

## Dependency names

```alunan
use base64_codec::base64;
```

The [session library](../../examples/issue-auth/src/lib.alu) gets this name from its [manifest](../../examples/issue-auth/alunan.toml).

```toml
[dependencies]
base64_codec = { package = "base64", path = "../base64" }
```

* `base64_codec` is local to this package. The session caller cannot import it directly.
* `package` must match the [provider name](../../examples/base64/alunan.toml). Omit it when the key already matches.
* [Paths](../adr/0068-packages.md) start at the declaring manifest's directory.

## Locked resolution

```sh
cd examples/issue-auth/tests/caller
alunan check --locked
```

The [lock](../../examples/issue-auth/tests/caller/alunan.lock) identifies each package by source, name and version. The library's `../base64` becomes `../../../base64` relative to this lock. Moving the tree together preserves the paths. The top-level `version = 1` identifies the lock format.

In a copy, change the Base64 manifest version to `0.1.1`. The locked check rejects the change without rewriting the lock. Run `alunan check` to refresh it, then repeat the locked check.

Editing the [encoder body](../../examples/base64/src/lib.alu) leaves the path lock valid. Change padding from `=` to `!` and the client prints `cmVhZA!!` with the same successful exit status. [Vendored sources](../adr/0217-vendored-sources.md) have separate content checks.

## Conformance cases

```sh
ALUNAN="$(command -v alunan)" python3 -B tests/conformance/modules/run.py
```

Run at the repository root with [native build tools](../../tests/conformance/README.md). [The suite](../../tests/conformance/modules/run.py) checks both padding variants against [the interpreter](../../tests/conformance/modules/client/src/bin/compare.alu) and native output.

[Import errors](../../tests/conformance/modules/rejection.py) give [JSON diagnostics](../adr/0700-check-diagnostics.md) with UTF-8 byte ranges and exit status 1. Package errors exit 2 with stderr and no JSON. [ADR 1203](../adr/1203-module-conformance.md) traces both paths.
