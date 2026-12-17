# Which Rust lints would catch mistakes in checked Alunan programs?

17 December 2026

Ship three warnings for likely copy errors alongside [ADR 0229](../adr/0229-extensible-lints.md)'s
`alunan/redundant_discard`. Start with a comparison against the same
binding and an assignment back to itself. Then catch consecutive writes
to the same byte. All three can point to the two places an agent should
compare. None can recover the intended operand or index.

[Proposed ADR 0231](../adr/0231-default-lints.md) gives the defaults.

## A passing program can hide two mistakes

Save this as `header.alu`. The first byte holds the opcode and final
bit. The second holds the payload length. The program checks the length byte
and whether the cursor reached the end.

```text
fn log() -> Unit {}
fn main(argv: &[Bytes]) -> Int {
    let n = argv.len();
    let mut end = 0;
    end = n;
    let mut head = [0u8; 2];
    head[0] = 129u8;
    head[1] = 2u8;
    log();
    if end != n { return 1; }
    if head[1] != 2u8 { return 3; }
    0
}
```

Run `alunan check header.alu` and, on success, `alunan run header.alu -- example`.
Three debug builds agreed on all seven cases, including the combined
compiler at `f1e7893`. Each row starts with the original program.
Run `alunan lint header.alu` on each version. The last column shows
the IDs the [prototype](../adr/0231-default-lints.md#prototype) reported.
The bad index failed before any warning appeared. The [CLI tests](../../tests/lint.rs)
check the labels and verify that the source stays unchanged.

| Change | Check | Program exit | Reported `alunan/` IDs |
| --- | --- | --- | --- |
| None | Pass | 0 | None |
| Assign `end = end;` | Pass | 1 | `self_assignment` |
| Test `end != end` | Pass | 0 | `self_comparison` |
| Make both changes | Pass | 0 | `self_assignment` and `self_comparison` |
| Write `2u8` to `head[0]` | Pass | 3 | `overwritten_byte` |
| Write `2u8` to `head[2]` | Fail | Did not run | None |
| Call `discard log();` | Pass | 0 | `redundant_discard` |

The combined mutation matters most. An agent can break the cursor update
and then make the failure disappear by comparing the wrong operands.
Keep the two warnings independent. A test that checks only exit status
misses that pair.

Two variants also exited 3 at `f1e7893`. One read `head[0]` into
`head[1]`. The other wrote to `head[0]` in opposite branches.
Neither overwrote an unread byte. The same exit status can have a
different cause, so the warning needs both write sites. Adding
`end = end;` after the invalid index still produced the bounds error.
A line comment between `discard` and `log();` compiled and exited 0.
Removing everything before the call would lose that comment.

## What the prototype found in the repository

At `976c32d`, `alunan check` and `alunan lint` agreed on all 551 files
in `tests/programs/*.alu` and `examples/*.alu`. Both accepted 312 files
and rejected 239 with identical diagnostics. The linter warned about
three redundant discards. Two wrapped a borrowed match in
[acquire](../../tests/programs/acquire.alu) and
[pending-close](../../tests/programs/pending-close.alu). The third
preceded `(move checked)??` in
[handler-cleanup](../../tests/programs/handler-cleanup.alu).
Removing just the keyword in copies cleared each warning. For each
pair, `alunan dump-c` produced identical bytes.

## How Clippy decides what to report

I followed the [Clippy driver](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/src/driver.rs#L139-L167) at the
16 December revision. The [toolchain file](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/rust-toolchain.toml) pins
nightly-2026-12-10. These details describe that source snapshot.

1. `declare_clippy_lint!` records a name, category and description.
   The [declaration macros and group builder](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/declare_clippy_lint/src/lib.rs)
   give correctness lints `Deny` and complexity lints `Warn`.
   `cargo dev update_lints` generates [the metadata list](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/declared_lints.rs).
   The driver chains the compiler's previous `register_lints` callback,
   registers that list and its groups in `LintStore`, then loads configuration.
   The [group guide](https://doc.rust-lang.org/clippy/lints.html) advises
   enabling restriction lints individually.
2. [Pass registration](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/lib.rs#L453-L485) installs the
   visitors that do the work. Clippy has separate pre-expansion hooks.
   The [combined early pass](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/lib.rs#L496-L541) sees
   syntax before type checking. The [combined late pass](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/lib.rs#L556-L759)
   sees Rust's high-level intermediate representation, or HIR, and can
   query type information. One visitor can dispatch several rules.
3. [Diagnostic helpers](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_utils/src/diagnostics.rs#L388-L405)
   pass the lint identity and a source span to rustc. A suggestion also
   supplies replacement text and its applicability.
   [Clippy's testing guide](https://doc.rust-lang.org/clippy/development/adding_lints.html)
   describes user interface tests. Compare emitted diagnostics to
   `.stderr` and the result of applying eligible edits with rustfix to
   `.fixed`. Check behavior separately.

### Double parentheses need source text

[`DoubleParens`](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/double_parens.rs) registers
`DOUBLE_PARENS` as complexity. Its early `check_expr` matches nested
parentheses, tuples and a single parenthesized argument. For `((0))`
it replaces the outer expression with the inner snippet. For `f((0))`
it targets only the argument. Applicability starts at `MachineApplicable`
and the snippet helpers can lower it.

[spirali reported](https://github.com/rust-lang/rust-clippy/issues/16224)
that applying the suggestion broke compilation. An optional macro
argument can disappear, leaving parentheses that supply the unit value. The current visitor checks expansion contexts,
external macros and actual delimiters. `check_source` skips repetition
syntax. Compare the [macro cases](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/double_parens.rs),
[diagnostics](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/double_parens.stderr) and
[rewritten calls](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/double_parens.fixed). Alunan needs the same
care with a comment between `discard` and a call.

### Boolean comparison needs both operand types

[`BoolComparison`](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/bool_comparison.rs) is a late
complexity pass. It skips expansions and `cfg!` operands and asks
`typeck_results` whether **both** operands have type `bool`. A type can
implement `PartialEq<bool>` without being a Boolean. The
[fixture for custom comparisons](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/bool_comparison.rs) exercises
that distinction. For `x == false` the pass constructs a negation and
spans the operands' source call sites so surrounding parentheses survive.
Compare the [underlines](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/bool_comparison.stderr) and
[fixed expressions](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/bool_comparison.fixed). Removing a
redundant Boolean literal has lower
priority than finding a check that cannot fail.

### Equal operands and self-assignment need identity

The late [`Operators` dispatcher](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/operators/mod.rs#L1081-L1137)
routes binary expressions to [`eq_op`](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/operators/eq_op.rs)
and ordinary assignments to [`self_assignment`](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/operators/self_assignment.rs).
Both correctness rules use [`eq_expr_value`](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_utils/src/hir_utils.rs#L1108-L1116).
It compares structure without requiring identical spans and asks
`SpanlessEq` to reject side effects. The [rule's history](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/operators/mod.rs#L290-L319)
records the false positive `x.pop() && x.pop()`. The second call can
observe a different value.

* `eq_op` filters operators and skips test functions. It labels the
  binary expression and adds a NaN note for floating-point `!=`.
  Its assertion path first identifies the macro and then spans the two
  arguments. See the [nested field typo and quiet tests](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/eq_op.rs)
  and [output](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/eq_op.stderr).
* `self_assignment` quotes the left and right snippets at the assignment
  span. Neither rule guesses the missing operand. The
  [assignment cases](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/self_assignment.rs) include equal computed
  indices and two calls that advance an index. Only the former match.
  The [expected diagnostics](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/self_assignment.stderr) contain
  no replacement.

Even a compiling suggestion can reverse a branch.
[The NaN report](https://github.com/rust-lang/rust-clippy/issues/16706)
showed that `q < 0.0 || q > 1.0` is false for NaN while negated range
membership is true. Clippy now [skips that float case](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/clippy_lints/src/ranges.rs#L259-L265)
and [tests both polarities](https://github.com/rust-lang/rust-clippy/blob/56931712712139c28551fa8737ee38ffc35f4557/tests/ui/range_contains.rs#L99-L115).
Exclude floats from Alunan's first comparison rule.

### Reproduce the two diagnostics in Rust

Save this as `cursor.rs`.

```rust
pub fn wrong(mut end: usize) -> bool {
    end = end;
    end != end
}

pub fn next(it: &mut impl Iterator<Item = u8>) -> bool {
    it.next() != it.next()
}
```

Run `clippy-driver --crate-type=lib --emit=metadata --error-format=json cursor.rs`.
The installed Clippy 0.1.99 with rustc 1.99.1 reported
`clippy::self_assignment` on line 2 and `clippy::eq_op` on line 3.
Both were errors. Neither suggested a replacement. Rust also issued a
`dead_code` warning on the assignment. The two calls to `next` drew
no finding. Each can advance the iterator.

Changing the assignment to `end = 2;` removed only the first Clippy
error. Changing the comparison to `end != 0` removed only the second.
Making both edits produced exit 0. This run used the installed release.
The source walkthrough above covers the December nightly.

## What Dylint runs

Trail of Bits published [Dylint 6.7.0](https://github.com/trailofbits/dylint/releases/tag/v6.7.0)
on 16 December 2026. The [changelog](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/CHANGELOG.md) covers the recent
changes to nightly support and shared builds. Distinguish three versions.

| Version | What it constrains |
| --- | --- |
| [`dylint` 6.7.0](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/dylint/Cargo.toml) | The crate declares Rust 1.98 as its minimum. |
| [Library protocol `0.1.0`](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/utils/linting/src/lib.rs#L231-L265) | The driver compares this exact string before calling the registration function. |
| [Library toolchain](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/docs/how_dylint_works.md) | The native library links against `rustc_driver`. The driver and checked project must work with that compiler. Matching protocol strings cannot make private compiler types compatible. |

The [workspace guide](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/README.md) shows `cargo dylint new`, library
discovery in `Cargo.toml` or `dylint.toml`, Git and path selection and
library-specific configuration. `cargo dylint --all` selects discovered
libraries. A library can register many rules. The guide also documents
a limit on conditional exceptions. `cfg_attr(dylint_lib = ...)` cannot
select a pre-expansion lint in time.

Follow a run through the source.

1. [Resolution](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/dylint/src/lib.rs#L240-L278) groups selected library
   paths by toolchain. The [driver builder](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/dylint/src/driver_builder/mod.rs)
   reuses a driver in that toolchain's directory or builds one with
   `rustc-dev` and `llvm-tools-preview`. It checks the cached driver's
   version and rebuilds on an older version or an unreadable response.
2. [The Cargo loop](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/dylint/src/lib.rs#L387-L447) issues a check or
   fix command per toolchain. It sets `RUSTUP_TOOLCHAIN`,
   `RUSTC_WORKSPACE_WRAPPER`, a target directory and `DYLINT_LIBS`
   containing the library paths. Two libraries on different nightlies
   can require two builds. One may fail if the project needs newer Rust.
3. [The driver](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/driver/src/lib.rs) loads native code with `libloading`.
   Its compiler callback chains prior registration, tracks environment
   and library dependencies and skips registration for nonprimary
   packages under `--no-deps`. It looks up `dylint_version` and
   `register_lints` and passes the compiler session and lint store to
   the latter. List mode compares the registered lints before and after.
   Loading precedes the version check. Only run libraries you trust.

In the shared build discussion, [dblock identified repeated compilation
across worktrees](https://github.com/trailofbits/dylint/pull/2179#issuecomment-6965272487)
as the observed problem. Loading a different revision was a prospective
risk. [Samuel Moelius agreed to separate the changes](https://github.com/trailofbits/dylint/pull/2179#issuecomment-6966457368).
The [6.5.0 release notes](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/CHANGELOG.md#650) record both the optional
shared directory and partitioning by source identity. Alunan can check the proposed
defaults without compiling a separate driver.

## Rules worth adapting

### Trail of Bits links the two writes

The [general library](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/src/lib.rs)
registers both rules below. Its [toolchain file](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/rust-toolchain.toml)
pins nightly-2026-11-12.

[`basic_dead_store`](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/basic_dead_store/src/lib.rs)
registers a late pass. For a path in an indexed assignment it records
the debug representation of the resolution, integer index and assignment
span. A repeated pair gets a warning with help at the original assignment.
Another use of that array clears its entries. See the [read and call
counterexamples](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/basic_dead_store/ui/main.rs) and
[two-site output](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/basic_dead_store/ui/main.stderr).

The pass handles literal indices only. Its visitor has no branch state.
By inspection, two arms that each write `a[0]` can look like successive
writes if the walk sees no other use of `a`. I did not run that Rust
case. Alunan's [`prefix`](../../examples/websocket/src/frames.alu)
writes `head[1]` in three exclusive branches. Require adjacent statements
in the same block and literal values. That misses a real overwrite
separated by an unrelated statement, but needs no alias or path analysis.

The same collection's [`non_local_effect_before_unhandled_error`](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/non_local_effect_before_unhandled_error/src/lib.rs)
queries optimized mid-level intermediate representation, or MIR. It
finds callees that can change external state before an error, then
[works backwards through the caller](https://github.com/trailofbits/dylint/blob/6b20b33e7dec6b0927b4db965b7c431e26d99d0d/examples/general/non_local_effect_before_unhandled_error/src/unhandled_error.rs)
to find unhandled results. It can label the call, the write and the error.
The authors document exponential path search, a work limit, incorrect
loop handling and limited access to callee bodies. Defer this rule until
Alunan can relate a particular escaping write to a particular error
return and follow that result through the caller. A `needs` clause
cannot establish that order.

### Zed checks the cost of a proposed fix

Zed [registers project rules together](https://github.com/zed-industries/zed/blob/729ff577c89b4a54253cd8cde5fa253e7a0c6c88/tooling/lints/src/lib.rs) and
[pins nightly-2026-03-21](https://github.com/zed-industries/zed/blob/729ff577c89b4a54253cd8cde5fa253e7a0c6c88/tooling/lints/rust-toolchain.toml). In the August
[review of `map_lookup_then_insert`](https://github.com/zed-industries/zed/pull/62681#issuecomment-5306729048),
Zed member MrSubidubi asked what Clippy missed. [Miguel Raz compared both tools
on the same fixture](https://github.com/zed-industries/zed/pull/62681#issuecomment-5308236996).
Clippy caught the `contains_key` case. Zed [excludes that overlap](https://github.com/zed-industries/zed/blob/729ff577c89b4a54253cd8cde5fa253e7a0c6c88/tooling/lints/src/map_lookup_then_insert.rs)
and follows lookups through immutable aliases and selected conversions
resolved by definition. It warns that `entry(key.clone())` can clone
on every hit when the old code cloned only on a miss. For Alunan,
an analogous cost is a newly inserted `?` skipping the next write.
Name that consequence in the diagnostic.

Zed's [`blocking_io_on_foreground`](https://github.com/zed-industries/zed/blob/729ff577c89b4a54253cd8cde5fa253e7a0c6c88/tooling/lints/src/blocking_io_on_foreground.rs)
checks synchronous GPUI parameters or direct render context against
known operations. The [tests](https://github.com/zed-industries/zed/blob/729ff577c89b4a54253cd8cde5fa253e7a0c6c88/tooling/lints/ui/blocking_io_on_foreground.rs)
include a closure that could run in the background. The parameter search stops at closures.
The method fallback compares short receiver and method names, so an
unrelated `Receiver.recv_timeout` can match by inspection. Alunan
already checks [execution restrictions](../../src/adr_0081_execution_restrictions.rs).
Use `forbids Stall` where that guarantee belongs in a signature.
A project would need a separate definition of foreground execution.

### Bitwarden separates recognition from replacement

Bitwarden's [SDK library](https://github.com/bitwarden/sdk-internal/blob/beaccb02d0cd669caff535ecce32898bb6255d48/support/lints/src/lib.rs) [pins nightly-2026-05-28](https://github.com/bitwarden/sdk-internal/blob/beaccb02d0cd669caff535ecce32898bb6255d48/support/lints/rust-toolchain.toml).
Its [November maintenance history](https://github.com/bitwarden/sdk-internal/commits/beaccb02d0cd669caff535ecce32898bb6255d48/support/lints)
includes dependency updates. [`tracing_instrument`](https://github.com/bitwarden/sdk-internal/blob/beaccb02d0cd669caff535ecce32898bb6255d48/support/lints/tracing_instrument/src/lib.rs)
walks the macro backtrace and checks the defining crate, so renaming
an import cannot hide the attribute. The preferred wrapper omits
arguments by default. A simple path swap can receive a suggestion.
With `skip(...)` the author must decide which fields to include, so
the rule gives help only. The [tests compile actual attributes](https://github.com/bitwarden/sdk-internal/blob/beaccb02d0cd669caff535ecce32898bb6255d48/support/lints/tracing_instrument/ui/main.rs).
Use that distinction when a discarded error could be propagated,
handled locally or ignored on purpose.

For historical comparison, ink! [registered](https://github.com/use-ink/ink/blob/08083f6a277263332edfcc6ce82f3456b4f64adf/linting/extra/src/lib.rs)
[`non_fallible_api`](https://github.com/use-ink/ink/blob/08083f6a277263332edfcc6ce82f3456b4f64adf/linting/extra/src/non_fallible_api.rs) to recommend
fallible storage methods when encoded values could exceed a buffer.
Its [maintainers announced the end of active maintenance](https://github.com/use-ink/ink/blob/08083f6a277263332edfcc6ce82f3456b4f64adf/README.md)
in January 2026. Treat it as a design example. I inspected these projects'
source and fixtures without building their pinned Rust toolchains.

## What Alunan needs to retain

Search the [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
for `Simple` and the [syntax types](../../src/adr_0062_parser_architecture/mod.rs)
for `Statement` and `Kind`. Follow `statements` and `expr_with_type`
in [lowering](../../src/adr_0036_compiler_architecture/lower.rs).
The syntax has spans, the distinction between `=` and `+=`, and a
discard flag. Lowering has the binding, checked type and operation.
ADR 0229's four-byte record only covers discard sites. Keep the additional
facts inside the compiler.

* For each bare `Kind::Name` use the binding `LocalId` returned by
  `lookup`. A mutable read emits `Op::Copy` because a later argument
  can change a captured counter. Comparing the resulting temporary IDs
  would miss `end != end`. Keep the two source spans and the binding
  IDs for that comparison. Do not equate distinct bindings that happen
  to hold the same value.
* In the indexed `Statement::Store` case, lowering checks a mutable
  `Ty::ByteArray`, a `usize` index and a `u8` value. Keep the resolved
  array ID, target span and the literal index and value from `Kind::Constant`.
  Compare only with the immediately previous statement in this invocation
  of `statements`. Start fresh for each nested block. A comment alone
  does not separate statements.
* For `Statement::Eval` retain the explicit flag and type after `?`
  once [`check_statement`](../../src/adr_0010_discard.rs) succeeds.
  Source text determines whether an edit loses a comment. Use the
  [original file mapping](../../src/adr_0007_explicit_effects/sources.rs)
  for labels. [Erasure](../../src/adr_0036_compiler_architecture/mod.rs)
  is too late to recover the source forms.

Collect candidates only for lint runs. Drop them on any failure through
[`plan.execute`](../../src/adr_0058_tooling_defaults.rs). The compiler
already rejects unused non-`Unit` expression statements, abandoned owners,
[missing or duplicate match arms](../../src/adr_0020_pattern_matching.rs)
and [unproved byte bounds](../../src/adr_0041_indexing_and_arithmetic.rs).
A lint exception cannot repair any of those programs.

## Proposed diagnostics and acceptance tests

Use ADR 0229's rule IDs, levels and expectation semantics. Each warning
should state what the compiler knows. Keep guesses about intent out of
the edit. When the second store targets byte zero in the header
program, report both writes.

```text
warn[alunan/overwritten_byte] header.alu:8:5
    head[0] = 2u8;
    ^^^^^^^ this replaces byte 0 before any read
    head[0] = 129u8;
    ^^^^^^^ previous write at header.alu:7:5
help check whether the second write should target a different index
```

The following fixes assume the intent of the example. Only the last
default rule offers replacement text.

| Priority and ID under `alunan/` | Report and example repair | Must stay quiet |
| --- | --- | --- |
| First, `self_comparison` | For two bare reads of one integer binding, `==`, `<=` and `>=` are true. The operators `!=`, `<` and `>` give false. Include Boolean equality and inequality. Point at the second operand and relate the first. Restore `end != n`. | `end != n` even when both hold zero, `x != x` on floats, two calls, two indexed reads. |
| First, `self_assignment` | For a plain store from a bare name to the same mutable local of type `Bool`, `u8`, `usize`, `u32`, `u64` or `i64`, label the right name and relate the destination. Say that `end` keeps its old value. Restore `end = n;`. | `end = n;`, `end += end;` with a proved bound, field writes, dereferences and captures. |
| Next, `overwritten_byte` | For the adjacent literal stores above, restore `head[1] = 2u8;`. For three writes to one slot, report the second and third against their immediate predecessors. | A different array or index, a variable index, an intervening read, a computed value such as `head[0]`, or separate branches. |
| Already proposed, `redundant_discard` | Label `discard` on a terminated explicit discard of `Unit`. For `discard log();` show `log();` if deleting the keyword and horizontal space leaves a valid direct call. With a comment in the gap give no edit. | A bare call, a tail expression or `discard Writer.send(data)?;` when the success value is `usize`. |
| Off, `discarded_result` | Label an explicit discard whose checked value is still a `Result`. In a compatible function, `discard Writer.send(data)?;` propagates failure and can skip the next send. Offer handling advice only. | A matched result or a propagated send whose remaining type is `usize`. |

### How often would a discard rule fire?

```sh
git grep -n -w discard f1e7893 -- 'examples/*.alu' 'src/*.alu'
```

The search finds 13 statements. Five call `Stderr.line(message)` inside
`fail`. In the [WebSocket command](../../examples/websocket/src/bin/command/mod.alu),
the caller gets the original failure status even if printing it fails.
[Stream](../../examples/stream.alu), [grep](../../examples/grep.alu),
[capture](../../examples/capture.alu) and [line](../../examples/line.alu)
return 2 in that case. A blanket warning for discarded results would
flag all five. A team that needs a reason at each site can enable the
[diagnostic rule](../adr/0229-extensible-lints.md#write-a-rule).

Text search alone overcounts discarded results. The
[file reader](../../examples/file-reader/src/lib.alu) propagates the error from
`checkedAdd` with `?` and discards the successful sum. The lint needs
the type after propagation.

### Tests that distinguish the rules

1. Run each header mutation independently and the combined mutation.
   Assert exact IDs, counts, original file and both operand or target
   ranges, no edits for the three new rules and exit 0 for warnings.
   Repair one of the two combined mistakes. Only its warning should go
   away. Promote the remaining ID to `deny` and require exit 1.
2. Keep the byte index fixed and replace the second value with `head[0]`.
   The read makes the first store matter. Split the two literal stores
   into opposite arms and check that neither warns. Then move them back
   together and require the second target as the primary label.
3. Replace `log` with a `Unit` operation that increments a counter.
   Apply the displayed cleanup in a test copy and require exactly one
   increment before and after. Insert a comment before the call and
   require the warning without an edit. In the [writer fixture](../../tests/programs/explicit-discard.alu),
   enable `discarded_result` and expect one finding. Verify the failed
   first send stops after one call with `?` and reaches two without it.
4. Mutate the implementation in tests. Comparing temporary IDs must lose
   the mutable comparison case. Carrying a pending store across arms must fail
   the opposite-arm case. Testing the pre-`?` type must overreport the
   writer case. Replacing the warning with an automatic `?` must fail
   the call-count test.
5. Put a bad index beside a self-assignment. Require the same bounds
   error under `check`, `build`, `run` and `lint` with no lint output.
   Repeat with a missing effect and an unfulfilled required proof.
   Keep the compiler diagnostic and exit status in each case.
