# 0003. Evaluate ordinary functions at compile time

Status: Accepted for the prototype

## Problem

A fixed search pattern can be known during compilation. A pattern supplied
on the command line arrives later. Can we use the same search code in both
places without letting a build read standard input or print matches?

## Decision

Write `comptime` before a named call. The [example](../../tests/programs/comptime.alu)
runs the same matcher at build time and at runtime.

```alunan
let embedded = comptime matches(b"bark", b"ark");
if embedded != matches(b"bark", b"ark") { return 2; }
```

Search for `comptime` to find required evaluations. Follow the function's
signature and callees to see what the compiler will run. The signature
must declare no effects, even if a particular input avoids every effect.

```sh
rg -n 'comptime|fn matches|while start' tests/programs/comptime.alu
target/debug/alunan check tests/programs/comptime.alu --trace
target/debug/alunan dump-ir tests/programs/comptime.alu
cargo test --locked comptime
```

| Request | Result |
| --- | --- |
| `comptime matches(b"bark", b"ark")` | Embed `true`. The runtime call agrees. |
| `comptime matches(b"bark", argv[1])` | Point to the argument known only at launch. |
| `comptime report(b"bark", b"ark")` | Identify the unhandled `Output` effect. |
| `comptime report(b"oak", b"ark")` | Report the same effect even though this input would produce no output. |

Start with literal bytes, text, Booleans and integers. The result must
be a Boolean or integer. Reject refined input parameters until the
compiler can establish their contracts at the request. An ordinary
variable or another expression at the argument site is outside this
first version. The called function can use loops, call helpers and
contain its own `comptime` requests.

The [compiler](../../src/adr_0003_compile_time_evaluation.rs) checks
function bodies and rejects cycles through required evaluations. It
then visits callees first and replaces each request with a constant.
The [bounded interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
charges local slots, block visits, instructions and path matching
against 4,096 units per request. It limits call depth to 32. These are
the existing limits for literal predicate evaluation. An unsupported
operation or exhausted budget is an error at the request. The compiler
never defers a failed request to runtime. The arithmetic checker sees
an unknown scalar before folding, so a request alone cannot prove an
array index safe.

## What the compiler remembers

Hash [definition addresses](0002-definition-identity.md) before folding
so the caller keeps its dependency even when two bodies compute the
same result. The [disk cache](0038-cache-lifetime.md) binds a scalar to
the callee address, ordered literal inputs and work budget. It reuses
the answer across renames and rechecks the saved program on every run.
`check --trace` prints `evaluate comptime` or `reuse comptime`.

Change the helper inside the matcher to require a prefix. The embedded
answer becomes `false` on both warm and clean builds. The
[incremental tests](../../tests/incremental.rs) also edit a helper in
another file and verify that a function used only at build time
disappears from the generated C.

## Where to stop

Computing a value once leaves a constant in the program. Generating code
for each distinct argument can leave many copies of a function. The
[Rust compiler guide](https://rustc-dev-guide.rust-lang.org/backend/monomorph.html)
describes the build time and size cost of generating specialized copies.

Before using compile-time parameters for generics, compare a shared matcher
with versions specialized for 1, 10 and 100 fixed patterns. For each set,
give both programs the same input and check that they select the same
lines. Record build time, stripped bytes and bytes scanned per second.
