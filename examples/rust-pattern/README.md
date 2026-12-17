# Search byte strings with a caller's regex

Run these commands here with Alunan on PATH, stable Rust and
`nightly-2026-11-25` installed. The first command can fetch the
[locked crates](alunan.lock).

```sh
alunan explain --host --locked --bin rust-pattern
export CARGO_NET_OFFLINE=true
alunan run --locked -- '^[0-9]+$' none 42
alunan run --locked
```

The [command](src/main.alu) takes the pattern first. Each remaining
argument is a separate input. It exits with 0 on the first hit, 1 if
all inputs miss and 2 on error. With no arguments it runs the byte
checks, including NUL and a match at offset 256. Shell arguments cannot
carry embedded NULs.

## Call the matcher

Use [firstMatch](src/lib.alu) for one byte string.
`firstMatchInLines(pattern, lines, start)` compiles once and searches
each input beginning at index `start`. The command passes 2 to skip
its name and the pattern. Both functions return
`Result<Match, PatternError>`.

| Result | Meaning |
| --- | --- |
| `Ok` with a `Hit` | Zero-based `u32` byte offset within the first matching input. |
| `Ok` with a `Miss` | No input matched. |
| `Err(PatternError.InvalidUtf8)` | The pattern bytes are invalid UTF-8. |
| `Err(PatternError.InvalidPattern)` | The regex compiler rejected the pattern. |
| `Err(PatternError.OffsetOverflow)` | The first match starts beyond `u32::MAX`. |

Only the pattern needs UTF-8. For example, the regex `(?-u:\xFF)`
matches a single byte with value 255. In an Alunan byte literal, write
`b"(?-u:\\xFF)"`. The [Rust library](matcher/Cargo.toml) enables only
the `std` feature of `regex`.

For streamed input, follow the loop in [firstMatchInLines](src/lib.alu).
Keep `defer compiled.release()` immediately after successful compilation.
Pass each line to `find(&compiled, line)` before reusing its storage.
Alunan infers the owner type locally, so keep the loop in the function
that calls `compile`.

## Use the Rust crate in another package

Declare [matcher](matcher/src/lib.rs) as the root's only Rust dependency.
Use the [manifest](alunan.toml) as a guide. Adjust the relative path
and [review the graph and source digests](../../docs/adr/0251-rust-entropy-graph.md#review-and-limits)
for your package. Keep the explicit foreign, allocation and release
permissions in the caller. [ADR 0360](../../docs/adr/0360-rust-byte-patterns.md)
describes the error codes and the limits of the grant.
