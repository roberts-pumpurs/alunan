# 0225. Match integers by value and range

Status: Proposed

Primary scope: [Language guarantees](README.md#language-guarantees).

## Which WebSocket close codes pass?

Does the server accept 1005? What about 5000?

```sh
rg -n 'fn validClose|fn readShort|1005|1014|n >= 3000' examples/websocket/src/frames.alu
```

[`validClose`](../../examples/websocket/src/frames.alu) accepts an empty
payload and rejects a single byte. For longer payloads, follow `readShort`
to see how the first two bytes form a big-endian `usize`. The comparisons
exclude 1005 by name and stop before 5000. Keep the length checks and
replace the comparisons after `let n = readShort(&data[0..2]);` with this
proposed expression.

```text
match n {
    1000..1004 => true,
    1007..=1014 => true,
    3000..5000 => true,
    _ => false,
}
```

Searching for `1005` now misses the rejection. Search for `validClose`
and read the gap covering 1004 through 1006. The reader can check
each accepted interval without tracing earlier exceptions. Reordering
the three intervals cannot change the answer.

## What the compiler accepts today

```sh
rg -n 'MatchArm|^Pattern:|fn coverage|fn match_expression|fn literal\(' src
```

The [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
distinguishes a bare constructor such as `None` from the binding in
`Ok(n)`. A top-level `n: Int` can select a union member.
[Coverage](../../src/adr_0020_pattern_matching.rs) checks Boolean values,
fieldless enums, unions, options, results and errors. It cannot split
an integer by value. [Match lowering](../../src/adr_0036_compiler_architecture/lower/matching.rs)
evaluates the input once, asks for coverage and lets the last arm run
without another test. That last step requires a proof of coverage.

## Decision

Extend only the outer arm of a by-value integer `match`. Keep the
[existing arm bodies](0020-pattern-matching.md), comma separators,
optional trailing comma and result type rules. The following grammar
describes the valid arms once the input type is known.

```text
IntegerArm = ("_" | Endpoint [(".." | "..=") Endpoint]) "=>" ArmBody
Endpoint   = ["-"] IntegerLiteral | ByteLiteral
```

Use the [existing literal spellings](../../src/adr_0062_parser_architecture/lexer.rs).
Recognize `..=` as one operator before `..`. Both bounds are required.
`a..b` includes `a` and excludes `b`, as in a slice. `a..=b` includes both.
Reject `4..4` as empty and `5..=4` as reversed. Accept `4..=4` as the
single value 4. Reject `..4`, `4..`, `4...7` and `4.. =7`. Leave slice
syntax unchanged.

Use the existing bare-name form of `MatchArm` for `_`. On integers
it catches the remaining values and binds nothing. Reject
`limit =>`, `MAX =>`, `Limits.max =>`, `n: Int =>` and `0..limit =>`
on an integer, regardless of imports or capitalization. Point at the
name and suggest an `if` comparison for a value in scope. To use the
input in an arm, name it once before the match. Do not evaluate calls,
arithmetic or `comptime` expressions as endpoints.

Keep `Ok(n)` as a binding. To inspect its value, write another match
in that arm. Reject `Ok(0)`, numeric pair patterns and `match &n` on an
integer. Leave `let` unchanged. The separate [`if let`](0226-conditionals.md) and
[`let else`](0227-let-else.md) proposals decide which patterns they accept. This decision adds no
guards, alternatives with `|` or binding syntax.

### The input determines the width

Type the input before reading the arms. For example, `match 0` takes
a `usize` and `match -1` takes an `Int`. Check each endpoint as a
[literal](../../src/adr_0036_compiler_architecture/lower.rs) with that
expected type. Require an exact type match after literal checking.

| Input | Domain | Accepted endpoints |
| --- | --- | --- |
| `u8` | 0 through 255 | `65u8`, `0x41u8`, `b'A'` |
| `u32`, `u64` | Unsigned 32 or 64 bits | Unsuffixed integers or the matching suffix |
| `usize` | Unsigned target word | Unsuffixed integers |
| `i64` | Signed 64 bits | Unsuffixed integers or the `i64` suffix, with either sign |
| `Int` | Signed target word | Unsuffixed integers with either sign |

Reject a minus sign on unsigned inputs, even for zero. Reject `65` on
`u8`, `1u32` on `u64` and `1i64` on a 64-bit `Int`. Check both bounds
before comparing them. Even an exclusive bound must fit. For
`0u8..256u8`, point at `256u8` and suggest `0u8..=255u8`. Never truncate
or wrap. Apply the [signed literal rule](0122-signed-status.md) to the
whole negative literal so `-9223372036854775808i64` fits.

Use the [selected target](../../src/adr_0069_compilation_targets.rs) for
both fit and coverage. On `wasm32-wasip2`, `0..=4294967295` covers
`usize`. On `aarch64-apple-darwin` it misses 4294967296 and every
larger value. The literal 4294967296 fits `u64` on both. Name the type,
target and limit in a target-dependent error. Keep target identity in
[cached checks](0037-incremental-compilation.md).

### Coverage and reachability

Check the whole base type, even for a literal input, a masked byte or
a refined parameter. For `bit: { k: usize | k < 32 }`, a lone `0..32`
arm still misses 32. Accept a final `_` here. Reachability for this
diagnostic depends only on the base type and earlier arms. Check the
types and ownership in every arm even if no caller can take it.

1. Convert each explicit pattern to a closed interval in numeric order.
   Use the value twice for a singleton. For `a..b`, check `a < b`
   before taking the predecessor of `b`. Keep both endpoint spans.
2. Reject any intersection with an earlier explicit arm. Show both
   spans and the shared value or interval. A fully covered arm is
   unreachable. A partial overlap is an error even if the later arm
   can run. For example, `0..=10` followed by `9..20` repeats 9 and 10.
   On bytes, `b'A'` followed by `0x41u8` repeats 65.
3. Scan the sorted intervals for gaps, including both ends of the
   domain. Without `_`, report the first missing value and its gap.
   With `_`, route every gap to that one final arm. Reject a second
   `_`, any arm after `_`, and an unreachable `_` after full coverage.
   A lone `_` covers the domain. An empty match misses its minimum.

Use widened arithmetic for the scan. Signed 128-bit integers hold
every endpoint and the successor of `18446744073709551615u64`.
Coverage needs neither enumeration nor a solver.

```text
match c {
    0u8..127u8 => false,
    128u8..=255u8 => true,
}
```

Report `missing u8 value 127` and point to the excluded upper bound.
Changing `..` to `..=` gives 127 to the first arm. Starting the second
arm at `127u8` gives it to the second. Never choose on the author's
behalf. If a final `_` takes this single missing value, accept the
match and give a nonfatal note that 127 reaches `_`. Limit this note
to a one-value gap between two ranges in numeric order where the
left range excludes that value at its upper bound. An explicit
`127u8` arm in place of `_` states the choice directly.

### Facts inside an arm

```text
fn mask(bit: usize) -> u32 {
    match bit {
        0..32 => shiftLeft(1u32, bit),
        _ => 0u32,
    }
}
```

Evaluate the input once and run only the selected body. Lower singleton
tests to equality and range tests to comparisons on the saved input.
Use signed order for `Int` and `i64`. Feed both outcomes
to the [constraint checker](../../src/adr_0061_constraint_checking.rs).
The first arm proves `bit < 32`, which satisfies the
[shift requirement](0114-unsigned-bits.md). Changing it to `0..=32`
keeps coverage complete but fails the shift at 32.

Carry the exclusions of earlier arms into the last arm even when it
has no test. For `8..16`, the fallback knows `bit < 8 || bit >= 16`.
It cannot assume either half alone. Apply facts to the value tested.
Assigning 32 to a mutable local before the shift invalidates the old
bound for that local. After the match, retain only facts true on
every path that continues. An early return contributes no path.
Follow [ADR 0061](0061-constraint-checking.md) for unproved operations.
Emit no extra check, tag or failure branch for coverage or refinement.

## Why these rules

[Rust selects the first matching arm](https://doc.rust-lang.org/reference/expressions/match-expr.html)
and [warns about shared endpoints](https://doc.rust-lang.org/rustc/lints/listing/warn-by-default.html#overlapping-range-endpoints).
[abreis reported](https://users.rust-lang.org/t/no-warning-on-overlapping-match-patterns/45181)
that a warning disappeared when the overlap grew from one value to
two. In the same thread, 2e71828 defended overlap as a way to express
a fallback. Keep that use explicit with `_` and reject intersections
of every size.
This costs an extra interval when a special case splits a larger one,
as the reserved close codes do.

[Zig switch ranges](https://ziglang.org/documentation/0.15.2/#switch)
include both bounds and require full coverage or `else`.
[aghast asked how to test a half-open interval](https://ziggit.dev/t/how-to-determine-if-a-number-is-within-a-range/433).
The reply pointed out that `30...50` also accepts 50.
[Andrew Kelley showed](https://github.com/ziglang/zig/issues/359)
how adjacent percentage bands then repeat the cutoffs.
[thejoshwolfe saw little need for exclusive cases](https://github.com/ziglang/zig/issues/359#issuecomment-764687857).
[gonzus argued for consistent bounds across contexts](https://github.com/ziglang/zig/issues/359#issuecomment-781225848).
Alunan already uses `..` for slices. Keep that meaning for the
5000 cutoff. Add [Rust's inclusive spelling](https://doc.rust-lang.org/reference/patterns.html#range-patterns)
for the final byte and other maxima. The extra spelling creates a
risk even in complete matches. [Rust's gap diagnostic](https://doc.rust-lang.org/rustc/lints/listing/warn-by-default.html#non-contiguous-range-endpoints)
shows how a fallback hides one omitted value. That case motivates
the note above.

[Rust gives paths precedence over bindings](https://doc.rust-lang.org/reference/patterns.html#identifier-patterns).
[studdugie replaced 7 with a local holding 7](https://users.rust-lang.org/t/my-misunderstanding-of-how-match-works/45840)
and saw the arm accept 5. The pattern introduced a binding.
Rejecting bare names prevents that change in meaning. It also forces
a repeated protocol constant into a literal or an ordinary comparison.
Defer named constants until their spelling and lookup can distinguish
them from bindings. Defer `Float` until a proposal defines coverage for
NaN, signed zero and infinities. Use comparisons for dynamic bounds.

## Acceptance tests for a future implementation

Run the same rejection cases through `alunan check`, build and run
before execution, as [ADR 0058](0058-tooling-defaults.md) requires.

1. Check literals and `_` first. Compare all 256 inputs of a byte
   classifier with an equality chain in the interpreter and native
   backend. Count one call to an effectful input and one selected
   body. Reject duplicate values, mismatched widths, names and nested
   literals.
2. Add both ranges. Compare the proposed close-code match with
   `validClose` for every two-byte input. Check empty, reversed,
   overlapping and adjacent intervals, the 127 gap with and without
   `_`, and a redundant fallback. Exercise both signed minima, a
   range crossing zero and the full `u64` domain. Repeat the `usize`
   example in both target orders with a warm cache. Reject
   `2147483648` on 32-bit `Int` and accept `-2147483648`.
3. Check `mask` and the failing inclusive edit. In a second version,
   return `0u32` for `32..=4294967295` and shift in `_`. Prove the
   shift on 32-bit `usize`. Reject it on 64-bit `usize` because
   4294967296 reaches `_`. Reject a stale bound after assignment and an
   unguarded shift after the arms rejoin. Accept the shift after a
   fallback that returns early. Inspect generated comparisons for a
   repeated input call or redundant final test.
