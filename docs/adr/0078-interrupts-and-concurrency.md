# 0078. Bind interrupt handlers for a checked lifetime

Status: Proposed

Scope: [Library contracts](README.md#library-contracts)

The scoped interrupt API uses the proposed
[callback lifetime rules](0080-callback-lifetimes.md) and
[execution restrictions](0081-execution-restrictions.md). It also
requires provider guarantees about delivery and teardown.
See the [hardware review](reviews/hardware.md#adr-0078-interrupt-delivery).

## Context

Can the foreground clear an overrun flag just as SPI0 reports another
overrun? Can an interrupt still reach a local variable after its owner
returns an error?

```sh
rg -n 'withLine|onOverrun|takeOverrun|seen' docs/adr/0078-*.md
rg -n 'ackOverrun|EVENTS' docs/adr/0077-register-access.md
rg -n 'DeviceConfigure|DeviceWrite' docs/host/registry.md
```

Start at the call to `withLine` in the firmware. Follow both callbacks
and the arguments lent to each. Then inspect the provider's vector map,
masking rules and exit sequence. Searching for calls to `onOverrun`
alone misses hardware delivery. Keep its name at the binding site so
a reader can find that path without inspecting generated symbols.

## Decision

Keep [one main](0072-program-entry-points.md). Bind a named function to
a specific interrupt line for the duration of a foreground call.
The selected startup provider supplies the vector entry and calling
convention. The executable chooses the handler in source. Importing
a chip package cannot install a handler.

Start with maskable interrupts routed to one core. Permit multiple
distinct lines and nested delivery where the provider specifies the
preemption order. Require that a line cannot reenter itself. Reject
a binding if another core, a nonmaskable exception or a second delivery
path can access its state outside the same exclusion rule. Leave CPU
fault recovery, OS signals, task scheduling and general cross-core
synchronization to separate contracts.

### A handoff between two contexts

The example uses provisional library syntax. Assume startup supplies
a disabled line dedicated to SPI0 overrun. The source latches events
while delivery is masked. Only overrun can request this vector.
Assume the provider ensures that the acknowledgement reaches SPI0
before exception return. The [register store](0077-register-access.md)
alone promises only issue. The firmware supplies a configured peripheral
and one local Boolean.

```text
use std::hal::interrupt::{Line, Window, withLine};

fn onOverrun<I>(spi: &mut Spi0<I>, seen: &mut Bool)
    needs DeviceQuery<SPI0, I>, DeviceWrite<SPI0, I>
    forbids Wait, Suspend, Stall, Alloc, Panic, Abort {
    let events = pendingEvents(spi);
    if events.overrun() {
        ackOverrun(spi);
        *seen = true;
    }
}

fn takeOverrun(seen: &mut Bool) -> Bool
    forbids Wait, Suspend, Stall, Alloc, Panic, Abort {
    let previous = *seen;
    *seen = false;
    previous
}

fn foreground<I>(window: &mut Window<SpiIrq, I, Bool>) -> Bool
    needs DeviceConfigure<SpiIrq, I> {
    window.masked(takeOverrun)
}

fn observe<I>(line: &mut Line<SpiIrq, I>, spi: &mut Spi0<I>)
    -> Bool needs DeviceConfigure<SpiIrq, I>,
                  DeviceQuery<SPI0, I>, DeviceWrite<SPI0, I> {
    let mut seen = false;
    withLine(line, spi, &mut seen, onOverrun, foreground)
}
```

The second argument to `withLine` is private to the handler. The third
is shared through the window. Both loans last through teardown. Each
invocation gets fresh, shorter reborrows. For example, the handler's
input lifetimes expand to `fn<'p, 's>(&'p mut Spi0<I>, &'s mut Bool)`
with the effects declared on `onOverrun`. The foreground and masked
callback results must be independent of their invocation loans.
The provider keeps the line loan. The window can only mask and
restore delivery.

This short foreground call samples once. It can return false even if
an interrupt runs after the sample. In a longer application the
foreground can take successive samples between other operations.
A true result means at least one handler observed an overrun since
the last take. Multiple observations coalesce. A false result says
nothing about events still pending in hardware. A final observation
after the last take stays in `seen` when the scope closes. This example
discards it. A caller that needs it must inspect `seen` after return.

The handler borrows SPI0 exclusively. The foreground receives only a
`Window` for the Boolean. It cannot reset SPI0, change the route or
obtain the handler's peripheral loan. For a driver that needs both
contexts to operate the peripheral, put the peripheral in the shared
state instead of the private argument. Pass a unit value for the
unused private state. Check the foreground operations
against the same bounded execution rules as the handler. Keep slow
processing outside the masked interval.

### Authority and effects

Treat a line as a [Device](../host/registry.md) with its own canonical
identity. `DeviceConfigure<SpiIrq, I>` authorizes binding, masking and
restoring that line within its capability restrictions. A grant on
SPI0 alone cannot change controller routing. If setup also enables
a source on SPI0, require `DeviceConfigure<SPI0, I>` separately.
The example assumes the source is already configured.

The contract of `withLine` includes the union of setup, handler,
foreground and teardown effects. Check the handler even if the
foreground never waits for delivery. Propagate its effects at the
binding site once, independent of how often the line fires. An
unrelated helper preempted by this line does not acquire the handler's
effects. Preemption neither suspends a task through
[Suspend](0005-suspension.md) nor gives the handler access to the
interrupted computation's [borrowed effect handlers](0063-stateful-handlers.md).

Resolve handler requests against its explicit arguments, local handlers
and admitted interrupt-safe operations. Reject a binding that relies
on a foreground handler being installed when an interrupt arrives.
A hardware vector invokes an ordinary checked function through the
provider's entry code. It cannot resume or unwind the interrupted
computation through a language effect.

### Activation and teardown

Require an exclusive line loan for the entire call. The provider must
establish this sequence for the chosen vector and source.

1. Begin with delivery disabled and no active invocation. Check the
   route and priority. Reserve the vector and stable storage for all
   loans before enabling delivery. Keep a pending event unless an
   explicit device operation consumes it.
2. Publish the initialized state and handler before unmasking. Apply
   the target's compiler and processor ordering rules. Delivery can
   occur immediately, even before the first foreground instruction.
3. On each entry, lend the state to one invocation. Check the device
   cause, service it according to the chip contract and perform any
   required controller completion before exception return. Handle
   stale requests without manufacturing an event.
4. On every returning path, including an early error, disable delivery,
   establish that no invocation can still use the loans and remove the
   binding. Restore the disabled line to its owner before returning
   the state. Keep pending hardware state separate from the expired
   callback. A later binding must recheck the device cause.

The example requires infallible setup and teardown under the supplied
preconditions. A fallible setup must roll back before it returns an
error, even after partial installation. Reject a borrowed binding if
the provider cannot guarantee quiescence on every exit that releases
storage. Reject a foreground escape, suspension or unwind that can skip
teardown or relocate live state. A nonreturning firmware loop retains
its loans for its lifetime.

A vector shared by several sources has one binding. Supply a dispatcher
that checks each cause and borrows the corresponding resources. Include
all possible service effects. Reject separate bindings through aliases
of the same vector. A source that can keep the line asserted needs a
bounded service or containment policy. For example, a provider can
disable that source and record a fault for the foreground. Declare
the extra configuration grant for that action.

### Exclusion and progress

`Window.masked` saves the current delivery state, prevents entry by
the named line, establishes exclusive access, calls the supplied
function and restores the saved state. Do not clear pending requests.
A pending interrupt can run as soon as the mask is restored. Order
ordinary memory accesses on both sides of the handoff so that each
context sees the other's completed writes. A
[volatile access](0077-register-access.md) alone cannot establish this.

The exclusive loan covers the complete read and clear in `takeOverrun`.
Neither a reference into the state nor the window can escape. Reject
a second loan through an alias, a nested borrow of the same window or
an operation that could reenable the line inside the callback. A
target that can only mask all interrupts cannot silently implement a
line-specific mask. It needs a separately authorized exclusion scope
covering every affected line.

The provider must identify which contexts can overlap. The source
checker sees exclusive loans for the duration of the binding. Only
the provider can establish when it is safe to issue a fresh loan
inside a callback. Allow independent state or immutable data with
no unsynchronized interior mutation.
Require one exclusion protocol covering every possible writer and
reader of mutable state. In this first interface each window covers
one line and its foreground. Reject sharing the same state with a
higher-priority handler, even if both use their own windows. Reject
access by a DMA engine while either context holds an ordinary mutable
loan. Priorities alone convey no ownership.

Require the [execution restrictions](0081-execution-restrictions.md)
shown on `onOverrun` and `takeOverrun` in the corresponding callback
types of `withLine` and `masked`. Require [NoRaise](0050-explicit-propagation.md)
on their open effect parameters. The unrestricted foreground can
still do other work outside `masked`.

The example assumes the chip provider guarantees these restrictions
on both register operations and the event accessor. Reject a provider
that waits for acknowledgement through a blocking readback. A handler
also cannot spin on a lock held by interrupted code. Check the entry
and exit sequences separately under provider admission.

The target tools must use the provider's nesting paths to check stack demand,
including exception frames and the interrupted foreground stack
where shared. Reject unknown bounds or a path that exceeds the
reserved stack. A finite handler can still starve the foreground
under repeated delivery. Make no deadline or fairness promise without
arrival and timing bounds.

### Provider evidence and cost

Record the canonical vector, source aliases, core affinity, priority
order, masking domain, pending behavior, acknowledgement sequence,
entry ABI, stack reservations and ordering requirements under
[provider admission](0074-trusted-declarations.md). Verify the final
vector table against the selected image. Keep fixed routing and loan
proofs out of runtime storage. A borrowed local can require a stable
context pointer while the line is enabled. Account for that pointer,
the saved mask and the actual exception stack in the image.

Arm's [CMSIS interrupt controller documentation](https://arm-software.github.io/CMSIS_6/latest/Core/group__NVIC__gr.html)
distinguishes pending, enabled and active state. The
[Embedded Rust Book](https://docs.rust-embedded.org/book/concurrency/)
illustrates the interrupted counter update and the limits of local
interrupt masking. Alunan makes the affected line and the lifetime
of the shared loan visible at the call site. The cost is that a
foreground operation needs an explicit window to reach shared state.

## Checks for the prototype

Apply the same source and provider checks in `alunan check`, build and
run. Check final frame sizes and vector placement when producing the
image. A source-only check cannot certify the linked image.

1. Remove the line grant or the SPI0 write grant from `observe`.
   Diagnose each missing effect through its distinct call path.
   Reject a second binding through a vector alias.
2. Inject an overrun before activation, immediately after publication
   and during teardown. Check that every invocation sees initialized
   state and none reaches an expired loan. Inject a stale request
   with no device flag and observe no acknowledgement.
3. Inject delivery between the read and clear of `seen`. Require
   deferred entry and a true next sample after service. Deliver twice
   before one take and observe one true result followed by false.
4. Return an error from the foreground. Check the disabled line,
   restored loans and pending state. Fail setup after publication
   and check that no stale pointer remains.
5. Reject a callback that returns a state reference, an indirect
   blocking call and a higher-priority writer outside the mask.
   Accept a higher-priority handler using independent state.
6. Reserve too little stack for a permitted nested entry. Diagnose
   the path and required bytes. Inspect a valid image for the selected
   vector, mask restoration and absence of runtime ownership checks.

## Prototype evidence

The [virtual board](0086-virtual-board.md#irq0) supplies one line
and one event register through [startup loans](0124-device-loans.md).
Search for `withLine` in [rebind.alu](../../examples/weather/rebind.alu).
Each call opens one delivery interval and disables IRQ0 before
`take` runs. The caller regains both devices between calls. A new
event during the first take remains pending until the next interval.
The [emulator](../../examples/weather/verify.py) checks both intervals
and the pointer lifetime in the linked image.

This provider has infallible setup and no higher priority line.
The two calls do not exercise a persistent `Window.masked`, fallible
setup, or nested delivery. Those parts of the proposal remain open.
