# 0134. Lend an Alunan visitor to a reviewed Rust scan

Status: Accepted for the native prototype

## Question

When a scan stops at byte 2, can Rust still call the handler for byte 3?
When can the Alunan caller read the count again?

```sh
rg -n 'Count\(|scan.seen|fn record|tryVisit|visit\(' examples/rust-checksum/src/bin/visitor.alu
rg -n 'fn visit|fn try_visit|emit\(|break|failure' examples/rust-checksum/checksums/src/lib.rs
rg -n 'contract|visit|DIGEST' src/adr_0091_cargo_integration/bridge/admission.rs
```

In the [Alunan program](../../examples/rust-checksum/src/bin/visitor.alu),
`Count` borrows the caller's `Scan` for one handled expression.
`Scan.record` counts the current byte before comparing it with the stop
value. For the input 1, 2, 3 the [Rust loop](../../examples/rust-checksum/checksums/src/lib.rs)
returns 3 and the caller observes two visits. The caller can reset the
count as soon as the handled expression returns.

The Rust type `FnMut(u32) -> bool` leaves the meaning of false to the
library. Follow the Rust loop to see the break and the admission record
to check which implementation the compiler accepts. An Alunan search
alone cannot establish when Rust stops delivering bytes.

## Decision

Admit two synchronous visitors on the existing reviewed byte-sum crate.
Both run on the calling thread, invoke the callback sequentially and
finish every invocation before returning. The compiler checks the
source digest and the selected function's contract. A foreign import
cannot receive an Alunan callback.

| Rust function | Alunan callback result | Rust response |
| --- | --- | --- |
| `visit` | `Bool` | Include the current byte in the wrapping sum. Stop on false. |
| `try_visit` | `Result<Bool, RustError>` | Apply the same rule on success. On error save the code, stop and return it after the loop. |

Use the [ordinary visitor](../../src/adr_0091_cargo_integration/bridge/visitor.alu)
and [fallible visitor](../../src/adr_0091_cargo_integration/bridge/try_visitor.alu)
declarations to check the callback as an Alunan function. The caller
supplies its effects. Require `NoRaise` and `forbids Suspend` so no
panic, typed raise or suspended task escapes through a Rust frame.
For any stronger promise such as `forbids Wait`, the [checker](../../src/adr_0081_execution_restrictions.rs)
checks the selected function or the forwarded callback's declaration.

The input slice and any [bound views](0088-bound-callbacks.md) stay
live through the entire call. Each request borrows the [installed
handler](0063-stateful-handlers.md) for that request. Alunan rejects
a handler that can write either the input or a bound view during the
scan. The frame calculation includes the callback's peak storage.

## Native calls

The [native backend](../../src/adr_0039_native_backend/mod.rs) passes
a typed function pointer and its context. The [Rust adapter](../../src/adr_0091_cargo_integration/bridge.rs)
borrows them in a closure. Each nested call has its own context.
Neither adapter uses a global callback slot or heap allocation.

The ordinary visitor uses the C Boolean ABI. For a fallible visitor
the C adapter returns tag 0 for stop, 1 for continue and 2 for error.
Only tag 2 supplies a u32 error code. Rust aborts on an invalid tag.
The outer result uses [the existing Rust error mapping](0128-rust-error-codes.md).
Zero and the largest u32 remain valid error codes.

## Checks and limits

Run `cargo test --locked rust_visitor`. The [linked probes](../../src/adr_0091_cargo_integration/tests.rs)
check the calling thread, nested contexts, early stop, error slots and
invalid tags. The [package tests](../../tests/packages/rust.rs) exercise
borrow conflicts and check restrictions through a forwarder. Changing
the Rust stop condition or requiring a static capture invalidates the
review.

The [worker test](../../tests/packages/visitor-workers.alu) runs the
two scans on every available Alunan worker. Each worker binds its
index and lends a local counter. Each of 16 rounds checks 65,536
ordinary visits and two visits before an error. The Rust functions
run on the worker that called them.

The two Rust functions have no independent failure after a callback
error. A function with two possible failures needs a contract for both.
[ADR 0097](0090_rust_support/0097-callbacks-and-concurrency.md) also
leaves retained callbacks, worker delivery and futures outside this
borrowed interface. The WebSocket server continues to use Alunan's
[worker scheduler](0089-connection-scheduling.md).
