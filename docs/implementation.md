# Compiler implementation checklist

Start with the [build and run commands](../README.md#run-the-grep-matcher).
Run `cargo test --locked` from the repository root. If CMake is missing
and you have uv, prefix the Cargo command with `uv run --no-project --with cmake`.

## Check and run grep

- [x] Parse the [runnable matcher](../examples/line.alu) directly from source.
      A test compares `Output`, `report` and `matches` with [the pilot](../examples/grep.alu).
- [x] Define `Output`, `Terminal` and `BrokenPipe` in Alunan. [Test handler
      selection](../src/adr_0001_typed_effects/tests.rs) through helpers, nested
      scopes and multiple operations. Check every method and its requirements.
- [x] [Capture output in Alunan](../examples/capture.alu) with a borrowed byte
      array and counter. [Check](../src/adr_0063_stateful_handlers/tests.rs)
      nested requests, exclusive access, capacity errors and stale index bounds.
- [x] Generate the parser with LALRPOP. [Test semicolons, tail expressions
      and recovery](../src/adr_0062_parser_architecture/tests.rs). Reject
      the whole file if the lexer or parser recorded an error.
- [x] Check function arguments, return values and declared effects before execution.
      Reject an undeclared write even in a helper or an unreachable branch.
- [x] Check [allocation effects](../src/adr_0004_allocation/tests.rs) across
      helpers and handlers. Reject requests through the wrong allocator.
- [x] Reject five unsafe edits to the scan loop. Check the index, subtraction,
      addition and counter increments against the guards that reach them.
- [x] Substitute an in-memory writer and a failing writer. Verify that `?`
      skips the second write and `discard` allows it.
- [x] Run the [compiler tests](../src/adr_0036_compiler_architecture/tests.rs)
      and [command tests](../tests/cli.rs) in debug and release builds.

Both commands call [compile](../src/adr_0036_compiler_architecture/mod.rs).
The [lexer](../src/adr_0062_parser_architecture/lexer.rs) supplies tokens
to the [generated parser](../src/adr_0062_parser_architecture/grammar.lalrpop).
[Signature resolution](../src/adr_0036_compiler_architecture/resolve.rs)
checks type and effect names. [Lowering](../src/adr_0036_compiler_architecture/lower.rs) checks
types and effects and builds a control-flow graph for each function.
The arithmetic checker and [interpreter](../src/adr_0036_compiler_architecture/interpret.rs)
read that same graph.

## Stream input

- [x] Run [the streaming matcher](../examples/stream.alu) once per stream.
      Borrow a fixed array across a helper and an input handler. Check the
      returned count against the destination length.
- [x] [Test](../src/adr_0064_streaming_input/tests.rs) matches split across
      short reads, a final line without a newline, read and write failures,
      and a stateful replacement for stdin. Reject overlapping mutable
      arguments and out-of-bounds slices.
- [x] Require `Stall` for the stream loop and propagate it through calls.

The [runner](../src/adr_0000_first_compiler.rs) selects the input protocol
by signature. It calls the streaming entry once with a pattern and
an optional system allocator. For the two-argument `main` or a standalone
`report(Bytes, Bytes) -> Result<Bool, WriteError>`, Rust supplies one line
at a time.
Rust allocates the interpreter frames and their arrays outside Alunan's
effect checks. Exit status is 0 for a match, 1 for no match and 2 for an error.

## Grow split lines

- [x] Borrow complete lines from the read buffer. Grow partial lines with
      [`appendGrowing`](../src/adr_0004_allocation.rs) and reuse capacity.
      Verify zero requests on complete lines and match beyond 1 MiB.
- [x] Pass allocator identities through generic functions and handler
      captures. Require `Alloc<A>` and `Free<A>` for growth.
- [x] [Lower cleanup](../src/adr_0036_compiler_architecture/lower/buffers.rs)
      at block exits, returns and `?`. Reject leaked and double-freed owners.
      Count releases after read, allocation and write failures.

## Next milestones

- [ ] Check a callback with and without an `Output` requirement.
- [ ] Support type parameters on effects.
- [ ] Track borrows, moves and outstanding owners on the graph. Reject a
      buffer clear while a later write still needs its bytes.
- [ ] Run [the complete pilot](../examples/grep.alu) against the
      [grep cases](grep.md), including the million-byte prefix.
- [ ] Compare incremental and clean checks after the same edit.
- [ ] Emit C11 and compare native output and exit status with the interpreter.

## Find a decision in Rust

Search for the ADR number, for example `rg -n 'adr_0041' src`.
[main.rs](../src/main.rs) declares one module per record and gives frequently
used modules short names. Follow the alias to find callers.

A linked module has code or tests. Its row names the subset covered.
An inline module holds the ADR text only. **Planned** means the decision
is accepted and awaits implementation. **Proposed** means the design is
still open. **Principle** identifies a rule that guides other modules.

When adding an ADR, add its module and row together. When implementing it,
move the inline module to its own file or directory, link it here and
add a behavior test. Check off only the behavior the test demonstrates.

| Decision | Rust module | Coverage |
| --- | --- | --- |
| [0000. First compiler](adr/0000-first-compiler.md) | [`adr_0000_first_compiler`](../src/adr_0000_first_compiler.rs) | Selects the stream or line entry point by signature. |
| [0001. Typed effects](adr/0001-typed-effects.md) | [`adr_0001_typed_effects`](../src/adr_0001_typed_effects/mod.rs) | Source effects, named handlers and `handle … with`. Generic callbacks remain open. |
| [0002. Definition identity](adr/0002-definition-identity.md) | `adr_0002_definition_identity` | Proposed |
| [0003. Compile-time evaluation](adr/0003-compile-time-evaluation.md) | `adr_0003_compile_time_evaluation` | Proposed |
| [0004. Allocation](adr/0004-allocation.md) | [`adr_0004_allocation`](../src/adr_0004_allocation.rs) | Fallible growth, capacity reuse and a host allocator. |
| [0005. Suspension](adr/0005-suspension.md) | `adr_0005_suspension` | Planned |
| [0006. Traits and effects](adr/0006-traits-and-effects.md) | `adr_0006_traits_and_effects` | Planned |
| [0007. Explicit effects](adr/0007-explicit-effects.md) | [`adr_0007_explicit_effects`](../src/adr_0007_explicit_effects.rs) | Checks effect requirements on requests, calls and handler installations. |
| [0008. Source readability](adr/0008-source-readability.md) | `adr_0008_source_readability` | Principle. Search the module names and source declarations. |
| [0009. Recoverable errors](adr/0009-recoverable-errors.md) | [`adr_0009_recoverable_errors`](../src/adr_0009_recoverable_errors.rs) | Checks error inclusion at each `?`. |
| [0010. Unused return values](adr/0010-discard.md) | [`adr_0010_discard`](../src/adr_0010_discard.rs) | Requires explicit discard for unused non-unit expression statements. |
| [0011. Memory safety](adr/0011-memory-safety.md) | `adr_0011_memory_safety` | Planned |
| [0012. Ownership](adr/0012-ownership.md) | [`adr_0012_ownership`](../src/adr_0012_ownership.rs) | Checks shared and exclusive byte arguments for the duration of a call. |
| [0013. Moves and copies](adr/0013-moves-and-copies.md) | [`adr_0013_moves_and_copies`](../src/adr_0013_moves_and_copies.rs) | Requires `move` for buffer release. General ownership transfers remain open. |
| [0014. Explicit cleanup](adr/0014-explicit-cleanup.md) | [`adr_0014_explicit_cleanup`](../src/adr_0014_explicit_cleanup.rs) | Checks local buffer owners on every control-flow edge. |
| [0015. Chained cleanup](adr/0015-chained-cleanup.md) | `adr_0015_chained_cleanup` | Proposed |
| [0016. Typed blocks](adr/0016-typed-blocks.md) | `adr_0016_typed_blocks` | Planned |
| [0017. Union types](adr/0017-union-types.md) | [`adr_0017_union_types`](../src/adr_0017_union_types.rs) | Unions of ReadError, WriteError, OutOfMemory and Full. |
| [0018. Work and cleanup results](adr/0018-finish.md) | `adr_0018_finish` | Planned |
| [0019. Ownership after cleanup](adr/0019-cleanup-ownership.md) | `adr_0019_cleanup_ownership` | Planned |
| [0020. Pattern matching](adr/0020-pattern-matching.md) | `adr_0020_pattern_matching` | Planned |
| [0021. Typed remainders](adr/0021-typed-remainders.md) | `adr_0021_typed_remainders` | Planned |
| [0022. Receiver fields](adr/0022-receiver-fields.md) | `adr_0022_receiver_fields` | Planned |
| [0023. Mixed field borrows](adr/0023-mixed-field-borrows.md) | `adr_0023_mixed_field_borrows` | Planned |
| [0024. Permission aliases and lifetimes](adr/0024-permission-aliases.md) | `adr_0024_permission_aliases` | Planned |
| [0025. Bytes and text](adr/0025-bytes-and-text.md) | [`adr_0025_bytes_and_text`](../src/adr_0025_bytes_and_text.rs) | Byte literals, raw lines, lengths, indexing and array slices. No text conversion yet. |
| [0026. Owned strings](adr/0026-owned-strings.md) | `adr_0026_owned_strings` | Planned |
| [0027. Allocator identity](adr/0027-allocator-identity.md) | [`adr_0027_allocator_identity`](../src/adr_0027_allocator_identity.rs) | Infers allocator identities at calls and handler installations. Local arenas remain open. |
| [0028. Resource effects](adr/0028-resource-effects.md) | [`adr_0028_resource_effects`](../src/adr_0028_resource_effects.rs) | Checks bare and indexed Alloc and Free. Reset remains open. |
| [0029. Scoped file I/O](adr/0029-scoped-io.md) | `adr_0029_scoped_io` | Planned |
| [0030. Generic scopes](adr/0030-generic-scopes.md) | `adr_0030_generic_scopes` | Planned |
| [0031. Grant identity](adr/0031-grant-identity.md) | `adr_0031_grant_identity` | Planned |
| [0032. Compile-time enforcement](adr/0032-compile-time-enforcement.md) | `adr_0032_compile_time_enforcement` | Principle. See the [static index checks](../src/adr_0041_indexing_and_arithmetic.rs). |
| [0033. Checked paths](adr/0033-checked-paths.md) | `adr_0033_checked_paths` | Planned |
| [0034. General refinements](adr/0034-general-refinements.md) | [`adr_0034_general_refinements`](../src/adr_0034_general_refinements.rs) | Resolves the [read bound](adr/0064-streaming-input.md) by parameter position. General predicates remain open. |
| [0035. Library policies](adr/0035-library-policies.md) | `adr_0035_library_policies` | Principle. Library APIs still need a compiler implementation. |
| [0036. Compiler architecture](adr/0036-compiler-architecture.md) | [`adr_0036_compiler_architecture`](../src/adr_0036_compiler_architecture/mod.rs) | Parses source, checks it and interprets the typed graph. |
| [0037. Incremental compilation](adr/0037-incremental-compilation.md) | `adr_0037_incremental_compilation` | Planned |
| [0038. Cache lifetime](adr/0038-cache-lifetime.md) | `adr_0038_cache_lifetime` | Planned |
| [0039. Native backend](adr/0039-native-backend.md) | `adr_0039_native_backend` | Planned |
| [0040. Compiler distribution](adr/0040-compiler-distribution.md) | `adr_0040_compiler_distribution` | Planned |
| [0041. Indexing and arithmetic](adr/0041-indexing-and-arithmetic.md) | [`adr_0041_indexing_and_arithmetic`](../src/adr_0041_indexing_and_arithmetic.rs) | Checks indices for reads and writes, unsigned addition and subtraction. |
| [0042. Reusable indices](adr/0042-reusable-indices.md) | `adr_0042_reusable_indices` | Planned |
| [0043. Refinement aliases](adr/0043-refinement-aliases.md) | `adr_0043_refinement_aliases` | Planned |
| [0044. Pure functions in types](adr/0044-pure-functions.md) | `adr_0044_pure_functions` | Planned |
| [0045. Termination](adr/0045-termination.md) | [`adr_0045_termination`](../src/adr_0045_termination.rs) | Checks bounded counters and requires `Stall` on stream loops. Rejects recursion. |
| [0046. No normal return](adr/0046-never.md) | `adr_0046_never` | Planned |
| [0047. Process termination](adr/0047-abort.md) | `adr_0047_abort` | Planned |
| [0048. Panic recovery](adr/0048-panic-recovery.md) | `adr_0048_panic_recovery` | Planned |
| [0049. Typed raises](adr/0049-typed-raise.md) | `adr_0049_typed_raise` | Planned |
| [0050. Explicit propagation](adr/0050-explicit-propagation.md) | `adr_0050_explicit_propagation` | Planned |
| [0051. Cleanup on failure](adr/0051-error-cleanup.md) | `adr_0051_error_cleanup` | Planned |
| [0052. Cleanup on scope exit](adr/0052-defer.md) | [`adr_0052_defer`](../src/adr_0052_defer.rs) | Reserves the final move for Buffer.free at lexical scope exit. |
| [0053. Conditional borrows](adr/0053-conditional-borrows.md) | `adr_0053_conditional_borrows` | Planned |
| [0054. Borrow conditions](adr/0054-borrow-conditions.md) | `adr_0054_borrow_conditions` | Planned |
| [0055. Disjoint byte borrows](adr/0055-disjoint-borrows.md) | `adr_0055_disjoint_borrows` | Planned |
| [0056. Mutable slice results](adr/0056-slice-results.md) | `adr_0056_slice_results` | Planned |
| [0057. Contract diagnostics](adr/0057-contract-diagnostics.md) | [`adr_0057_contract_diagnostics`](../src/adr_0057_contract_diagnostics.rs) | Source spans for errors and related declarations. No inferred contracts yet. |
| [0058. Tooling defaults](adr/0058-tooling-defaults.md) | [`adr_0058_tooling_defaults`](../src/adr_0058_tooling_defaults.rs) | Both `check` and `run` require the same checks. No native build command yet. |
| [0059. Compiler data](adr/0059-compiler-data.md) | [`adr_0059_compiler_data`](../src/adr_0059_compiler_data.rs) | Typed arenas for locals and blocks, instructions and source spans. No query cache yet. |
| [0060. Loan analysis](adr/0060-loan-analysis.md) | `adr_0060_loan_analysis` | Planned |
| [0061. Constraint checking](adr/0061-constraint-checking.md) | [`adr_0061_constraint_checking`](../src/adr_0061_constraint_checking.rs) | Z3 checks arithmetic and fixed array bounds. A borrowed counter loses its old bounds after `handle`. |
| [0062. Parser architecture](adr/0062-parser-architecture.md) | [`adr_0062_parser_architecture`](../src/adr_0062_parser_architecture/mod.rs) | [Grammar](../src/adr_0062_parser_architecture/grammar.lalrpop) for the runnable matchers, byte offsets and error recovery. |
| [0063. Stateful handlers](adr/0063-stateful-handlers.md) | [`adr_0063_stateful_handlers`](../src/adr_0063_stateful_handlers/mod.rs) | Checks exclusive handler borrows of counters, arrays, buffers and allocators. General loan analysis remains open. |
| [0064. Streaming input](adr/0064-streaming-input.md) | [`adr_0064_streaming_input`](../src/adr_0064_streaming_input/mod.rs) | Host reads, error reporting and [stream tests](../src/adr_0064_streaming_input/tests.rs). Split lines now use the growable buffer. |
