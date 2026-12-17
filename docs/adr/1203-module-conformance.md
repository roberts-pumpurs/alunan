# 1203. Check imports from a separate package

## Why can `issue` call the encoder when its caller cannot import it?

```sh
rg -n 'issue_auth|base64_codec' examples/issue-auth/tests/caller/{src/main.alu,alunan.toml,alunan.lock}
rg -n 'base64_codec|fn encode|pub fn issue\(|base64\(' examples/issue-auth/{alunan.toml,src/lib.alu} examples/base64/src/lib.alu
rg -n 'fn dependencies|deps.get|fn imported|private item' src/adr_0067_modules{.rs,/lookup.rs}
rg -n 'dep.package|version: node.version|source: relative|l.package != package' src/adr_0068_packages.rs
```

The [caller](../../examples/issue-auth/tests/caller/src/main.alu) imports
`issue`. Follow [`issue`](../../examples/issue-auth/src/lib.alu) to the
private helper `encode`, then follow its call to `base64`. The library
imports that function through `base64_codec`. Its
[manifest](../../examples/issue-auth/alunan.toml) gives the package
name and path.

Searching the [caller's lock](../../examples/issue-auth/tests/caller/alunan.lock)
finds both `issue_auth` and `base64_codec`. Read the package above each
dependency table to see who can use each name.
[`Tree::dependencies`](../../src/adr_0067_modules.rs) adds the names to
separate crate roots. [`Tree::lookup`](../../src/adr_0067_modules/lookup.rs)
consults the importing crate's dependencies for the first path segment.
`Tree::path` checks visibility at each segment.

## Decision

Check the [module rules](../reference/modules.md) from an ordinary
client package. A test inside `issue_auth` could use the library's
own dependencies and miss an import that fails for a client.

Use the [package resolver](../../src/adr_0068_packages.rs) to check a
relocated copy against the caller's existing lock. In `visit`, follow
`dep.package` to the name check. In `resolve`, follow the provider's
version and relative source into the lock comparison. Changing just
the version must invalidate the lock even if the encoder returns the
same bytes.

Check [source diagnostics](0700-check-diagnostics.md) separately from
package errors. A stale lock can stop the command before the compiler
reads the import. For a rejected import, check the file and UTF-8 byte
range as well as the message. The message can name an earlier segment
even when the diagnostic marks the final name.

## Which `encode` produces `cmVhZA==`?

```sh
rg -n 'pub use|label\(|encode\(|base64_codec' tests/conformance/modules/client
rg -n 'fn bind\(|Self::Native|fn native\(|HostService::Native|host::native\(|first_compiler::run' src/{adr_0001_typed_effects/mod,adr_0071_host_environments/mod,adr_0058_tooling_defaults}.rs
```

Follow [the client](../../tests/conformance/modules/client/src/main.alu)
to [`roles`](../../tests/conformance/modules/client/roles/src/lib.alu).
Searching for `fn encode` alone finds the private session helper and
misses the public alias. Follow `as encode` through the
[client lock](../../tests/conformance/modules/client/alunan.lock).
Both `roles` and `issue_auth` point to the same
[encoder](../../examples/base64/src/lib.alu). The direct dependency in
`roles` lets the client encode a fixed label without issuing a session
or requesting randomness and a clock.

The [runner](../../tests/conformance/modules/run.py) changes the padding
in that source under the same lock. Both native commands return zero.
Compare stdout with the expected line to catch the wrong bytes.

The [driver](../../src/adr_0058_tooling_defaults.rs) selects native
execution for the client's `Stdout.line` request, even with `alunan run`.
Use a [second entry point](../../tests/conformance/modules/client/src/bin/compare.alu)
without that request to exercise the interpreter. Both entry points
must keep the same call to `encode`. The interpreter checks the result
in memory against both arguments. Only the native case checks stdout.
