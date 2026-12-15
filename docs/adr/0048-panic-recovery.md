# 0048. Catch a panic where the owner can still act

Status: Accepted

## Context

Can a validator panic while grep owns an unfinished line? Search the
[pilot](../../examples/grep.alu) and the validation example below.

```sh
rg -n 'Panic|defer|validateChunk|move pending|move buffer' examples/grep.alu docs/adr/0048-panic-recovery.md
```

Follow the call to its signature, the nearest catch and the destination
of each `?`. The pilot has no panic today. In the [four edits to
grep](../research/panic-recovery.md), a check after the read can
panic safely. A check between acquisition and `defer` can lose the
owner even if the caller catches the panic.

## Decision

Keep [ordinary failures](0009-recoverable-errors.md) on `Result`.
Use the catchable effect `Panic` for a failed internal assumption.
A catch cannot intercept [process abort](0047-abort.md). Generalize
the recovery rule to [`Raise<E>`](0049-typed-raise.md) for user-defined
errors.

```text
fn panic(info: PanicInfo) -> Never needs Panic
fn validateChunk(bytes: Bytes) -> Unit needs Panic
```

The call to `panic` never returns to its caller. The enclosing
`handle` expression can finish. Use the built-in handler `CatchPanic`.
It wraps a returned value in `Ok(value)` and a panic in `Err(info)`.
For a call returning `T`, the expression has type `Result<T, PanicInfo>`.
Catching a function that already returns a result gives a nested
result. Keep both error paths distinct.

Start with a small error code for `PanicInfo`. It owns no resources
and borrows no local data. The catch cannot resume or replay the
failed call. It removes only `Panic` from the expression's effects.
A handler that changes the result type requires compiler support beyond
the [ordinary service handlers](0001-typed-effects.md).

### Return the buffer on success

Assume a helper returns a newly filled buffer or an allocation error.
The validator reads its contents. It has no access to the allocator.

```text
type BuildError = OutOfMemory | PanicInfo

fn build<A>(alloc: &mut Allocator<A>)
    -> Result<Buffer<A>, BuildError> needs Alloc<A>, Free<A> {
    let buffer = makeBuffer(alloc)?
    let checked = handle validateChunk(buffer.bytes()) with CatchPanic
    match move checked {
        Ok(()) => Ok(move buffer)
        Err(info) => {
            Buffer.free(move buffer, alloc)
            Err(move info)
        }
    }
}
```

The buffer stays in `build` during validation. Success transfers it
to the caller. Failure ends the borrow and reaches the release. A
failed allocation creates no owner in `build`. A bare `checked?` in
place of the match would skip the release and must fail to compile.

For grep, add `PanicInfo` to `SearchError` and handle that variant
in `main`. Check the bytes just after the read.

```text
let n = Input.read(&mut chunk)?
(handle validateChunk(&chunk[0..n]) with CatchPanic)?
```

A panic becomes an error at the catch. The `?` exits `search` through
the scheduled `Buffer.free(move pending, alloc)`. For a
fallible close, catch before closing and pass the two results to
[`finish`](0018-finish.md). A panic and a failed close can then reach
the caller as `FinishError.Both`.

## What the compiler checks

1. Give each call that can panic an extra path to its nearest catch
   or out of the function. An [`attempt`](0016-typed-blocks.md) alone
   intercepts only propagated `Result` errors. Require `Panic` on each
   function where a panic can escape. A function without [`Stall`](0045-termination.md)
   can still exit through a declared panic. Reject escaping panics
   in [functions used in types](0044-pure-functions.md).
2. Check [ownership](0014-explicit-cleanup.md) on that path. Reject
   any exit that loses a live owner. Owners outside the catch stay
   available if the protected code only borrows them. A callee that
   takes ownership must account for it before a panic escapes. A
   catch in its caller cannot undo a move.
3. Check callbacks and installed handlers too. If a reader can panic
   past the release in `search`, reject that installation even when
   the caller catches around `search`. The reader can catch a panic
   locally and return a read error instead.
4. Start with read-only validators. Reject a catch if the protected
   call can leave a mutable borrow or shared state partially updated.
   Holding an unrelated allocator reference outside the call is fine.
   Catching a panic cannot roll back output.

For the first [native experiment](0039-native-backend.md), return a tag
and either a value or a panic code from calls that may panic. Branch
on the tag to propagate or catch. This needs no table of live owners
or implicit destructors. It can still add branches and change the
calling convention. Measure these costs against an explicit `Result`.

## Cost for readers

If we own the validator, `fn validateChunk(bytes: Bytes) -> Result<Unit, PanicInfo>`
gives the same local recovery with less machinery. A catch earns its
place if several layers of calls can pass a panic to one handler safely.
A [required `?`](0050-explicit-propagation.md) marks a call that
forwards a panic. Follow the `needs Panic` declaration to distinguish
it from a returned error. A direct catch already shows the destination.

[`errdefer`](0051-error-cleanup.md) lets `build` schedule the release
beside the allocation. If the validator panics past that declaration,
the release runs before the outer catch receives the panic.

## Checks for the prototype

- Run `build` with failed allocation, valid bytes and a panicking
  validator. Expect no owner, one transferred owner and one release
  respectively. Delete the release and reject the panic path.
- Move the buffer into the validator. Reject a panic that abandons it
  inside the validator even if the caller has a catch.
- Repeat the [grep experiment](../research/complexity/panic.py) through
  a generic callback. Report the acquisition, the call that can panic
  and the skipped release. Check both the interpreter and native code.
- Compare three nested validators using `Result` and `Panic`. Record
  the signatures, propagation sites, generated branches and code size.

## Runnable subset

[The validator](../../tests/programs/panic.alu) borrows the owner's
bytes. Search for `errdefer`, `CatchPanic` and `Ok(move buffer)` to
trace its release or transfer. The code uses the provisional constructor
`PanicInfo(255)` and reads the code with `info.code()`. Literal codes
range from 0 to 255. A catch currently protects a direct call with
read-only arguments. Its argument expressions run outside the catch.

A validator can return Unit, Bool, u8, usize or a Result with one of
those payloads. A [mixed call](../../tests/programs/panic-mixed.alu)
keeps the returned error separate from a panic. The [native comparison](../research/panic-recovery.md#three-calls-in-the-compiler)
covers three levels of forwarding. A [named callback](../../tests/programs/callback-raise.alu) can
forward its panic. A [handler method](0001-typed-effects.md) can forward
the exit when its operation declares it.

[This program](../../tests/programs/panic-mut-byte.alu) exposed a
missing check at `9a84fb6`. The caller caught a panic and printed
`z`, the byte written through an exclusive reference before the
panic. The checker now classifies every argument type, including
references to individual bytes. Run `cargo test --locked byte_catch`
for both catch forms and a [shared read](../../tests/programs/panic-shared-byte.alu).
