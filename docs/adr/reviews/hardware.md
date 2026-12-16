# What hardware support asks of Alunan

[Decisions by layer](../README.md) · [Chronological index](../../README.md#architecture-decision-records)

Could a library author replace SPI0 with a scripted device without
changing the compiler? For the driver, yes in the proposed design.
For a new physical chip, the toolchain still needs reviewed provider
declarations. The interrupt example also needs provider evidence about
delivery, teardown and resource bounds.

```sh
rg -n 'readCode|ScriptPort|SensorPort' docs/adr/0076-*.md
rg -n 'withLine|Window|Stall|stack demand' docs/adr/0078-*.md
```

Follow the driver bound to the implementation and the binding to both
callbacks. Searching for an effect name alone misses generic callers.
The examples are design tests. This review records dependencies and
leaves the status of each proposal unchanged.

## ADR 0073. Application composition

[The station](../0073-application-composition.md) chooses a probe and
lamp in the executable. The language checks ordinary calls and the
loans captured by [stateful handlers](../0063-stateful-handlers.md).
The prototype currently supports a limited set of captured types.
The example requires generalizing those checks to device owners.
No discovery rule should select a driver by name. Check this by
running the same algorithm with a local recorder and no board import.

## ADR 0074. Trusted declarations

[Provider admission](../0074-trusted-declarations.md) separates two
claims. The checker can require evidence for the same chip instance,
pad and controller as the arguments. Only a provider reviewer can
establish that P2 supports the proposed route. Match declaration
identity and provenance generically. Keep the route table in the
provider. A copied declaration must fail even when its spelling matches.

## ADR 0075. Board ownership

[Board assembly](../0075-hardware-packages.md) gives D2 and the display
clock one owner because the provider identifies both as P2. Moving
that owner into the display removes it from the remainder under the
[ordinary ownership rules](../0021-typed-remainders.md). A second move
is a source error. Two initial owners for the same pad are a provider
error. The board library chooses the field names. Startup and the
linker check the image against the selected memory layout.

## ADR 0076. Portable drivers

[The sensor driver](../0076-portable-hardware-interfaces.md) uses the
proposed [trait method effect rules](../0079-trait-method-effects.md).
The receiver determines the implementation. Its declaration supplies
the effects that reach `readCode`. A script supplies the empty set.
A physical port supplies the scoped read and write effects. The same
rule lets a formatter use a slice writer or an output handler.
Keep address selection, bus recovery and transaction boundaries in
the library and provider tests.

## ADR 0077. Register access

[Register operations](../0077-register-access.md) require the caller
to hold a device loan and declare the appropriate effects. The chip
library exposes `ackOverrun`. The provider establishes that a store of
0x02 clears the correct flag. The backend must preserve the admitted
access sequence through optimization. Inspect the final instructions
and test the device. Source type checking cannot establish the bus
trace. The provider must also establish that the access sequence
meets the [execution restrictions](../0081-execution-restrictions.md)
required by the interrupt handler.

## ADR 0078. Interrupt delivery

[The interrupt binding](../0078-interrupts-and-concurrency.md) makes the
largest assumptions. Split the checks by the evidence needed.

| Claim | Who can establish it? |
| --- | --- |
| The foreground cannot borrow SPI0 during the binding. | Loan analysis, given an exclusive loan covering the entire call. |
| No callback retains a reference to a completed invocation. | The proposed [callback lifetime rule](../0080-callback-lifetimes.md) gives each invocation fresh loans and excludes them from persistent state and fixed results. |
| The callback cannot block, even through a locally handled request. | The proposed [execution restrictions](../0081-execution-restrictions.md) cover handlers and cleanup. The provider must establish the promise on each admitted operation. |
| Two contexts cannot use the same mutable state at once. | The checker excludes competing source loans. The provider must serialize access before creating each short loan. |
| No delivery reaches the state after teardown. | The provider must stop entry and finish active invocations before returning. |
| The final image has enough stack for permitted nesting. | The target tools combine generated frame sizes, entry overhead and the provider's nesting paths. |

The [scoped visitor](../0080-callback-lifetimes.md) can return a count
and reuse the same storage. A saved view would outlive the loan that
supplied it. The same reasoning applies to `takeOverrun` and the
Boolean it returns.

The proposed library can expose a safe window only when both the
source restrictions and provider guarantees hold. Until then, keep
the borrowed binding unavailable. A compiler rule recognizing the
spelling `withLine` would leave an equivalent library function unchecked.

## What remains to verify

[ADR 0081](../0081-execution-restrictions.md) uses a cache visitor to
separate waiting, yielding and unbounded work. A handler that waits
for the cache lock violates the visitor's contract even if it handles
the request locally. Test that rejection through a generic forwarder
before relying on the same rule for `withLine`.

The language proposals cover all three questions raised in this review.
They still need compiler support. A specific target also needs evidence
for the access sequence, delivery order, teardown and stack budget
before it can offer the interrupt interface.
