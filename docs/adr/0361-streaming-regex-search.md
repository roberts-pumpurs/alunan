# 0361. Share a compiled regex across streamed inputs

## Question

If the first file matches at byte zero and the second file fails to
open, which result does the command report? Who releases the regex?

```sh
rg -n 'compile\(|defer .*release|find\(&|openRead|close\(|fn matched' examples/search-regex/src
rg -n 'pieces\(|fn next|assemble\(|pending.clear|writeMatch' examples/{search,search-regex}/src
rg -n 'NO_MATCH|OFFSET_OVERFLOW|fn find|\.start\(' examples/rust-pattern/matcher/src
rg -n 'rust.dependencies|native-entropy|matcher|search =' examples/{search,search-regex}/alunan.toml
```

The [caller](../../examples/search-regex/src/main.alu) compiles the
pattern once. It schedules release as soon as compilation succeeds.
The [matcher](../../examples/rust-pattern/matcher/src/lib.rs) returns
`Ok(0)` for a hit at byte zero. Only error code 3 means a miss.
Code 4 means the first matching offset exceeds `u32::MAX`. The caller
writes the matching line before it opens the second file. That open
failure sets exit status 2 even though stdout already contains a hit.

## Decision

Keep the [Rust owner](0132-rust-owners.md) local to the function that
calls `compile`. Alunan can infer the owner but cannot name it in a
handler or helper signature. Each `find` borrows both the owner and
the current line for one call. A failed compile creates no owner.
Returning after a successful compile runs the deferred release once.
An abort carries no cleanup guarantee.

The caller uses `Ok(file)` for a file and `Err(NoFile.Stdin)` for stdin.
`Option` cannot hold a `ReadFile`. An open error returns immediately,
so it cannot switch the input to stdin. Follow the `attempt` block to
see why a read, match or output error still reaches `ReadFile.close`.

## Borrow a line

The two callers drive their own reads. They share the
[line cursor](../../examples/search/src/scanner.alu) and
[renderer](../../examples/search/src/output.alu). A reader has to
follow `pieces` and `assemble` to see which bytes reach the matcher.
That split keeps the Rust owner out of the literal package.

`Pieces.next` includes LF in a complete piece. A zero-byte read yields
one empty piece to signal EOF. This distinguishes EOF from a blank
line, whose piece contains LF alone. `assemble` lends a complete line
from the chunk when possible. A partial line accumulates in `pending`
until LF or EOF. Only a nonempty suffix counts as a line at EOF.

The compiler rejects `Result<Option<Bytes>, OutOfMemory>`. The
returned `Line` carries a `ready` flag so callers can distinguish an
empty line from an incomplete one. After each ready line, the caller
clears `pending` before advancing. Buffer capacity can grow with the
longest line in an input.

## Authority

The [regex command](../../examples/search-regex/alunan.toml) depends
on the [literal search library](../../examples/search/src/lib.alu).
It declares its own direct Rust dependency on
[`../rust-pattern/matcher`](../../examples/rust-pattern/matcher/Cargo.toml).
The [literal package](../../examples/search/alunan.toml) has no Rust
dependency. The new path changes both the [graph](0251-rust-entropy-graph.md)
and [source](0258-rust-entropy-sources.md) digests even though the
crate versions and features match [ADR 0360](0360-rust-byte-patterns.md).

Review the locked selection with `alunan explain --host --locked` in
`examples/search-regex`. Check the local Cargo manifest and Rust library
as well as the resolved features. The root grants native entropy to
that graph. Foreign Rust retains process authority.

## Checks

Run the [offline checks](../../examples/search-regex/README.md#check-the-command-offline).
The real provider must reject a missing entropy grant. Neither
`compile` nor `find` qualifies for a `reviewed` import.

The [test matcher](../../examples/search-regex/tests/matcher.rs)
limits offsets to one byte to trigger overflow at byte 256.
The [verifier](../../examples/search-regex/verify_cleanup.py) expects
one compile and one release for a hit, a miss, a later open failure,
stdin success, overflow, a failed read and a failed write. A malformed
pattern produces one compile and zero releases. The counts check how
the caller handles an owner. They cannot establish what the real regex
library frees inside its destructor.
