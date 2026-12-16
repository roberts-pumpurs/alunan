# 0094. Check the effects of the whole foreign call

Status: Proposed

Scope: [Language guarantees](../README.md#language-guarantees)

## Context

Can an imported checksum run under a lock? Can a Rust logger write
outside the directory supplied by its caller?

```sh
rg -n 'Foreign<|FsAppend|Abort' docs/adr/0090_rust_support/0090-*.md
rg -n 'WaitingLog|NoRaise|forbids' docs/adr/0081-*.md
```

Follow the selected operation to its adapter, any callback it invokes
and the owner it returns. A separate release can do work long after
the constructor returns. Searching the constructor alone misses it.

## Decision

Use the existing [effect system](../0007-explicit-effects.md) for all
known work. Use [Foreign<D>](0090-foreign-interfaces.md) for unreviewed
native execution. Keep the two import modes distinct even if both
ultimately call one Rust definition.

### Construct the callable contract

1. Resolve the concrete Rust operation and dependency instance. Select
   the import mode from source. For unreviewed execution start with
   `Foreign<D>, Abort, Stall`. For reviewed execution start with the
   admitted operation's declared upper bound. Reject missing evidence.
2. Add the requirements of input conversion, invocation, callbacks,
   output conversion and cleanup on every path. Include work performed
   before an error return. Normalize by resolved identity under the
   [method rules](../0079-trait-method-effects.md). Preserve distinct
   grant and allocator arguments.
3. Attach separate contracts to later operations on returned objects.
   Charge the call that actually runs a release, including a scheduled
   release. Account for destruction of consumed inputs inside the
   consuming call.
4. Check the union against the enclosing declaration. A handler can
   satisfy a user service. It cannot intercept a native operation or
   erase the foreign marker. An adapter may handle a request only
   through an explicit checked service or an admitted binding.

| Example | Minimum requirements under the stated assumptions |
| --- | --- |
| Pure reviewed byte sum with no exits or allocations | Empty set |
| Same signature without review | `Foreign<D>, Abort, Stall` |
| Reviewed append through an existing borrowed handle with no extra work | `FsAppend<S, G>` |
| Reviewed infallible release of one box with a trivial destructor | `Free<A>` |
| Unreviewed release of that box | `Free<A>, Foreign<D>, Abort, Stall` |

A reviewed adapter that delegates unrestricted work to another
dependency must expose that dependency's foreign marker and exits.
The review cannot narrow the delegated behavior. A pure review covers
the transitive implementation, including native dependencies.

### Allocators and grants

For a generated box, require the provider to supply the matching
[allocator identity](../0027-allocator-identity.md) A for the Rust
allocation domain. Bind the allocator explicitly through the adapter's
declared inputs. The provider must verify the domain used by the
actual Rust allocation and deallocation. Supplying an unrelated
Alunan arena does not change Rust's global allocator. Reject the
owner mapping if no matching domain exists.

Charge `Alloc<A>` for boxing, `Free<A>` for unboxing that releases
storage and both when an error cleans up a partial allocation.
Include `Abort` if allocation failure can terminate the process.
Opaque internal activity of unreviewed code remains covered by
`Foreign<D>`. A reviewed operation must account for its internal
allocations too. A [runtime ceiling](0091-cargo-integration.md)
cannot discharge any of these effects.

To admit a restricted logger, bind the exact live handle, require
the matching grant and keep all writes on that handle. Reject
implementations that reopen a pathname, use ambient fallbacks or
retain a borrowed descriptor. A policy string cannot establish
object identity. Preserve grant checks on the error path too.

### Execution restrictions

Compute guarantees separately from effects. A restriction holds only
when every stage establishes it. An unreviewed call cannot satisfy a
promise about its internal execution. Do not infer a scheduling effect
merely because Rust can block an OS thread. The initial synchronous
bridge has no way to suspend and resume an Alunan task.

For a reviewed `forbids Wait, Suspend, Stall` operation, require
evidence for the implementation, hooks, callbacks, conversions and
destructors it runs. A locally caught panic still violates
`forbids Panic`. A returned Busy result cannot establish an immediate
operation when the implementation first waits for a lock. Apply the
same rule through [generic forwarding](../0081-execution-restrictions.md).

### Reporting and tests

Show a missing requirement with its originating step, for example
`finish → destroy input → Free<A>`. Include the import, resolved
dependency and review record. Write no per-call effect table into
the executable.

* Call the two byte sums from an effect-free helper. Accept only the
  admitted pure operation. Recheck a changed transitive implementation.
* Substitute a same-policy handle from another grant. Reject it before
  entering Rust. Reject a release under the wrong allocator.
* Add a waiting destructor only on failure. Reject a nonblocking
  caller and name the cleanup path. Test a deferred release separately.
* Pass a callback requesting output through two generic helpers.
  Preserve its effect. Replace it with a local counter and verify
  that only the callback's output requirement disappears.

## Prototype evidence

In the [owner example](../../../examples/rust-owner/src/main.alu),
`start` needs `Alloc<rust::system>` for the box. Both `finish` and the
generated release need `Free<rust::system>`. The [checker](../../../src/adr_0036_compiler_architecture/lower/rust.rs)
also requires the crate's foreign effect, Abort and Stall for deferred
destruction. [ADR 0132](../0132-rust-owners.md) describes the checks.
