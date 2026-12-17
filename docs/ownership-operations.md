# Ownership in the typed graph

Why can `send` return a view of `a` from a match arm but only print
`part` inside that arm? Start with [branch-owner.alu](../tests/programs/branch-owner.alu).

```sh
rg -n 'local|part|a.bytes|free|return' tests/programs/branch-owner.alu
rg -n 'Op::CheckEscape|Op::BufferView|Op::Free' src
cargo test --locked ownership_model_inventory
```

The arm creates `local`. Its subslice `part` borrows that array.
[Lowering](../src/adr_0036_compiler_architecture/lower.rs) emits
`CheckEscape` for the arm's result and the array about to leave scope.
[Loan analysis](../src/adr_0060_loan_analysis.rs) follows the result to
its owner. Replacing `a.bytes()` with `&part[0..1]` fails at the arm.
With `a.bytes()`, `send` can read the view after the match and before
it frees `a`. Neither engine needs a lifetime check.

## How to trace a variant

The [inventory](../src/adr_0036_compiler_architecture/inventory.rs)
names a source file for every operation and exit in
[the graph](../src/adr_0059_compiler_data.rs). Search for the variant
name there, then for `Op::Name` or `Exit::Name` in `src`. The two
exhaustive matches make a new variant a test compilation error until
it has a source case.

The test loads 30 distinct sources with their imports. It finds each
of the 96 operations and five exits before erasure. It checks that
the 19 proof operations disappear, that `Comptime` becomes a constant
and that each other listed variant keeps its function and source spans
in its example. Local numbers can change. This checks which instructions
reach the engines. It cannot tell whether a particular input executes
an instruction or whether lowering chose the right operands. See the [roadmap](ownership-correctness.md)
for independent predictions of verdicts, traces and output.

Follow [compile_observed](../src/adr_0036_compiler_architecture/mod.rs)
in pass order. [Moves](../src/adr_0013_moves_and_copies.rs) track uses
after a take. [Cleanup](../src/adr_0014_explicit_cleanup.rs) tracks the
set of bindings that owe a release. In loan analysis, `view_inputs`
finds reads and `transfer` follows storage through aliases, records
conflicts and checks later uses. [Field permissions](../src/adr_0023_mixed_field_borrows.rs)
and [range proofs](../src/adr_0055_disjoint_borrows.rs) distinguish
accesses to independent storage.

The tables name the lowering module under
[lower](../src/adr_0036_compiler_architecture/lower), or `lower.rs` for
the main file. The last two columns describe the
[interpreter](../src/adr_0036_compiler_architecture/interpret.rs) and
[generated C](../src/adr_0039_native_backend/mod.rs) after
[erasure](../src/adr_0032_compile_time_enforcement.rs).

## Owners and borrowed storage

