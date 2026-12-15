# Can two mutable views share one byte buffer?

[ADR 0055](../adr/0055-disjoint-borrows.md) allows direct borrows of
separate bytes and contiguous ranges in a built-in byte array or slice.
[ADR 0054](../adr/0054-borrow-conditions.md) settles when a branch
rules out a conflicting access. Here both borrows can be live at once.
The [split contract experiment](split-contracts.md) follows the views
across a function call.

```text
let n = buffer.len()
if i < n && j < n && i != j {
    let a = &mut buffer[i]
    let b = &mut buffer[j]
    swap(a, b)
}
```

Search for `&mut buffer[` and follow both bindings to `swap`.
The first two comparisons establish [bounds](../adr/0041-indexing-and-arithmetic.md).
The third establishes separation. If the caller already knows `i < j`
and `j < n`, those two facts suffice. A caller that only needs to
swap two bytes can use a library operation. The borrowing question
matters for any helper that takes two mutable references.

## A use in grep

Suppose a variant of [grep](../../examples/grep.alu) keeps a prefix in
its stack array and reads into the unused suffix. Assume `used` is an
offset into that array and `inspect` borrows its argument.

```text
let n = chunk.len()
if used < n {
    let prefix = &chunk[0..used]
    let tail = &mut chunk[used..n]
    let count = Input.read(tail)?
    inspect(prefix)
    // Continue with count bytes in the suffix.
}
```

The read can write byte `used`. The prefix ends just before it.
Changing the argument to `&mut chunk` would let a handler overwrite
the prefix. Reject that edit even if the current handler happens to
leave the prefix untouched. The pilot itself still reads whole chunks.

## How other languages separate accesses

