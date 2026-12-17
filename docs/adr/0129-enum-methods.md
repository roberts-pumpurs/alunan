# 0129. Copy a fieldless enum into its methods

Status: Accepted for the prototype

## Question

When the server shuts down between frames, which close code does it
send? Can a caller accidentally use an opcode as the close code?

```sh
rg -n 'ReadError.Cancelled|CloseCode.GoingAway|code.frame' examples/websocket/src/frames.alu
rg -n 'impl CloseCode|fn payload|GoingAway =>|impl Opcode|fn wire' examples/websocket/src/frames.alu
```

The [frame loop](../../examples/websocket/src/frames.alu) calls
`session.fail(stream, CloseCode.GoingAway)`. The [server](../../examples/websocket/src/bin/server.alu)
sends `Opcode.Close` with that code's payload. Follow the two
[implementations](../../examples/websocket/src/frames.alu) to see the
opcode byte 8 and the payload bytes 03 e9 in hexadecimal, code 1001.
Only `CloseCode` has a `payload` method. The sender takes a
[validated frame](0155-bound-records.md#websocket-senders).
The peer's close payload goes through `closeFrame` before the echo.

## Decision

An inherent method on a [fieldless enum](0127-fieldless-enums.md)
takes `self` by value. The caller keeps its copy. A method can match
the value, call another method on it and return it. It cannot change
the caller's binding through `self`. Use a mutable struct for state
that changes across calls.

```text
impl Opcode {
    fn isControl(self) -> Bool {
        self == Opcode.Close || self == Opcode.Ping || self == Opcode.Pong
    }
}
```

Resolve the method by the original declaration and the method name.
Only the defining crate may add methods. An alias gives callers another
name for the same type. Two aliases cannot introduce the same method
twice. To trace a call such as `frame.opcode.isControl()`, first read
the type of `Header.opcode`. Searching for `fn isControl` alone can
find methods on unrelated types.

The [resolver](../../src/adr_0036_compiler_architecture/resolve/traits.rs)
checks the declaration and records method visibility. The
[caller](../../src/adr_0036_compiler_architecture/lower/records.rs)
looks up the type without evaluating the receiver. It then passes the
original expression as the first argument of an ordinary call. This
keeps field access, loans and effects subject to their usual checks.
No receiver pointer or runtime method table is needed.

## Prototype boundary

Call a method on a named value, a variant such as `Opcode.Close`, or
an enum field of a named record. Bind a computed value to a local
before calling a method on it. Payload enums and trait implementations
on enums remain outside this decision.

Run `cargo test --locked --test packages fieldless`. The
[fixture](../../tests/fieldless.alu) calls methods in the interpreter
and a native binary. The [package tests](../../tests/packages.rs)
cover private fields and methods, aliases, duplicate definitions,
foreign implementations and a missing effect.