| Operations | Lowering and check | Interpreter | Generated C |
| --- | --- | --- | --- |
| `EmptyBuffer`, `MoveBuffer`, `BufferView` | `lower.rs` creates one obligation even for an empty buffer. Moving consumes the binding. A later view use prevents the move. | Initialize a header, take it from a slot or refer to the slot and range. | Initialize a header, pass its address or save data and length. |
| `Clear`, `Swap`, `Append` | `lower.rs` and `buffers.rs` require live, writable destinations. Check loans on each destination, the append source and the allocator identity for growth. | Clear length, exchange values or restore the destination after either append outcome. | Set length to zero, exchange headers or call `append` with an optional allocator. |
| `Free` | [Release::operation](../src/adr_0052_defer.rs) emits the final transfer. Check the owner, allocator and last view use. | Take the buffer and free its block through the allocator. | Call `release` on the header and allocator. |
| `FixedArena`, `OpenArena`, `Reset` | `lower.rs` and `arenas.rs` scope the allocator identity to the pool. Check outstanding owners at scope end before reset. | Create a fixed pool, refer to its slot and reset the pool. | Reserve storage, construct an allocator over it and call `arena_reset`. |
| `Copy`, `Take` | `lower.rs` selects the operation by type and use. Even a graph copy can transfer an owned result. A receiver borrow keeps the original live. | Copy a value, save a receiver slot or extract the owner. | Forward a value or address. Static checks prevent reuse after transfer. |
| `Record`, `Field` | `lower.rs` and `records.rs` assemble and split structs and owning pairs. Each owned field transfers once. The last extraction retires the record. | Store field values and take owned fields by index. | Initialize a struct and project fields, taking a buffer field's address. |
| `LendFields`, `FieldAddress`, `FieldView`, `StoreField` | `records.rs` checks the permitted fields. Track the selected field through a borrow and reject overlapping writes. | Keep slot and field indices, read a range or update the field. | Pass field pointers, form a byte view or assign the field. |
| `Array`, `Slice`, `ByteRef`, `LoadRef`, `StoreRef`, `Store` | `lower.rs` and `bytes.rs` distinguish a fresh array copy from a view. Check bounds, write permission and overlap. Reference loads and stores also handle fields. | Fill or copy bytes, derive a subview, read or write its backing slot. | Fill or copy storage, offset the pointer, dereference or index it. |
| `Pair`, `Part` | `lower.rs` and `slices.rs` preserve the sources and length contracts of returned slices. Result pairs also use these operations. | Save or project ranges or result values. | Construct or project the two components. |
| `Bytes`, `Len`, `Index`, `GetByte` | `lower.rs` distinguishes a literal from a read of live storage. Prove an index in bounds or use the fallible lookup. | Read literal bytes, length or an element from the selected value. | Use a literal, length, indexed load or `get_byte`. |
| `NoView`, `IsSome`, `SliceText`, `FindText`, `Utf8`, `Utf8Offset`, `Utf8Incomplete` | `lower.rs` retains the source loan through a successful view. Search borrows the result from the haystack. Error details are scalars. | Validate boundaries or encoding, search and return a subview, absence or error. | Call text helpers and inspect the optional pointer or error fields. |
| `SliceLiteral` | `lower.rs` checks text views or records that implement `Copy`. Loan analysis follows the input views. | Save the frame base and element slots. | Build a temporary array and length. An empty slice uses a null pointer and length zero. |
| `Concat` | `buffers.rs` checks the text parts and allocator. Success creates a new owner. | Resolve the source slots and allocate through `Buffer::concat`. | Pass the views and allocator to `concat_text`. |

## Results, effects and control flow

