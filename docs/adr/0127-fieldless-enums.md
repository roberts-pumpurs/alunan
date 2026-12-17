# 0127. Use fieldless enums as values

Status: Accepted for the prototype

## Question

Can a WebSocket caller pass a close opcode where the receiver expects
the server role? Which byte does the server send for a close frame?

```sh
rg -n 'enum Role|enum Opcode|fn wire|fn parseOpcode|fn receive' examples/websocket/src
rg -n 'Opcode.Close|Role.Server' examples/websocket/src/{frames,bin/server}.alu
```

The [server](../../examples/websocket/src/bin/server.alu) names its
role. The signature of [receive](../../examples/websocket/src/frames.alu)
answers the first question. Follow `Opcode.wire` to see why
`Opcode.Close` produces byte 8. This adds one lookup when reading the
send site. It puts the wire mapping in one place and lets the compiler
catch a missing case when a declaration changes.

## Decision

An enum whose variants have no payloads is a distinct value type.
Use the declaration to determine identity. An alias preserves that
identity. Enums with identical variant names still differ.

```text
enum Role { Client, Server }

fn accepts(role: Role, masked: Bool) -> Bool {
    masked == (role == Role.Server)
}
```

Pass a value by copying it. Store it in a record, assign it to a
mutable place, bind an immutable value to a callback or return it
directly or through `Ok`. Equality and inequality require the same
enum on both sides. A match names every variant exactly once.
There is no integer conversion, ordering or arithmetic on variants.

Keep the existing [error rules](0009-recoverable-errors.md) for
`Err` and error bindings. A [named value](0160-enum-causes.md) can
supply an error cause. Matching a result can still transfer an
owned failure. A declaration with even one payload variant stays
outside this value subset. Methods on records can use enum fields.
An [enum method](0129-enum-methods.md) takes its receiver by value.

## Representation and checks

The [checker](../../src/adr_0043_refinement_aliases.rs) gives each
fieldless declaration an identity and variant count. It shares the
existing enum table with errors, which limits a program to 56 declared
enum families before generated cleanup errors. The native backend
uses an unsigned ordinal, one byte through 256 variants, two bytes
through 65,536, then a target word. Only the ordinal travels with a
value. Its representation is private to the build. Code that writes
bytes must choose its wire values explicitly.

Run `cargo test --locked --test packages fieldless`. The
[program](../../tests/fieldless.alu) exercises a mutable record,
a callback and both outcomes of a parser in the interpreter and a
native executable. The [negative cases](../../tests/packages.rs)
mix roles and opcodes, pass a raw byte, compare by order, and omit
or repeat match arms.
