# Modules and path dependencies

This chapter of the [Alunan language reference v1](README.md) covers
imports between packages with editable path dependencies. The compiler
remains experimental. [ADR 1203](../adr/1203-module-conformance.md)
traces the names through the compiler.

## Check the session caller

With `alunan` on your path, check the session caller from the repository root.

```sh
(cd examples/issue-auth/tests/caller && alunan check --locked)
```

Expect status 0 and no output. The [caller](../../examples/issue-auth/tests/caller/src/main.alu)
imports `issue_auth::{Role, Sessions, authorize, issue}`. Its
[manifest](../../examples/issue-auth/tests/caller/alunan.toml)
declares one dependency, `issue_auth`.

## Dependency names

A [path dependency](../adr/0068-packages.md) supplies a local name for
another package's library. The [session manifest](../../examples/issue-auth/alunan.toml)
declares the encoder under an alias.

```toml
[dependencies]
base64_codec = { package = "base64", path = "../base64" }
```

* `base64_codec` names the library in this package.
* `package` must match the name in the [provider manifest](../../examples/base64/alunan.toml).
  Without `package`, the compiler expects the dependency key as the package name.
* The compiler resolves `path` relative to the declaring manifest's directory.

In [the session library](../../examples/issue-auth/src/lib.alu),
`use base64_codec::base64;` imports the [public function](../../examples/base64/src/lib.alu).
The caller can import `issue_auth::issue`. Its dependency on `issue_auth`
does not put `base64_codec` in the caller's scope.

## Visibility

A [module](../adr/0067-modules.md) controls access to the names it defines
and imports. An unmarked function or import is private to the module and
its descendants. In `issue_auth`, `pub fn issue` can call `fn encode`.
The caller cannot import `issue_auth::encode`.

A public re-export gives a declaration another public path. The
[`roles` library](../../tests/conformance/modules/client/roles/src/lib.alu)
declares two re-exports and defines `label` itself.

```alu
pub use issue_auth::Role;
pub use base64_codec::base64 as encode;
```

The [client](../../tests/conformance/modules/client/src/main.alu)
declares [only `roles`](../../tests/conformance/modules/client/alunan.toml)
as a dependency. Its import `use roles::{Role, encode, label};` gives it
the original `Role` type and the encoder under the name `encode`.
The private `encode` in `issue_auth` is a different function.

## Locked resolution

Source, package name and version together identify a resolved package.
The [caller's lock](../../examples/issue-auth/tests/caller/alunan.lock)
records all three. Each dependency table
maps that package's local names to sources relative to the lock directory.
For example, the session library's `../base64` becomes
`../../../base64` in the caller's lock. Moving the whole tree preserves
these paths.

The top-level `version = 1` identifies the lock format. The `base64`
entry records the package version `0.1.0`. Changing only that version in
the provider manifest makes the caller's lock stale. `alunan check --locked`
fails and leaves the lock unchanged. Run `alunan check` in the caller to
record the new version. The next locked check succeeds.

An editable path lock leaves the source files live. A body edit can
change the program's output under the same lock.
[Vendored dependencies](../adr/0217-vendored-sources.md) have separate
rules for checking file contents.

## Conformance cases

Run the [module cases](../../tests/conformance/modules/run.py) from the
repository root with the [native build tools](../../tests/conformance/README.md)
and an absolute compiler path.

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/conformance/modules/run.py
```

In the relocated client, `label(Role.ReadOnly)` returns `b"read"`.
The [interpreter case](../../tests/conformance/modules/client/src/bin/compare.alu)
compares the encoded bytes with its argument. It returns 0 for
`cmVhZA==` and 1 for `cmVhZA!!`. Changing the copied encoder's padding
from `=` to `!` reverses those results. The native client prints the
matching bytes and a newline in each case. Both native runs exit 0.
Neither edit nor execution changes the client lock.

The [rejection cases](../../tests/conformance/modules/rejection.py)
edit a relocated copy of the session caller and its dependencies.
For source errors, [`alunan check --json --locked`](../adr/0700-check-diagnostics.md)
exits 1 and reports a half-open UTF-8 byte range in the caller's
`src/main.alu`. Package errors exit 2 with stderr and no JSON report.

| Edit | Expected result |
| --- | --- |
| Remove `pub` from `authorize`. | The diagnostic marks `authorize` in the caller's import as private. |
| Add `use base64_codec::base64;` to the caller. | The diagnostic marks the final `base64` and reports `unresolved name base64_codec`. |
| Add `use issue_auth::base64;` to the caller. | The diagnostic marks `base64` as private. Changing the library's `use` to `pub use` makes the same import legal. |
| Change `package` to `"base64_codec"` in the session manifest. | The error traces both dependencies and reports `expected base64_codec, found base64`. |
| Change the Base64 version to `0.1.1`. | The locked check rejects the stale lock. An unlocked check updates only the Base64 version. |