- [Deterministic Parallel Java, section 3.3.4](https://dpj.cs.illinois.edu/DPJ/Download_files/DPJSpecification.html#htoc24)
  compares array indices in region paths. Its rules recognize distinct
  constants and a special negation form. Alunan could also use ordinary
  comparisons in the surrounding code.
- [Descend, pages 10 and 11](https://steuwer.info/files/publications/2024/PLDI-2024.pdf#page=10)
  provides `take_left` and `take_right` views. Its compiler translates
  the views into indexing operations over the original array. Grep
  can express the same split with two half-open ranges.
- [Arr-O-Matic, figure 2](https://arxiv.org/pdf/1905.13716v2#page=8)
  splits permission to use an array without moving the data. A split
  can even give one user the even positions and another the odd ones.
  A single interval cannot describe that layout. Leave strides for a
  separate design.
- [Low*](https://fstarlang.github.io/lowstar/html/Libraries.html#the-modifies-clauses-library)
  lets a function state that its buffers occupy disjoint locations
  and specify which locations it modifies. For a pair of Alunan
  `&mut` parameters, require separation at the call without an
  additional programmer-written proof.

## Rust comparison

Run the Rust examples and the Alunan model from the repository root.

```sh
rustdoc --edition=2024 --test docs/research/disjoint-borrows.md
uv run --script docs/research/disjoint_borrows.py
```

Rust 1.96.1 rejects the guarded swap with E0499. Both references
remain live at the call. The [Rustonomicon](https://doc.rust-lang.org/nomicon/borrow-splitting.html)
explains why the compiler treats slices differently from struct fields.

```compile_fail,E0499
fn swap_if_distinct(buf: &mut [u8], i: usize, j: usize) {
    if i < buf.len() && j < buf.len() && i != j {
        let a = &mut buf[i];
        let b = &mut buf[j];
        std::mem::swap(a, b);
    }
}
```

Rust offers [`split_at_mut`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_mut)
for one partition and [`get_disjoint_mut`](https://doc.rust-lang.org/std/primitive.slice.html#method.get_disjoint_mut)
for a checked group of indices or ranges. The latter returns an error
on overlap or invalid bounds. It checks pairs of requests, so the
number of comparisons grows quadratically with the group size.

```rust
let mut buf = *b"abcd";
let (prefix, tail) = buf.split_at_mut(2);
tail.fill(b'x');
assert_eq!(prefix, b"ab");

let [a, b] = buf.get_disjoint_mut([0, 3]).unwrap();
std::mem::swap(a, b);
assert_eq!(&buf, b"xbxa");
assert!(buf.get_disjoint_mut([1, 1]).is_err());
assert!(buf.get_disjoint_mut([0, 4]).is_err());
```

## Empty ranges expose a policy choice

Rust's [range check](https://doc.rust-lang.org/src/core/slice/mod.rs.html#5796-5806)
rejects `2..2` inside `0..4` but permits `0..0` and `4..4` beside
that same range. Alunan asks a single question. Can both
views access a common byte? For valid ranges `a..b` and `c..d`,
overlap requires all four comparisons.

```text
a < b && c < d && a < d && c < b
```

The first two exclude empty ranges. Z3 also checked that the formula
agrees with `max(a, c) < min(b, d)` for all ordered integer endpoints.
Empty views still depend on the owner. Keep the allocation live and
stable until their last use.

The following test compares Rust's result with byte intersection for
every ordered pair of valid ranges at lengths zero through eight.
Of 4,917 pairs, 420 differ. Every difference involves an empty range
strictly inside a nonempty one.

```rust
let mut pairs = 0;
let mut differences = 0;
for n in 0..=8 {
    let mut buf = vec![0u8; n];
    let ranges: Vec<_> = (0..=n).flat_map(|i| (i..=n).map(move |j| i..j)).collect();
    for x in &ranges {
        for y in &ranges {
            pairs += 1;
            let share_byte = x.clone().any(|i| y.contains(&i));
            let rejected = buf.get_disjoint_mut([x.clone(), y.clone()]).is_err();
            if rejected != share_byte {
                assert!(rejected);
                let (empty, other) = if x.is_empty() { (x, y) } else { (y, x) };
                assert!(empty.is_empty());
                assert!(other.start < empty.start && empty.start < other.end);
                differences += 1;
            }
        }
    }
}
assert_eq!((pairs, differences), (4917, 420));
```

## What the Alunan model establishes

The [probe](disjoint_borrows.py) parses two direct borrows of a
single byte slice. It assumes `n` is the current length and both views
remain live. It checks each borrow's bounds first. For an element
at `i` it uses the mathematical interval `i..i+1`. No machine
addition is necessary. For each pair with at least one mutable view,
it asks Z3 whether the guard permits overlap. It accepts a pair only
when overlap is impossible. The program keeps its explicit guard.

The 15 cases cover seven proofs of separation, one shared pair,
four conflicts and three bounds failures. They include reassignment
of `j` after checking `i != j`. The first borrow keeps its original
offset. The second uses the current value of `j`. A separate check
compares the interval formula against actual sets of byte positions
for the same 4,917 pairs.

## Limits for the first implementation

- Start with direct indexing of built-in byte arrays and slices. A
  user-defined indexing method could return the same storage for
  different indices.
- Compare every conflicting pair through its [last use](../adr/0012-ownership.md).
  Two shared reads can overlap. A whole-buffer write, resize, move
  or release must respect every live view. A spare capacity check
  alone does not grant permission to mutate the owner.
- Track the original storage and offsets. For example, byte zero of
  `buffer[2..6]` is byte two of `buffer`. Reject uncertain overlap
  until the checker can translate nested views to the same coordinates.
- Treat a direct byte borrow as access to that byte. Constructing a
  temporary exclusive reference to the entire parent for the second
  borrow would conflict with the first. Verify the [native translation](../adr/0039-native-backend.md)
  before assuming the backend preserves disjoint access.

The probe does not check lifetimes, discover aliasing between different
bindings or generate code. The byte rule alone cannot settle those cases.

## Compiler checks

Run these commands from the repository root.

```sh
cargo test --locked disjoint_writes
cargo test --locked mutable_slices
cargo build --locked
printf 'abcdef' | target/debug/alunan run tests/programs/split-input.alu
target/debug/alunan dump-c tests/programs/split-indices.alu
```

[The input example](../../tests/programs/split-input.alu) passes
`data[1..7]` to `fill`. The two-byte prefix occupies bytes 1 and 2.
The reader can change bytes 3 through 6. Both engines print the
following lines, including a final LF.

```text
.L.R....
R.
abcd
.R.abcd.
```

The [range test](../../src/adr_0055_disjoint_borrows.rs) constructs
all ten ordered ranges within three bytes and checks all 100 pairs
against explicit sets of byte indices. The
[native test](../../tests/native_grep.rs) also checks the empty view
inside a nonempty one, raw bytes and read failure under sanitizers.

For the swap, the solver uses `i != j` and the mathematical endpoints
`i+1` and `j+1`. Bounds and overflow still need separate proofs.
An arithmetic expression in an untaken branch cannot establish a fact
about a parameter elsewhere. The compiler loses precision if a join
merges different offsets or a function returns a view with an unknown
start. After a join it can reserve the whole parent. For a returned
view it reserves the argument range. The [named views](../../tests/programs/named-slices.alu)
let the caller write byte zero while `last(right)` stays live. The
signature permits the result to cover any part of `right`, so a
write to either byte of `right` fails before the final use.
