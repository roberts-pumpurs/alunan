# Which compiler answers survive an edit?

Change [grep's matcher](../../examples/grep.alu) to recognize a prefix.
The call in `report` still takes two byte slices, returns a boolean and
needs no effects. Its old type check still applies. The answer to
`matches(b"bark", b"ark")` changes from true to false.

There is a second change. Search for `matches(` and read the validator.

```text
fn validPattern(p: Bytes) -> Bool {
    p.len() > 0 && !matches(p, b"\n")
}
```

With the prefix matcher, `validPattern(b"ark\n")` returns true. The
newline is at the end. Even a clean build accepts that value under the
edited predicate. This violates the [grep requirement](../grep.md).
The [stronger matcher contract](../adr/0034-general-refinements.md#a-stronger-guarantee-to-investigate)
would give the checker an independent reason to reject the edit.
The [pilot's failure cases](../grep.md#failure-cases) already specify
the expected behavior for this exact input.

## How to decide what to reuse

A query is a function whose result the compiler remembers. For example,
`signature(matches)` returns a contract. `check(report)` reads that
contract. A dependency is the record of that read.

- [rust-analyzer's item tree](https://rust-analyzer.github.io/book/contributing/architecture.html)
  summarizes declarations separately from function bodies. One changed
  file can still yield the same summary.
- [Rust's red-green algorithm](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation.html)
  checks previous reads in order. When one answer changes, run the
  dependent query again. Its new execution can take a different branch
  and stop reading some old dependencies.
- [Salsa's algorithm](https://salsa-rs.github.io/salsa/reference/algorithm.html)
  calls it *backdating* when a recomputed result equals the previous
  one and keeps its earlier change revision. A comment can force a new
  parse while leaving all caller checks reusable.
- [Zig's implementation notes](https://gist.github.com/mlugg/73b3e60c803006f3556d87c9ed3e8a0e)
  distinguish a lookup of one name from reading a whole namespace.
  If a nearer scope previously lacked `matches`, adding it can change
  an existing call. Remember a failed lookup too.
- [Unison](https://www.unison-lang.org/docs/tour/_big-technical-idea/)
  includes the hashes of referenced definitions in an implementation's
  identity. Under [ADR 0002](../adr/0002-definition-identity.md), the
  prefix edit would therefore change the address of `report`. Using
  that address as the key for every check would lose the reuse above.

## An experiment with Salsa

The [Rust tests](incremental/edits.rs) use Salsa 0.28.7 and rustc 1.96.1.
They model one definition with a body, a declared effect and a source
line. The callers stay fixed. Each edit replaces the entire definition.
Two queries extract its body and signature. Three check effects, one
per function. Two evaluate the byte examples above.

```sh
cargo test --locked --manifest-path docs/research/incremental/Cargo.toml -- --nocapture --test-threads=1
```

Both tests passed. Each row compares the incremental result with an
independent expected answer and the result in a new Salsa database.
The counts include only query functions that ran. They exclude the
cost of looking up and validating cached answers.

| Edit | Queries run out of 7 | Effect checks run | Outcome |
| --- | ---: | --- | --- |
| First build | 7 | All three | Match true, pattern invalid |
| No change | 0 | None | Same answers |
| Move the declaration down one line | 2 | None | Only body and signature extraction run |
| Switch to prefix matching | 5 | `matches` | Match false, pattern valid |

The second test starts again with the original matcher.

| Edit | Queries run out of 7 | Effect checks run | Outcome |
| --- | ---: | --- | --- |
| Add a hidden diagnostic write | 3 | `matches` | Reject at line 109 |
| Move that declaration down a line | 2 | None | Same error, now at line 110 |
| Declare `needs Diagnostics` | 5 | All three | Reject both callers |
| Restore the original definition | 7 | All three | Original values restored |

The driver asks for both values only after every check succeeds.
It reads the current line when displaying the error. A cached rejection
can therefore move with the source. Real diagnostics need locations for
individual expressions, too.

The model supplies Rust equivalents of two matcher bodies. It has no
Alunan parser, general type checker, proof engine or disk cache. The
predicate query evaluates one literal. Grep still validates dynamic
input at runtime. The counts tell us how much work ran again. We
still need timings to judge compilation speed.

## What to measure next

Run the same edits on the [typed graph](../adr/0036-compiler-architecture.md)
with tracking enabled and disabled. Compare diagnostics with current
locations, evaluated values, output bytes and exit status. Time clean
builds, repeated requests and the first run after each edit. Record
peak memory and time spent comparing results. [Rust's compiler guide](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html)
explains how hashing can cost more than repeating work.

The [session experiment](compiler-sessions.md) measures a fresh command
separately. Before saving results between commands, identify which
expensive checks save enough time to cover loading, validating and
writing the cache.

## Move checking on real functions

Run from the root with the compiler's locked dependencies.

```sh
cargo test --locked incremental_moves -- --nocapture
cargo test --locked --release --bin alunan move_query_cost -- --ignored --nocapture
```

The [experiment](../../src/adr_0037_incremental_compilation.rs) uses
Salsa 0.28.7 and the compiler's [move analysis](../../src/adr_0013_moves_and_copies.rs).
Each revision goes through the Alunan parser, resolution and lowering.
The driver matches functions by unique name and assigns fresh inputs
when that match is ambiguous. It compares block successors and the
definitions, reads and transfers at each instruction. A change to these
inputs invalidates the function's move query. Both checkers use the same
transfer rules.

At the start of this experiment, 933 functions from the examples and
test programs reached lowering. The direct and tracked checks produced
identical diagnostics for all of them before and after a line shift.
In [the invalid program](../../tests/programs/struct-after-move.alu),
inserting a comment above the function and another above the final read
ran zero queries. Both labels moved to the new lines. Copying the
struct before passing it to `consume` reran one query and cleared the
error. Renaming, deleting and restoring the function each gave the
expected result. Changing grep to prefix matching reran one of six
queries.

The table reports median nanoseconds per move pass, including the time
to prepare and compare inputs. It excludes parsing, lowering and other
checks. Each row rotates the four implementations for 10 warmups and
101 timed samples on an M4 Pro. The edits alternate the original and
changed graphs. Each sample checks its output against direct analysis.

| Workload | Direct, skip bodies without moves | Direct, all bodies | Salsa, reused database | Salsa, fresh database |
| --- | ---: | ---: | ---: | ---: |
| Grep unchanged | 2208 | 5458 | 6583 | 15292 |
| Grep prefix edit | 1917 | 4875 | 6583 | 12666 |
| Move error and repair | 417 | 500 | 1416 | 3000 |

Keep direct analysis for moves. Only `Op::Take` can add a local to
the moved set. Checking for that instruction before walking the graph
saved more time than remembering the answer. Keep Salsa as a test
dependency for this comparison. The driver still lowers every body.
The experiment does not measure reuse of parsing or name resolution.

## Repeated imports of the same file

[The benchmark](pilot/imports.py) generates a command and one file
per rule. Every rule imports the same equality function. The command
calls each rule in order until one matches the argument count.
The zero-rule case uses one file. Each compiler runs the program
once before timing nine fresh `check` processes. The script alternates
compiler order and reports median wall time including startup.

Build revision `736eff5` and the current compiler in release mode.
Run the script with the two executable paths in that order.

```sh
cargo build --locked --release
python3 docs/research/pilot/imports.py /tmp/alunan-736eff5 target/release/alunan
```

On the M4 Pro with Rust 1.96.1, the cost came from resolving paths
that the command had already seen.

| Rule files | Scan earlier paths, ms | Index canonical paths, ms |
| ---: | ---: | ---: |
| 0 | 4.019 | 4.089 |
| 8 | 4.749 | 3.931 |
| 64 | 52.717 | 6.277 |
| 256 | 744.593 | 15.425 |

Use a canonical path to look up the file number in a map. The original
scan called `canonicalize` on every earlier path for each new file.
The map needs one such call per import and one for the root. Drop
the map at command exit. Each command still reads and parses every
distinct file. This experiment measures repeated path resolution
on a warm filesystem. It does not measure reuse of parsed trees.

Run `cargo test --locked source_import` to check repeated imports,
symbolic links, cycles, and edits with unchanged timestamps. A build
also checks the destination's device and inode against each source.
Two hard links can share an inode while their canonical paths differ.
