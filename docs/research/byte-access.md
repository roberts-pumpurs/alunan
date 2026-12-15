# What does a byte reference do?

In `let a = &mut data[i]`, the caller borrows one byte. Passing
`a` onward must preserve that borrow. A separate operation reads a
copy of the byte or writes a replacement. Neither operation changes
where `a` points.

## Compare the spellings

Run `python3 docs/research/pilot/dereference.py` from the repository
root. The script constructs the same swap five ways and counts literal
matches across the 100 Alunan programs at `f88e298`. It includes spaces
and semicolons in the character count. It counts existing uses of each
token, including comments. These figures measure source length and
search collisions. They say nothing about how quickly readers learn
the spelling.

| One step of the swap | Entire swap body, characters | Existing matches |
| --- | ---: | --- |
| `*a = *b` | 32 | 0 for `*` |
| `a.* = b.*` | 36 | 0 for `.*` |
| `a.value = b.value` | 52 | 0 for `.value` |
| `a.write(b.read())` | 52 | 8 for `.read(`, 1 for `.write(` |
| `a.set(b.get())` | 46 | 0 for either method |

[Rust's prefix operator](https://doc.rust-lang.org/reference/expressions/operator-expr.html#the-dereference-operator)
can use `Deref` or `DerefMut`. Its
[method lookup](https://doc.rust-lang.org/reference/expressions/method-call-expr.html)
can follow references automatically. Those are separate choices.
Alunan requires the access in source. A mere `a` never supplies a
`u8` when its type is `&mut u8`.

[Zig's pointer syntax](https://ziglang.org/documentation/master/#Pointers)
puts `.*` after the address expression. Its
[slice field](https://ziglang.org/documentation/master/#Slices) `.ptr`
extracts a pointer even when the slice has no elements. Extracting the
address and accessing a byte have different safety requirements. A
checked reference to the first byte needs a nonempty slice.

[F# reference cells](https://learn.microsoft.com/en-us/dotnet/fsharp/language-reference/reference-cells)
use a named property. [Rust's Cell](https://doc.rust-lang.org/std/cell/struct.Cell.html)
illustrates separate get and set operations. Both are comparisons of
syntax only. Alunan still requires exclusive access for writes.
`.set(` singles out a write with a literal search. Postfix `.*`
keeps assignment syntax and takes ten fewer characters across the
three statements. To distinguish reads from writes, inspect which
side of the assignment contains `.*`.

## Check the compiler

Run `cargo test --locked byte_reference` and
`target/debug/alunan dump-c tests/programs/byte-swap.alu`.
The [swap](../../tests/programs/byte-swap.alu) takes two exclusive
references. The compiler checks the two bounds and the inequality
where the caller borrows the bytes. Its C function takes two byte
pointers and performs two byte loads and two stores. It needs no
lengths or overlap checks. Removing the guard in the caller leaves
[an aliasing possibility](../../tests/programs/byte-alias.alu).

We chose `.ptr` to borrow the first byte and `.*` to access it.
The spelling makes a write look like the other assignments in a
function. A search for `.ptr` locates borrows whose safety depends
on a nonempty view. A search for `.*` locates accesses, including
references obtained by index.

### Native comparison

The method prototype used `let old = a.get(); a.set(b.get()); b.set(old)`.
Its generated C measured 7,372 bytes for the test program. The postfix
version measured 7,355 bytes. Clang 21.0.0 on arm64 macOS produced
identical assembly at `-O2`. Exporting the swap for inspection also
produced identical assembly. The function had two `ldrb` instructions,
two `strb` instructions, a move for the unit result and a return.

Repeat the postfix measurement after `cargo build --locked`. The
substitution exposes the first function so Clang keeps it even if
it can compute the output of the entire example at compile time.

```sh
target/debug/alunan dump-c tests/programs/byte-swap.alu > target/byte-swap.c
wc -c target/byte-swap.c
sed 's/^static uint8_t f0(/uint8_t f0(/' target/byte-swap.c |
    xcrun clang -O2 -S -x c - -o target/byte-swap.s
grep -A9 '^_f0:' target/byte-swap.s
```

The method prototype was temporary. The checked-in test checks the
postfix version and runs it under the address and undefined behavior
sanitizers. It compares the result with the interpreter.
