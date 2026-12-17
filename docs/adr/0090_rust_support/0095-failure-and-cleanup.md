# 0095. Return ordinary Rust errors and contain panic at the boundary

Status: Proposed

Scope: [Language guarantees](../README.md#language-guarantees)

## Context

If Rust consumes a hasher and returns an error, who releases it?
Does an Alunan panic handler catch a Rust panic?

```sh
rg -n 'finish|release|Hasher' docs/adr/0090_rust_support/0093-*.md
rg -n 'Abort|panic|payload' docs/adr/0090_rust_support/0095-*.md
```

Follow each move to the point of transfer. Inspect the active result
variant for any owner returned to Alunan. Follow the Rust build profile
and any linked native code to determine whether unwinding is possible.

## Decision

Map a supported Rust Result to an Alunan [Result](../0009-recoverable-errors.md)
and Option to Option. Preserve normal return, ordinary failure and
process termination as distinct outcomes. Never unwind across an
Alunan frame. The first bridge uses Rust's abort panic strategy.

### A result has one active payload

For `Result<u32, Code>` with a checked fixed-width code mapping, the
adapter returns a one-byte tag. It accepts separate, aligned and
disjoint output slots for the success integer and error code.

| Rust value | Tag | Initialized output |
| --- | --- | --- |
| Ok(value) | 0 | Success slot only |
| Err(code) | 1 | Error slot only |
| None | 0 | Neither slot |
| Some(value) | 1 | Value slot only |

The signature determines which pair of rows applies. Omit storage for
unit payloads. Validate the tag before reading any slot. A malformed
tag from a trusted adapter violates its contract. Reject an unverified
adapter before use. If a runtime validation can fail, declare the
failure path explicitly, including Abort for a fatal violation.
Never construct an invalid Alunan value or guess which slots to free.

Use an exhaustive, versioned conversion for error variants. For an
open enum require an explicit unknown case that preserves the promised
information or reject the binding. Opaque errors require the same
release contract as any other foreign owner. Reject unsupported
payloads at import. Avoid an implicit conversion to a formatted string
that could allocate or discard the error's identity.

### Transfer and cleanup

Separate preparation from an invoked consuming call. Validate inputs
before committing ownership. If preparation is fallible, expose a
separate fallible preparation step while the caller still owns the
input, or return the owner explicitly in the failure type. A function
that consumes an owner cannot silently restore the moved binding.

1. Prepare storage and validate all arguments. On failure release
   acquired temporaries in reverse order. Enter Rust only after every
   precondition holds.
2. Transfer consuming arguments once. Rust owns their destruction
   during execution. Shared and exclusive loans remain valid for the
   call. A returned error does not undo mutation.
3. Convert the chosen payload while the bridge owns its temporaries.
   On conversion failure destroy unpublished owners exactly once.
   If a conversion can fail independently, require an explicit outer
   error variant or reject that mapping.
4. Publish one complete outcome and transfer its owners to Alunan.
   Apply [cleanup obligations](../0014-explicit-cleanup.md) to both
   branches. Use [combined failures](../0018-finish.md) when work
   and explicit fallible cleanup both fail.

A Rust destructor has no ordinary error result. Require a separate
fallible finish operation for a device that must report flush failure.
Returning a retry owner is a distinct contract. Never retry a consumed
handle merely because finish failed.

### Panic and control transfer

Require a compatible abort strategy for all participating Rust code
that could unwind into the bridge. Reject an unwinding boundary or
foreign exception path without a reviewed containment mechanism.
An escaping Rust panic terminates the process. It cannot reach
Alunan's CatchPanic. Preserve [Abort](../0047-abort.md) even when the
normal return is a Result, unless evidence excludes that exit.
Assume no cleanup after abort.

Do not turn every panic into Err with
[catch_unwind](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html).
It cannot recover an aborting panic and even dropping a caught payload
can panic. A future recovery adapter would need to specify hooks,
payload disposal and the state of every mutable input. Keep it outside
the initial contract. [Alunan callbacks](0097-callbacks-and-concurrency.md)
must likewise contain their control transfers before returning to Rust.

## Experiment and checks

In a temporary Rust 1.96.1 static library, I boxed a value with a drop
counter. A C caller passed it to a consuming finish operation. The
error branch returned tag 1, left a sentinel success slot unchanged
and incremented the counter once. The success branch returned tag 0,
wrote 5 and incremented the counter once. Explicitly releasing a third
box brought the count to three. This tested the wire convention on
arm64 macOS. The following cases also require checks in Alunan.

* Fail preparation and output conversion separately. Count transfers,
  releases and active payloads. Reject a second release on either path.
* Return an owner inside an error and forward it through `?`. Preserve
  its allocator and release obligation. Reject a discarded owner.
* Exercise a panic in a subprocess. Verify termination without crossing
  into an Alunan catch. Reject incompatible panic strategy at binding.

## Prototype evidence

For [`Option<u8>`](../0288-rust-optional-byte.md), the adapter writes
one byte on `Some` and leaves the slot untouched on `None`. The native
caller checks the tag before reading the slot. The [linked test](../../../src/adr_0091_cargo_integration/tests.rs)
checks all 256 values and termination on an invalid tag.

The [hex decoder](../../../examples/rust-hex/README.md) returns
`Result<u32, u32>`. [ADR 0128](../0128-rust-error-codes.md) defines
the error mapping. The [boundary test](../../../src/adr_0091_cargo_integration/tests.rs)
links a C caller to the generated Rust archive and checks that the
inactive slot keeps its original value. It then links the generated
Alunan caller to a producer that returns tag 2 and checks for SIGABRT.
For [array results](0093-types-and-ownership.md#fixed-size-results),
the caller lends the success slot directly. The package test checks
that a failed call preserves those bytes even when Rust changed the
input.

The [owner program](../../../examples/rust-owner/README.md) counts
destructions after a failed constructor, a failed consuming call and
an early return through `?`. The [linked test](../../../src/adr_0091_cargo_integration/tests.rs)
checks each box address at release. [ADR 0132](../0132-rust-owners.md)
defines when ownership transfers.
