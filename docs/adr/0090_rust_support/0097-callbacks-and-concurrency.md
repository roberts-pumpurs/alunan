# 0097. Limit borrowed Rust callbacks to a checked invocation

Status: Proposed

Scope: [Language guarantees](../README.md#language-guarantees)

## Context

Can Rust call an Alunan visitor twice while it borrows a counter?
Can it invoke the visitor after the enclosing function returns?

```sh
rg -n 'visit|stop|context' docs/adr/0090_rust_support/0097-*.md
rg -n 'visitTwice|Slot' docs/adr/0080-callback-lifetimes.md
```

Follow the callback type to its state loan and the provider record
to the delivery rules. A Rust trait bound describes how the callable
can be invoked. A reviewer still needs the implementation to establish
which thread invokes it and when delivery ends.

## Decision

Start with reviewed, synchronous, same-thread, sequential calls.
Require the Rust function to finish all invocations before returning
on success and error. Reject an unreviewed API that would receive
an Alunan callback. An unrestricted foreign call cannot supply the
delivery guarantees required to borrow the callback's state.

### A visitor that can stop

Consider a Rust visitor that accepts `FnMut(u32) -> bool`. In this
example true means continue and false means stop. The review must
state that the function honors a stop before invoking the visitor
again. Neither convention follows from the Boolean type.

The generated adapter supplies a Rust closure around a typed entry
point and a pointer to a private Alunan context. Keep that context
stable and live for the complete outer call. Store only the borrowed
state, callback and handler inputs required for this invocation.
Expose no context pointer to the Alunan program. Use a typed status
conversion for continue and stop. Check that the selected Rust bound
accepts this short-lived closure.

1. Borrow the counter exclusively before entering Rust. Reject another
   argument or reachable handler that could access it incompatibly.
2. Give the visitor a [fresh reborrow](../0080-callback-lifetimes.md)
   on each entry. End that loan before returning a status. Reject any
   state reference in a longer-lived result or stored callback.
3. Preserve the callback's declared effects through the adapter.
   Resolve handlers from the explicitly captured environment. Never
   look up a handler on another thread. Reject reentry through another
   call path while the same mutable context is live.
4. On stop, return control to Rust normally. For a fallible visitor,
   use an adapter that can retain one owned error in the context and
   request stop. Deliver it after Rust returns. If Rust also fails,
   preserve both failures under the [cleanup rules](0095-failure-and-cleanup.md).
   Reject a fallible mapping when the Rust API cannot express stop.
5. End the context loan only after Rust has ceased all access. Release
   stored temporaries on each returning path. Reuse the counter after
   completion without a runtime generation check.

Require [NoRaise](../0050-explicit-propagation.md) on an open callback
effect set. Reject escaping panic, typed raises and task suspension
across the boundary. A locally handled failure may return as ordinary
data. Propagate Abort and Stall where permitted by the caller. Check
[execution restrictions](../0081-execution-restrictions.md) through
both sides of the bridge, including cleanup.

### Threads and retained work

Default foreign owners and contexts to use on the creating thread.
A Rust type implementing Send or Sync is insufficient evidence about
an Alunan capture, its allocator, installed handlers or a host grant.
Do not infer either property from a shared receiver.

| Rust behavior | First binding decision |
| --- | --- |
| Sequential visits to independent fresh loans on the caller's thread | Accept with a matching review. |
| Reentry through the same mutable state | Reject. |
| Rust internally runs workers and joins them without calling Alunan | Require ordinary input lifetime checks. A reviewed call must account for thread creation, waiting and failure. |
| Worker invokes Alunan, even if joined before return | Reject until general cross-thread transfer and handler rules exist. |
| Store a callback, spawn detached work using it or require a static capture | Reject the borrowed interface. |
| Return a future or keep a borrowed buffer after return | Reject until completion and cancellation can preserve ownership. |

[Rust scoped threads](https://doc.rust-lang.org/std/thread/fn.scope.html)
can establish that workers join. They cannot establish Alunan's
authority or aliasing requirements. For [asynchronous callbacks](https://doc.rust-lang.org/nomicon/ffi.html#asynchronous-callbacks)
a later interface would need an owned registration, an explicit stop
operation and proof that no invocation remains active before release.
A failed cancellation cannot end a live loan. Keep the synchronous
contract available independently of that future design.

## Experiment and checks

In a temporary C and Rust fixture, Rust presented values 1, 2 and 3
to a C callback through a context pointer. The callback accumulated
the values and requested stop at 2. The caller observed 3 as the sum.
The fixture used a status byte with 1 meaning stop. A Rust Boolean
adapter for the example above must invert that convention explicitly.

* Check zero visits, one visit and repeated visits. Stop on the second
  value and verify no third call. Repeat with an owned error.
* Reject a captured view that survives its invocation, a second mutable
  argument aliasing the counter and a hidden wait under a restricted call.
* Reject worker delivery, retained contexts and a callback requiring
  a static lifetime at binding. Verify no Rust call on each rejection.

## Prototype evidence

[ADR 0134](../0134-rust-visitors.md) covers the reviewed byte scans.
Run `cargo test --locked rust_visitor`. The [Alunan program](../../../examples/rust-checksum/src/bin/visitor.alu)
mutates a borrowed record through its handler. The [linked tests](../../../src/adr_0091_cargo_integration/tests.rs)
check nested contexts on the calling thread and distinguish a stop
from an error with code zero. Only the callback can report an error.
