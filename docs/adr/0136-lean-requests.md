# 0136. Trace requests and propagate errors in Lean

Status: Accepted for the checked IR prototype

## Question

If a line ends in the pattern and the output handler returns
`WriteError.BrokenPipe`, can `report` return `Ok(true)`?

```sh
rg -n 'fn report|matches\(|Output.line|BrokenPipe' examples/line.alu
rg -n 'reportContract|matchingHead|suffixFailure|installed\(' verification
cargo build --locked
target/debug/alunan dump-lean examples/line.alu --item report \
    --assume matches --assume Output.line
```

[The source](../../examples/line.alu) puts `?` between the request and
`Ok(true)`. In the dump, follow the last target of `.propagate` to
`.retError`. This edge returns the original write error. Only success
reaches the instruction that constructs true.

Each `--assume` replaces a call with a parameter. The
[specification](../../verification/ReportSpec.lean) quantifies over
the match result and the output reply. The
[conditional proof](../../verification/Report.lean) uses the exported
body of `report`. It checks the following trace and result for every
pair of representable byte strings.

| Matcher returns | Output replies | Requests after the match | Result |
| --- | --- | --- | --- |
| false | Any | None | Ok false |
| true | Success | One request for the entire line | Ok true |
| true | Error | One request for the entire line | The same error |

Read the [test installations](../../verification/handlers.alu.in) to see
which handler receives a request. The [concrete proofs](../../verification/Installed.lean)
run both the matcher and the selected handler. The success handler
discards the bytes. Its return says nothing about terminal delivery.

## Decision

V2 introduced calls. [V3](0139-report-refinement.md) adds handler
replies, call sites and scalar Result patterns. Regenerate
disposable dumps with `dump-lean`. The [exporter](../../src/adr_0102_lean/calls.rs)
numbers reachable function instances in call discovery order. The root
is zero. An instance includes the bindings of its provider parameters.
The same call to `report` under two different handlers needs two
instances. Both can call the same pure matcher.

Resolve a capture-free installation to its owner and local index.
Follow forwarded providers through calls. Reject handlers with captures
or nested provider dependencies. The graph records the chosen method
and the operation name. The trace uses source names encoded as numeric
bytes. Reject ambiguous operation names. Matching an operation to its
method still requires following the installation in the source.

A call reads its arguments, saves the next instruction and return slot,
and starts the callee. A handler call also records a request with the
original arguments. On return the machine records the handler reply,
restores the caller and fills the slot. `?` binds the payload on success.
On failure it follows the lowered failure blocks without touching the
destination. A return across
different success types requires the same error family. A success value
on that edge gets stuck. The prototype supports scalar results with
[ReadError](0198-mutable-handler-input.md), WriteError, BoundsError or Overflow. Checked addition and checked byte
access produce ordinary errors.

Use `--assume NAME` once per pure callee or unbound operation to replace.
The exporter rejects unused, repeated or ambiguous names. An installed
handler always takes precedence. Lean checks the argument and result
types. Supply one reply per assumption in command order. Repeated calls
to that boundary receive the same reply. Each call records a separate
assumption event with its arguments and answer. The trace distinguishes these
events from requests to installed handlers. This model cannot describe
a provider that changes its reply on a retry.

## Evidence and limits

```sh
ELAN_TOOLCHAIN=leanprover/lean4:v4.36.0 python3 tests/lean.py
```

The [test](../../tests/lean.py) replaces the command in the line example
with a driver. It checks the interpreter, native executable and Lean.
For every line with an empty pattern, and for every line whose first
byte is the one-byte pattern, the installed BrokenPipe handler receives
exactly one request and the error reaches the caller. The example's
command rejects empty patterns before calling the raw matcher.

The suffix case uses `abc` and `bc`. The test also checks a miss and a
successful write. Changing the outer loop guard from `<=` to `<` loses
the only candidate when both inputs are the byte `a`. Replacing
`Output.line(line)?` with an explicit discard changes both executables'
results and breaks the conditional proof.
The [arithmetic and indexing cases](../../verification/results.alu)
cover the final byte, one past it, the maximum u32 sum and overflow.

A fresh Lean process checks that `reportContract` proves
`Report.contract Subject.program`. The
[axiom check](../../verification/Audit.lean) follows theorem dependencies
and accepts only `propext`, `Classical.choice` and `Quot.sound`. The test
rejects a helper with `sorry` and one with a custom axiom. This check
runs on the named fixture proofs. Package builds do not run it.

The [occurrence proof](0137-matcher-totality.md) removes both assumptions
for the installed handler driver. Neither proof establishes that the
compiler preserves the graph in native code.