| Operations or exits | Lowering and check | Interpreter | Generated C |
| --- | --- | --- | --- |
| `Ok`, `Failure`, `IsCase`, `Payload`, `ReadSuccess` | `lower.rs` and `matching.rs` distinguish inspection from transfer. In [recovery-value](../tests/programs/recovery-value.alu) reading the count leaves the result available for `?`. | Inspect a tag, copy a scalar or view, borrow a receiver or take the owner. | Construct and test a tagged result, then project its value, field or address. |
| `EnumError` | [A named value](adr/0160-enum-causes.md) keeps its declaration when used as a cause. | Pair the variant with its error family. | Copy the ordinal and supply the family tag. |
| `ScalarError`, `WrapError`, `Recovery`, `PairError`, `UnwrapError` | `errors.rs` and `matching.rs` distinguish a reason from a retry owner. Cleanup follows the owner through wrapping, combining and extraction. | Save causes and move owned fields into or out of a failure. | Populate and project the error, cause and payload fields. |
| `Comptime` | `lower.rs` checks the effect set and literal inputs. [Evaluation](../src/adr_0003_compile_time_evaluation.rs) folds the call after proof erasure. No owner crosses the call. | Read a scalar constant. | Emit the constant. |
| `Call` | `lower.rs` checks arguments and captures. [Bound byte views](adr/0088-bound-callbacks.md#local-byte-views) stay live through the call. Cleanup transfers consuming arguments. Loans follow the signature's return sources. | Enter a frame, transfer arguments or dispatch through a provider. | Pass arguments and providers to a function, tail call or callback. |
| `Rust` | [Lowering](../src/adr_0036_compiler_architecture/lower/rust.rs) checks arguments against the imported signature. The [checksum](../examples/rust-checksum/src/main.alu) lends bytes for the call. | Requires native execution. | Call the generated entry, pass a visitor and its context or release a foreign owner. |
| `Read`, `Write` | `lower.rs` checks exclusive access to input storage and a live output view. The input count must satisfy the read contract. | Dispatch to the input or output service. | Call the host with its context and view. |
| `MatchesPath`, `OpenFile`, `LendFile`, `FileAppend`, `CloseFile` | `lower.rs` and `append.rs` check path and data loans, policy, grant and owner. Close consumes the file even on failure. | Match bytes, open a handle, lend it for append and take it for close. | Check a raw path, open the file and call its writer or close function. |
| `FileRead` | `append.rs` requires the read effect and exclusive access to the file and destination. [The caller](../tests/read-file.alu) uses the returned count to slice the buffer. | Reject a count beyond the destination. | Pass the mutable view to the reader callback. |
| `FileAppendSome`, `SyncFile` | [The writer](../tests/sync-file.alu) needs separate append and sync effects. It retains the obligation to close after either failure. | Check short-write progress and map sync errors. | Call `append_some` or `sync_file` on the borrowed file. |
| `SetInfoExit`, `IsInfoExit`, `PanicCode` | `lower.rs` and `raises.rs` distinguish panic and raise. Cleanup follows the selected edge. The code carries no owner. | Save and inspect a fault and its code. | Set or test the exit tag and read the code. |
| `Jump`, `Branch` | `lower.rs` connects blocks. Reaching edges must agree on owners. Loans keep the guards that distinguish alternatives. | Select the next block. | Jump to a label directly or after a test. |
| `Propagate` | `lower.rs` splits `?`. Failure keeps the original result. Success transfers its payload to the destination. | Inspect the result and fill the success slot only on success. | Jump on error, otherwise project the payload and jump to success. |
| `Return` | `lower.rs` emits scheduled cleanup. Transfer the returned owner, check returned loans and require no other owner. | Take the owner or copy the return value. | Return the value, dereferencing a buffer header. |
| `Abort`, `Diverge` | `lower.rs` ends the path. A permanent call must transfer or release all owners. Direct abort skips cleanup. | Stop execution. Reaching the exit after a returning call is impossible. | Terminate the process or emit a nonreturning call with no successor. |

The remaining operations compute values and guards. `Constant`, `Not`,
`Binary`, `FloatBinary`, `CheckedAdd` and `WrappingAdd` use scalar
operands. [Unsigned operations](../tests/programs/unsigned-bits.alu)
use `Bits` for logic, shifts and rotation, and `Convert` for widening
and low-byte extraction. Both engines use the target width. The checker
requires a shift count below that width. Rotation wraps the count.
`Inject` and `IsMember` construct and inspect a scalar union.
The move check still applies to a tag read. Both engines use values
and tags for these operations.

## What disappears

Neither engine executes the following instructions.

| Proof operations | Where the compiler uses them |
| --- | --- |
| `CheckLive`, `ReserveRelease`, `CheckCallbackExit` | `lower.rs` marks a required use, scheduled release or possible callback exit. Cleanup checks liveness and coverage before a raise can skip a release. |
| `CheckEscape`, `BorrowPlace` | `lower.rs` marks the end of a branch. `records.rs` marks a held place. Loan analysis checks the origin and conflicts. |
| `EndAllocator`, `EndGrant` | `arenas.rs` and `append.rs` mark scope boundaries. Cleanup rejects owners tied to the ending identity. |
| `ForgetField`, `ForgetCounter` | `records.rs` and `lower.rs` invalidate facts about fields or counters that a call or capture can change. |
| `CheckRead`, `SnapshotLimit`, `BoundLength`, `AssumeLimit`, `CheckLimit` | `lower.rs` and `slices.rs` record counts, lengths and promises for the [constraint checker](../src/adr_0061_constraint_checking.rs). |
| `BoundLiteral`, `BoundCall` | [Pure function expansion](../src/adr_0044_pure_functions.rs) supplies constants and helper bounds to the checker. |
| `CheckProgress`, `CheckDecrease` | [Termination](../src/adr_0045_termination.rs) records loop and recursive steps for the checker. |
| `CheckPredicate` | [Refinements](../src/adr_0034_general_refinements.rs) check a source predicate, including [path policies](../src/adr_0033_checked_paths.rs). |

Erasure also rewrites some ordinary instructions. It redirects copies
of a directory grant to the original directory. A proven path skips
the predicate and still opens the file. A redundant predicate call
can become true, or a direct guard and its branch can become one jump.
Erasure remaps remaining locals, including handler captures. A shared
storage selection keeps a view. An exclusive selection keeps the
address needed to change the original header.
