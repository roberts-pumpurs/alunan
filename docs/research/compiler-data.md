# How should the Rust compiler store one function?

Why can `matches` read `pattern[i]`? If `report` lacks permission to
write, which part of `Output.line(line)?` should the compiler underline?

```sh
rg -n 'fn (matches|report)|i < pattern.len|pattern\[i\]|Output\.line' examples/grep.alu
```

Follow the left operand of `&&`. Only its true branch reaches the
read. In `report`, the call requests `Output`. The `?` propagates a
write error. They need separate locations even though they appear on
the same line.

[ADR 0036](../adr/0036-compiler-architecture.md) settles the crate
boundary and the shared graph. [ADR 0059](../adr/0059-compiler-data.md)
records the choices for the first implementation.

## One body, several questions

Give each function a table of locals and a table of blocks. A block
contains instructions and ends with a decision about where to go next.
Rust's [MIR](https://rustc-dev-guide.rust-lang.org/mir/index.html)
uses this structure. Its [borrow checker](https://rustc-dev-guide.rust-lang.org/borrow-check.html)
works on the resulting graph after the compiler has translated the
different ways to express control flow.

Here is a sketch of the storage. The Rust names inside the tables
describe what each module would supply.

```rust
type BlockId = Idx<Block>;
type LocalId = Idx<Local>;

struct Body {
    locals: Arena<Local>,
    blocks: Arena<Block>,
    entry: BlockId,
}

struct Block {
    instructions: Vec<Instruction>,
    end: Terminator,
}

enum Terminator {
    Branch { condition: LocalId, yes: BlockId, no: BlockId },
    Jump(BlockId),
    Return(LocalId),
}
```

For `report`, a call stores the Boolean from `matches` in a local.
One branch returns `Ok(false)`. The other requests a write and stores
its `Result` in another local. Testing the result tag produces the
next branch. Only the error path extracts the error. Both the checker
and the interpreter follow those same destinations.

Keep separate records for information that changes at different times.

| Record | Example | Who needs it |
| --- | --- | --- |
| Resolved signature | `report` accepts two byte views, returns `Result<Bool, WriteError>` and requires `Output`. | Callers and the body checker |
| Body | A request for `Output.line` precedes a branch on the result. | Checkers, interpreter and later the C emitter |
| Source locations | The request maps to the call. The branch and early return both map to `?`. | Diagnostic renderer |
| Analysis results | A bound holds on a particular edge. A loan of `pending` stays live through the call to `report`. | The checks that use those facts |

## What goes in the type checker?

Start with concrete types and resolved names. For the one-line test,
the checker only needs to compare types and look up fixed effects.

```rust
enum Ty {
    Bool, U8, Usize, Unit, Bytes,
    Named(DeclId),
    Result(Box<Ty>, Box<Ty>),
}

struct Signature {
    params: Vec<Ty>,
    result: Ty,
    needs: Vec<EffectId>,
}

struct MissingEffect {
    function: DeclId,
    request: SiteId,
    required: EffectId,
}
```

In `report`, both parameters resolve to `Ty::Bytes`. Keep their
individual source locations. The [Rust compiler guide](https://rustc-dev-guide.rust-lang.org/ty.html)
explains why two occurrences can share one type. Represent
`WriteError` by its resolved declaration. Use the same effect ID
for the declaration of `Output`, the entry in `needs` and the request
in the body. Removing that entry produces a `MissingEffect`. Look
up the signature by function and the call by site to label both.

The stream needs more. Retain the allocator argument in `Alloc<A>`
and `Free<A>`. A single flag for all allocation would lose its identity.
Store the guarantee on `Input.read` as a condition on its successful
result. Refer to the destination parameter by its position in that
signature. At the call, substitute `chunk` for `into`. Only the success
edge of `?` gets the fact `n <= chunk.len()`.

A bound such as `i < pattern.len()` belongs to the path where it holds.
Writing `i` invalidates the old bound. Similarly, a move changes whether
a local still owns its value. Storing either answer on the type `usize`
or on the declaration of the local would give one answer for every
point in the function.

## Reuse typed tables

An arena here is a growable array owned by one function. Inserting a
block returns a small copyable index. A branch stores two indices
instead of borrowing two other blocks. This storage belongs to the
Rust compiler. It makes no allocation request in the Alunan program.

| Choice | How it handles the pilot | Assessment |
| --- | --- | --- |
| [la-arena](https://docs.rs/la-arena/0.3.1/la_arena/struct.Arena.html) | `Arena<Block>` returns `Idx<Block>`. An [ArenaMap](https://docs.rs/la-arena/0.3.1/la_arena/struct.ArenaMap.html) can hold an optional fact per block. | Start here. The element type distinguishes blocks from locals. |
| [cranelift-entity](https://docs.rs/cranelift-entity/latest/cranelift_entity/) | Define a key for each table. Use `PrimaryMap` for blocks and `SecondaryMap` for facts. | Prefer this if two tables of the same element type need distinct keys or we need its typed sets. |
| [index_vec](https://docs.rs/index_vec/latest/index_vec/) | Define distinct indices for ordinary vector operations and slices. | Useful when typed slices matter more than optional facts. |
| [slotmap](https://docs.rs/slotmap/latest/slotmap/) | Keys stay invalid after deletion and reuse of a slot. | Reconsider if we edit bodies in place. We currently replace an edited body as a unit. |

Two details affect correctness.

1. An unvisited block differs from a visited block with no proven
   bound. A [Cranelift secondary map](https://docs.rs/cranelift-entity/latest/cranelift_entity/struct.SecondaryMap.html)
   returns a default value for a missing key. Use `Option<bool>` in
   this experiment. [ArenaMap stores optional entries](https://docs.rs/la-arena/0.3.1/src/la_arena/map.rs.html)
   already. At a join, keep the bound only if every reachable incoming
   path establishes it.
2. The Rust type system rejects a local index used as a block index.
   Two functions can still both have block zero. Keep block IDs inside
   the body that created them. When a diagnostic leaves the checker,
   keep its function identity and source site. Reuse that site only
   while the corresponding body is valid. Never persist a bare index
   as a definition's identity.

The [index](https://docs.rs/la-arena/0.3.1/la_arena/struct.Idx.html)
uses a 32-bit number. Version 0.3.1 casts the table length to `u32`
when assigning the next index. Reject an oversized function before
an index can wrap. The experiment uses only three blocks.

## What else can we reuse?

- **Diagnostics.** Use [codespan-reporting](https://docs.rs/codespan-reporting/latest/codespan_reporting/diagnostic/struct.Label.html)
  to render primary and secondary byte ranges. Keep structured errors
  such as a missing effect separate from rendered text. Resolve sites
  against the current source when printing. [annotate-snippets](https://docs.rs/annotate-snippets/latest/annotate_snippets/)
  also renders snippets. We need only one renderer.
- **Incremental work.** Keep [Salsa](https://docs.rs/salsa/latest/salsa/)
  at the [function boundaries already tested](incremental-compilation.md).
  Its interned values can share repeated immutable types if copying
  becomes expensive. A query per instruction would track dependencies
  that disappear together whenever a function changes.
- **Flow through branches.** Start with a list of blocks to revisit when
  their input facts change. Rust's [dataflow guide](https://rustc-dev-guide.rust-lang.org/mir/dataflow.html)
  explains why some analyses need different answers on each outgoing
  edge. Derive successors from the terminator. [petgraph](https://docs.rs/petgraph/latest/petgraph/algo/index.html)
  offers algorithms for dominators and recursive groups if we need them.
  Storing a second set of branch destinations risks disagreement.
- **Refinements.** [ADR 0061](../adr/0061-constraint-checking.md)
  adopts the [Z3 Rust bindings](https://docs.rs/z3/latest/z3/). Ask whether
  the known facts allow a violation. Only an [unsatisfiable query](https://docs.rs/z3/latest/z3/enum.SatResult.html)
  proves safety under those facts. Keep solver objects out of the
  body. The [Rust prototype](borrow-constraints.md) tests proof limits
  and documents how it loads the native library.
- **Ownership.** [Polonius](https://docs.rs/polonius-engine/latest/polonius_engine/struct.AllFacts.html)
  takes facts about loans, points, moves and invalidations. We would
  still have to generate those facts, decide when [byte ranges conflict](../adr/0055-disjoint-borrows.md)
  and enforce [mandatory consumption](../adr/0014-explicit-cleanup.md).
  The [engine experiment](polonius.md) tests those limits.
  Importing Rust's own checker would also require [unstable compiler interfaces](https://doc.rust-lang.org/unstable-book/language-features/rustc-private.html).
- **Later needs.** [ena](https://docs.rs/ena/latest/ena/unify/index.html)
  supports merging inference variables and rolling back tentative choices.
  Start with direct type comparisons for the concrete pilot functions.
  Consider [rowan](https://docs.rs/rowan/latest/rowan/) when a formatter
  or editor needs a syntax tree that retains comments and whitespace.

## Reproduce the experiment

```sh
cd docs/research/compiler-data
cargo test --locked -- --nocapture
cargo tree --locked --edges normal,dev
```

The [probe](compiler-data/probe.rs) uses a hand-built fragment of
`matches` and finds byte ranges in the [pilot](../../examples/grep.alu)
by text search. It supplies the missing-effect diagnostic itself.
It tests storage and rendering. It cannot infer effects, parse Alunan
or prove the full loop safe.

With Rust 1.96.1 on arm64 macOS, four unit tests and one compile-fail
example passed.

- The read passed when only the true edge reached it. Sending both
  edges to the read exposed the missing bound. A separate Cranelift
  test kept the bound absent when the unguarded path arrived first.
- Rust rejected a local index used for a block with E0277. The first
  block indices of two separate functions compared equal.
- After removing `needs Output` in memory, the renderer marked the
  call at line 99, column 5 and the signature at line 94. Prepending
  `// café` moved both labels down one line. The underline excluded `?`.

In the [locked build](compiler-data/Cargo.lock), `la-arena` 0.3.1 had
zero transitive packages in the active Cargo tree. `cranelift-entity`
0.136.7 had five. `codespan-reporting` 0.13.1 with only its `std`
feature brought in `unicode-width`. These counts describe the active
dependencies. They do not predict compile time or binary size.

## Source ranges in the lowered graph

Run these commands from the repository root. Supply the compiler built
at `9ea3b1c` as the first argument to the comparison.

```sh
cargo test --locked --release --bin alunan source_site_cost -- --ignored --nocapture
cargo test --locked source_sites
cargo build --locked
python3 docs/research/pilot/locations.py /path/to/old/alunan target/debug/alunan
```

The [probe](../../src/adr_0059_compiler_data/sites.rs) lowered every
example and test program that reached the graph at `9ea3b1c`. It read
16,296 instruction and exit locations in block order across 1,026
functions. Each strategy builds a table for each function and reads
each location once. All strategies produced the same sum of start
and end offsets. Each ran 25 times in rotating order on arm64 macOS.

| Range reuse | Bytes for ranges and indices | Median microseconds |
| --- | ---: | ---: |
| None | 325,920 | 100 |
| Last entry | 267,712 | 126 |
| Last four | 258,192 | 135 |
| Last eight | 250,304 | 149 |
| Hash table per function | 246,176 | 495 |

These counts exclude the temporary hash map, spare capacity, allocator
metadata and table headers. The hash table saved another 4,128 bytes
over the eight-entry search and took 346 microseconds longer.

Actual lowering creates blocks before it knows their final exits.
Some provisional ranges survive in the table. The four-byte index fits
in existing padding. An instruction shrank from 128 to 112 bytes and
a block from 64 to 48. With a 24-byte header for each function, reusing
only the last entry took 265,088 bytes against 260,736 bytes inline.
Looking back eight entries left 13,366 ranges and took 238,480 bytes
including headers. Use eight. The 22,256 bytes saved count live fields
across the corpus. Peak process memory depends on capacity and how
many functions the compiler holds at once.

The comparison runs `check`, `dump-ir` and `dump-c` with separate cache
directories. All 1,125 commands across 375 programs matched in exit
status, stdout and stderr. The edit tests also move the read in
`byteOrZero` while keeping the guard on its old line. The proof stays
valid. Both dumps show the new line for the read.

## File policies and instruction size

Adding a file scope to a struct changed the size of every instruction
in the Rust compiler. Two operations carried a whole `Record` when
they only needed its declaration. A path check looks up a policy
pattern. A cleanup error looks up the fields of the recovered value.
Both now store the declaration index and use `Records::by_id`.

```sh
cargo test --locked --release --bin alunan source_site_cost -- --ignored --nocapture
```

On arm64 macOS the same 1,100 bodies had 18,476 sites and 15,117
stored ranges. Each block occupied 48 bytes in all three builds.

| Rust representation | Bytes per instruction |
| --- | ---: |
| Before file fields at `d1bf255` | 112 |
| File scopes with full records in both operations, local prototype | 144 |
| File scopes with declaration indices | 96 |

The command measures the current checkout. Adding programs changes the
number of sites. The sizes describe Rust values in the compiler process.
They do not measure machine code or peak memory.
