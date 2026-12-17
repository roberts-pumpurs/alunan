# 0360. Compile a caller's byte regex once

## Question

When a line starts with a match, how can the caller distinguish byte
offset zero from a miss? Who releases the pattern after a miss?

```sh
rg -n 'firstMatchInLines|compile\(|find\(|defer .*release|RustError.Code|Hit|Miss' examples/rust-pattern/src
rg -n 'fn compile|fn find|from_utf8|try_from|\.start\(' examples/rust-pattern/matcher/src
rg -n 'native-entropy|rust.dependencies|runtime|features' examples/rust-pattern -g '*.toml'
```

The [command](../../examples/rust-pattern/src/main.alu) calls
[firstMatchInLines](../../examples/rust-pattern/src/lib.alu) with the
argument list and a starting index of 2. Follow `decode` to see how
`Ok(0u32)` yields a `Hit` and error code 3 yields a `Miss`. The foreign
signature alone cannot tell you what 3 means. Follow `find` to the
[Rust constants](../../examples/rust-pattern/matcher/src/lib.rs).

## Decision

Keep the compiled regex in one [Rust owner](0132-rust-owners.md).
The caller passes the pattern to `compile` once and lends the owner to
`find` with each new line. The regex owns its compiled state. Each call
borrows the line only until it returns. A failed compile publishes no
owner. On success, `defer` reserves one release whether the loop finds a
match, exhausts its inputs or propagates an error. An abort has no cleanup
guarantee. Alunan cannot name the owner in a function signature. Both
the single-input and multi-input functions must acquire it locally.

The [optional byte](0288-rust-optional-byte.md) can represent a matched
byte, including 255. It cannot represent a match at offset 256. Use the
existing [tagged result](0128-rust-error-codes.md) so every `u32` remains
a valid offset. The adapter returns a separate tag for errors. Checking
the conversion from Rust's `usize` costs a branch on a wide target and
lets the caller reject an offset that would otherwise wrap.

| Rust result | Alunan interpretation |
| --- | --- |
| `compile` returns `Err(1)` | The pattern is invalid UTF-8. |
| `compile` returns `Err(2)` | The regex compiler rejected the pattern, including invalid syntax. |
| `find` returns `Ok(n)` | The first match starts at byte `n` in this input. |
| `find` returns `Err(3)` | Continue to the next input. Return a miss if none remain. |
| `find` returns `Err(4)` | Report `PatternError.OffsetOverflow`. |

## Authority

The [root manifest](../../examples/rust-pattern/alunan.toml) opts into
Rust std and the system allocator. It grants native entropy to the
[locked graph](0251-rust-entropy-graph.md) and pins the
[local inputs](0258-rust-entropy-sources.md). Review both when changing
the matcher. These checks cover source identity and native imports.
Foreign Rust still has process authority. The compiler's
[checksum admission](../../src/adr_0091_cargo_integration/bridge/admission.rs)
does not admit either regex function.

The grant requires one Rust dependency in the root package. A second
application can point its own root at the matcher and review its own
lock and pins. Keep literal search in a package without that dependency.

## Checks

Run `cargo test --locked --offline --test packages rust_pattern`.
The [independent fixture](../../tests/packages/rust.rs) counts destructor
calls and lowers the offset limit to 256 to force the error exit. It
also rejects a reviewed import and a destructor that calls `putchar`.

Run `sh tests/rust-std.sh` with Zig, Docker and the native Rust targets.
The [script](../../tests/rust-std.sh) runs the locked example in a fresh
directory offline. It removes the entropy grant and expects the linker
check to reject `CCRandomGenerateBytes` on macOS and `getrandom` on Linux.
