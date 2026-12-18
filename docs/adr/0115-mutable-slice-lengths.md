# 0115. Check the length of a mutable slice before a call

Status: Accepted for the prototype

Scope: [Language guarantees](README.md#language-guarantees)

## Question

Can the WebSocket client copy more bytes than its masking buffer holds?
Does the copy loop have to check the destination size again?

```sh
rg -n 'fn sendClient|copyBytes|xorCycle' examples/websocket/src/frames.alu src/library/bytes.alu
rg -n 'fn storeWord|fn expand|storeWord\(' examples/handshake-digest/src/lib.alu
```

Follow the slice endpoints at the call to the length requirement on
the [destination](../../src/library/bytes.alu). The two slices in
sendClient have the same length. The copy function can accept a larger
destination. A search for the function name alone misses the arithmetic
that establishes the requirement.

## Decision

Allow the same length comparisons on a mutable byte slice parameter as
on a shared Bytes parameter. A requirement can name earlier parameters.

```text
fn copyBytes(data: Bytes, dest: { b: &mut [u8] | data.len() <= b.len() }) -> Unit
```

The [resolver](../../src/adr_0036_compiler_architecture/resolve.rs)
keeps the exclusive reference and records the length condition.
[Lowering](../../src/adr_0036_compiler_architecture/lower.rs) checks
the actual slice at the call and assumes the condition on entry.
Mutating bytes cannot resize the slice. Keep the existing loan checks
for overlapping arguments. A callback with a stronger input requirement
cannot stand in for one accepting an arbitrary slice.

The [digest](../../examples/handshake-digest/src/lib.alu) requires exactly 20 output
bytes. Each word store requires four. A caller with unknown capacity
can branch once and lend an exact subslice. The checker erases the
proof operations. The ordinary slice still carries its address and
length. A fallible encoder such as Base64 can instead accept any
capacity and report Full when the next group cannot fit.

## Evidence

The [package tests](../../tests/packages.rs) change a two-byte subslice
to a one-byte subslice with a warm cache. Check, build and run reject
the call. The [codec fixture](../../tests/library/codecs.alu) exercises
the same rules on native and WASI targets, including both sides of
the digest padding boundary. The [WASI test](../../tests/wasi.py)
requires an empty import list for each codec component.
