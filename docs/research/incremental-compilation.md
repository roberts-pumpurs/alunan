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

An in-memory database helps only while the process lives. Measure a
fresh command separately. Before saving results between commands,
identify which expensive checks save enough time to cover loading,
validating and writing the cache.
