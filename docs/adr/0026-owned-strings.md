# 0026. Build UTF-8 text in an owned string

Status: Accepted

## Context

Can grep keep a diagnostic after it refills the buffer that supplied
the reason? Search for `String.concat` in `saveDiagnostic` below. Follow
the return type to see who owns the result. Search for `move message`
in `writeDiagnostic` to find who releases it, including after a failed write.

The [pilot](../../examples/grep.alu) prints fixed diagnostics immediately.
A byte literal already does that without allocating. Suppose a future
version saves a message such as `grep: café` for later. The reason is
[validated text](0025-bytes-and-text.md) borrowed from a reusable buffer.

## Decision

Give `String` sole ownership of a buffer whose initialized bytes always
form valid UTF-8. Use the same type to build and read text. A mutable
binding allows edits. A shared `&str` view prevents edits or release
through its last use. Keep the underlying bytes private so a caller
cannot overwrite half of `é`.

Use `concat` when all the parts are available, `appendWithinCapacity`
when growth is forbidden and `appendGrowing` when the caller permits
growth. Both appends preserve the original string on failure.
The [allocator identity](0027-allocator-identity.md) `A` ties the string
to the allocator that can grow and release it.

### When all the pieces are available

```text
impl String<A> {
    fn concat(parts: &[&str], alloc: &mut Allocator<A>)
        -> Result<String<A>, OutOfMemory> needs Alloc<A>
    fn free(value: String<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A>
}

fn saveDiagnostic<A>(reason: &str, alloc: &mut Allocator<A>)
    -> Result<String<A>, OutOfMemory> needs Alloc<A> {
    String.concat(&["grep: ", reason], alloc)
}

fn writeDiagnostic<A>(message: String<A>, alloc: &mut Allocator<A>)
    -> Result<Unit, WriteError> needs Diagnostics, Free<A> {
    let written = Diagnostics.line(bytes(message.asStr()))
    String.free(move message, alloc)
    return move written
}
```

`String.concat` takes a borrowed slice of text views. Sum their byte
lengths with checked arithmetic before copying. Request storage once
for a nonempty result and copy each part into its final position.
An empty result needs no request. Treat an unrepresentable size as
`OutOfMemory` for this experiment. On failure no owner escapes.

For `"grep: "` and `"café"`, the request is for 6 + 5 = 11 bytes.
The temporary array holds two references. The caller can refill the
source buffer as soon as the last borrow of the reason ends. To keep
just the reason, pass `&[reason]`.

`writeDiagnostic` takes the owner. Its `asStr()` borrows the initialized
text without a scan or copy. Saving the write result lets both paths
reach [explicit cleanup](0014-explicit-cleanup.md). Adding `?` to the
write would skip the release on failure. Freeing storage makes no
[allocation request](0004-allocation.md).

### When the pieces arrive over time

```text
impl String<A> {
    fn empty() -> String<A>
    fn asStr(&self) -> &str from self
    fn appendWithinCapacity(&mut self, part: &str) -> Result<Unit, Full>
    fn appendGrowing(&mut self, part: &str, alloc: &mut Allocator<A>)
        -> Result<Unit, OutOfMemory> needs Alloc<A>, Free<A>
}
```

`String.empty()` starts with zero capacity and makes no request.
Every owner still needs a release or transfer, even if it stays empty.
Both appends take valid text and either copy the whole part or leave
the string unchanged. With one spare byte, appending `"é"` must never
leave just `0xC3` in the string.

The caller can forbid growth with `appendWithinCapacity`. With
`appendGrowing`, search for the allocator argument to find where
growth is possible. [`Free<A>`](0028-resource-effects.md) covers
replacement of the old block. To predict an actual request, follow earlier
writes and check the remaining capacity.

Try the same diagnostic with two separate appends.

```text
fn showDiagnostic<A>(reason: &str, alloc: &mut Allocator<A>)
    -> Result<Unit, OutOfMemory | WriteError>
    needs Alloc<A>, Free<A>, Diagnostics {
    let mut message = String.empty()
    let result = attempt -> Result<Unit, OutOfMemory | WriteError> {
        message.appendGrowing("grep: ", alloc)?
        message.appendGrowing(reason, alloc)?
        Diagnostics.line(bytes(message.asStr()))?
        Ok(())
    }
    String.free(move message, alloc)
    return move result
}
```

The [attempt](0016-typed-blocks.md) keeps both growth failures and the
write failure on the same cleanup path. With all parts available at
once, `concat` avoids a possible second request and copying the prefix
again. With parts arriving in a loop, appending lets the caller reuse
each input buffer immediately.

## Alternatives and open questions

A separate `StringBuilder` could consume itself to produce an immutable
`String`. That adds a conversion and another type to trace. Both would
promise valid UTF-8 after each append. Keep one owner. For raw
chunks that split a character, keep using `Buffer`.

A future conversion could reuse a compatible owned buffer.

```text
fn intoString<A>(buffer: Buffer<A>) -> Result<String<A>, (Buffer<A>, Utf8Error)>
```

Success transfers the storage to the string. Failure returns the original
bytes and their [cleanup obligation](0019-cleanup-ownership.md). This
requires compatible storage and allocator rules. Keep it separate from
the borrowed `utf8` operation.

Formatting and interpolation remain open.

## Rust experiment

I tried the capacity check in Rust 1.96.1. The helper called
`push_str` only if the whole part fit. Otherwise it returned `Full`
or sent a request to a test function that always rejected growth.
With seven bytes of capacity, both failures preserved `"grep: "`.
With eight, the append produced `"grep: é"` without a growth request.
This models the branch before a write. It does not test an allocator.

I saved `let view = s.as_str();` and printed `view` later. Between these
lines, Rust rejected `s.push_str("é")` with E0502 and `drop(s)` with E0505.

## Checks for the prototype

1. Save `"grep: café"`, overwrite the input and print the saved message.
   Count one request for 11 bytes and one release. Reject the request
   in a second run and check that the caller receives no owner.
2. Start with `"grep: "` in seven bytes of capacity. Appending `"é"`
   within capacity returns `Full` with zero requests. Reject growth
   on the next attempt and expect `OutOfMemory`. Both leave six bytes.
   Repeat with eight bytes of capacity and expect success without growth.
3. Inject a failed write in both examples. Check for one release of
   the final allocation. Reject a return that bypasses it.
4. Save `message.asStr()`. Reject either append or a release before
   the last use of that view. Reject `copy message`.

## Compiler evidence

Run `cargo test --locked owned_strings`. The interpreter records the
size and contents of released blocks. The native tests run under
AddressSanitizer and UndefinedBehaviorSanitizer with a host that checks
the first request size and counts requests, releases and writes.

- [Concatenation](../../tests/programs/string-concat.alu) takes one
  11-byte block. Changing the first byte of the input before output
  leaves the saved diagnostic intact.
- [Two appends](../../tests/programs/string-append.alu) request six
  bytes and then twelve under the current doubling policy. The tests
  fail each request and the write separately.
- [Seven and eight bytes](../../tests/programs/string-capacity.alu)
  exercise both sides of the capacity check. `clear()` keeps the block
  and resets the initialized prefix to empty text.
- [Empty parts](../../tests/programs/string-empty.alu) exercise borrowed
  arrays of text views. Returning a local array would outlive its storage.
  Returning one element can be safe when its source outlives the call.

The checker infers the identity of `String.empty()` when the function
has one allocator identity. With two identities, use
`let mut message: String<A> = String.empty();`. The runtime uses the
same block layout for both owners. Their distinction stays in the checker.
