# 0224. Iterate by calling a named cursor's next method

Status: Proposed

Primary scope: [Language guarantees](README.md#language-guarantees).

## Question

Can a search stop at the first zero byte and leave the next byte for
another parser? Can the caller refill the input before that second read?

```sh
rg -n 'fn containsZero|data\[i\]' tests/programs/obligations.alu
rg -n 'Input\.read|i < n|chunk\[i\]|pending\.clear|defer' examples/stream.alu
rg -n 'fn skipZero|cur\.next|impl ByteCursor|from data' tests/programs/value-cursor.alu
```

[The indexed search](../../tests/programs/obligations.alu) returns a
Boolean and loses its position. In [the stream reader](../../examples/stream.alu),
follow `n` to the bound on `Input.read`. Only the first `n` bytes belong
to this read. Follow the slices passed to `report` to see why the next
read can overwrite `chunk`.

## Decision

An iterator is an ordinary value that stores a position. Call this
value a cursor. A step by value returns `Option<u8>` or
`Result<Option<u8>, E>`. A concrete cursor can lend a shared view with
`next(&mut self) -> Option<Bytes> from self`. A concrete adapter can own
its input cursor.

```alunan
struct ByteCursor { data: Bytes, at: usize }

fn byteIter(data: Bytes) -> ByteCursor from data {
    ByteCursor { data: data, at: 0 }
}

impl ByteCursor {
    fn next(&mut self) -> Option<u8> {
        let i = self.at;
        if i >= self.data.len() { return None; }
        self.at = i + 1;
        Some(self.data[i])
    }
}

fn skipZero(cur: &mut ByteCursor) -> Bool {
    for byte from cur.next() {
        if byte == 0u8 { return true; }
    }
    false
}
```

With `let mut cur = byteIter(b"a\0b");`, `skipZero(&mut cur)` returns
`true`. The next `cur.next()` returns `Some(b'b')`. The update precedes
the body. A reader must follow `cur` to its type and read `next` to
learn how far it advances. A search for `next(` finds both manual
steps and loops. A search for `for` alone misses the manual steps.

### What the loop does

Accept `for name from cursor.next() { ... }` and the same call with
a trailing `?`. Require a mutable local or an exclusive parameter as
the receiver. Resolve the method as for a direct call and require
`&mut self` as its only parameter. Reject ambiguous methods, bare
collections and `byteIter(data).next()` in the header. Bind the cursor
once before the loop so the header cannot restart it on every step.

1. Borrow the cursor exclusively for one call. Evaluate the written
   `?` if present. Require the resulting type to be `Option<T>`.
2. On `Some`, bind the payload once in a fresh body scope. On `None`,
   leave the loop. Never read ahead or poll again on that exit.
3. On fallthrough, leave the body scope and repeat. A `break` leaves
   the innermost loop. A return leaves the function. Both preserve
   the cursor's last update. Neither calls `next` again.

Use the same graph as a call followed by an exhaustive
[`match`](../../src/adr_0036_compiler_architecture/lower/matching.rs)
inside a loop. Keep the header span on the call and the back edge.
Reuse [loop exits and cleanup](../../src/adr_0036_compiler_architecture/lower.rs).
The [grammar](../../src/adr_0062_parser_architecture/grammar.lalrpop)
expands the byte loop into a `match` with a `break` on `None`.
The loop has no result or `continue` statement.

### Composition and exhaustion

Pass, return and store cursors under the ordinary
[move and copy rules](0013-moves-and-copies.md). An adapter owns its
state and asks its input for only the items it needs.

```alunan
struct Prefix { inner: ByteCursor, left: usize }

impl Prefix {
    fn next(&mut self) -> Option<u8> {
        if self.left == 0 { return None; }
        match self.inner.next() {
            Some(byte) => { self.left -= 1; Some(byte) },
            None => { self.left = 0; None },
        }
    }
}

fn prefix(data: Bytes, limit: usize) -> Prefix from data {
    let cur = byteIter(data);
    Prefix { inner: move cur, left: limit }
}
```

Moving `cur` into `Prefix` rules out another use of `cur`. Construction
reads no bytes. With `let mut first = prefix(data, 2);`, the loop
`for byte from first.next() { break; }` consumes at most one byte.
If the body runs, one request remains. A zero limit leaves the input
untouched.

For core cursors, require every call after exhaustion to return
`None` without another input request. `ByteCursor` stays at the end.
`Prefix` records the first `None` in its existing count. This also
works if the inner source can resume after `None`.
An arbitrary user method can return `Some` on a later manual call.
The compiler cannot assume otherwise or skip that call. A new loop
makes a new request at the cursor's current position.

### Effects and errors

A fallible step returns `Result<Option<T>, E>`. Here `Input` and
`ReadError` come from [the stream reader](../../examples/stream.alu).
This example reads one byte per request to expose the order of effects.

```alunan
struct Reader { ended: Bool }

impl Reader {
    fn next(&mut self) -> Result<Option<u8>, ReadError> needs Input {
        if self.ended { return Ok(None); }
        let mut buf = [0u8; 1];
        let n = Input.read(&mut buf)?;
        if n == 0 {
            self.ended = true;
            return Ok(None);
        }
        Ok(Some(buf[0]))
    }
}

fn scan(src: &mut Reader) -> Result<Bool, ReadError> needs Input, Stall {
    for byte from src.next()? {
        if byte == 0u8 { return Ok(true); }
    }
    Ok(false)
}
```

Reject `for byte from src.next()` here. An error is neither a byte
nor exhaustion. The written [propagation marker](0050-explicit-propagation.md)
sends it to the nearest enclosing `attempt` or function. No body runs
on that step. The loop neither retries nor rolls back a failed call.
Use a manual `match` to choose a recovery policy. Preserve the usual
rules for a typed raise, panic and calls with two ways to fail.

Check construction, each step and the body as ordinary calls. A
handler around construction alone cannot handle a later read. Follow
`Input` to `StandardInput` to find `Stdin`. Add a call to `report`
with `?` in a loop over lines and the caller must also account for
`Output` and `WriteError`. Keep `Suspend` and all loans across a
suspending call.

Use ordinary traits when callers need more than one implementation.
For example, a single step can work with any byte source.

```alunan
trait ByteSource<F> {
    fn next(&mut self) -> Result<Option<u8>, ReadError> needs F;
}

fn nextIsZero<F, S: ByteSource<F>>(src: &mut S)
    -> Result<Bool, ReadError> needs F {
    match src.next()? {
        Some(byte) => Ok(byte == 0u8),
        None => Ok(false),
    }
}
```

To use `Reader` here, replace `impl Reader` with
`impl ByteSource<{Input}> for Reader`. Apply the
[declared effect bound](0084-trait-effect-bounds.md) even when a
particular body uses fewer services. Specialize by receiver. No
handler, permission or return context selects an implementation.

### Progress

A call can finish every time and still produce a byte forever.
Keep the [termination checks](0045-termination.md) on the call and on
the enclosing loop separately.

* For a finite cursor, compare one unsigned field at call entry and
  at every `Some` return. Prove a strict change in the same direction
  on every such path, with checked arithmetic. Exclude
  writes to that field through the body or aliases on paths that
  repeat. For `ByteCursor`, `i < data.len()` proves both the read and
  the increment safe. For `Prefix`, `left` decreases even if the inner
  cursor has no bound. Neither cursor needs `Stall` for repetition.
* For a stream, use [the read analysis](0152-stream-helpers.md)
  on paths that produce an item. Every path back to the header
  must cross a successful checked read. In `Reader`, the early
  `Ok(None)` needs no read because it cannot repeat. Require `Stall`
  because the input can keep arriving.
* Reject a repeating loop without either proof, even with `Stall`.
  A trait signature alone proves neither. A generic caller can pull
  once or use a counted `while` with its own limit. Reject a generic
  unbounded traversal before specialization. A buffered reader that
  alternates reads and cached items still needs separate outer and
  inner loops as in the stream reader.

The [checker](../../src/adr_0045_termination.rs) uses the field rule
for byte cursors and equivalent manual pull loops. A fallible step can
also use the read rule. The short form hides the counter test. A diagnostic
should name the field and the return or write that prevented the proof.

### Loans and cleanup

The cursor in `let mut cur = byteIter(&chunk[0..n]);` borrows that
range through its last use. A byte is an independent scalar. Keep
the byte after refilling the array, but reject a refill followed by
another use of `cur`. The refill would change the unread input.

A lending step can instead tie a view to this call's receiver using
[a return source](0024-permission-aliases.md). For example, a cursor
over adjacent pairs can advance by one and lend two bytes at a time.

```alunan
struct Pairs { data: Bytes, at: usize }

impl Pairs {
    fn next(&mut self) -> Option<Bytes> from self {
        let i = self.at;
        let data = self.data;
        if i >= data.len() { return None; }
        if data.len() - i < 2 { return None; }
        self.at = i + 1;
        Some(&data[i..i + 2])
    }
}
```

On `b"abc"`, the two views overlap at `b'b'`. Allow each view's
last use before the next step. Reject the following order.

```alunan
let saved = pairs.next();
discard pairs.next();
match move saved { Some(view) => { discard view.len(); }, None => {}, };
```

The second call needs exclusive access while `saved` can still read
through the first loan. Trace [loans](0060-loan-analysis.md) through
the option, matches, derived slices and the loop back edge. An
exhausted branch carries no view. A break can leave a view live only
while its source stays valid. Reject returning a loan into a local
cursor. This conservative `from self` rule also prevents keeping two
views of immutable backing bytes. Use direct slices of the original
input when they must coexist.

The loop borrows the cursor. Its owner still owes any
[explicit release](0014-explicit-cleanup.md). In the stream reader,
`defer Buffer.free(move pending, alloc);` belongs outside the loop.
A break leaves `pending` usable. A body-local [defer](0052-defer.md)
runs before the next step or on exit from that body. An error from
`next` enters no body. A body error runs reached releases in reverse
order through the propagation destination. Reject a release that
invalidates a live view or a move that competes with a defer.
The loop never closes a file on the caller's behalf. Use
[`finish`](0018-finish.md) when both the scan and close can fail.

## Evidence and alternatives

### Rust

Rust's [iterator contract](https://doc.rust-lang.org/std/iter/index.html)
uses a single item type and a mutable `next`. Its
[`take` adapter](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.take)
limits the items a consumer sees. Keep the single pull and test the
stronger operational requirement that a zero limit performs no read.

Rust's [loop expansion](https://doc.rust-lang.org/reference/expressions/loop-expr.html#iterator-loops)
calls [`IntoIterator::into_iter`](https://doc.rust-lang.org/std/iter/trait.IntoIterator.html)
once, then polls the result. The input type can itself be a reference.
In [trevor's vector example](https://users.rust-lang.org/t/for-loop-permanently-borrows-immutable-vector/98713),
the author mistook a move for a lasting borrow and tried cloning the
vector. [Elbows reported the same surprise with a range](https://users.rust-lang.org/t/for-loops-and-ownership/1197).
With `for byte in data`, a reviewer would need to find the conversion
to answer who keeps `data`. Write `byteIter(data)` once and keep
ownership transfers visible with `move`.

Rust permits [resumption after `None`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#tymethod.next).
[`FusedIterator`](https://doc.rust-lang.org/std/iter/trait.FusedIterator.html)
adds the stronger guarantee. In the [discussion of that guarantee](https://internals.rust-lang.org/t/pre-rfc-iter-fused-trait/2278/6),
bluss reported finding adapter bugs with inputs that resumed. Test
adapters with `Some, None, Some` even though core sources stay exhausted.
Avoid a hidden Boolean on every cursor.

[Rust's associated type proposal](https://rust-lang.github.io/rfcs/1598-generic_associated_types.html)
ties each lent item to one call and uses overlapping mutable windows
as motivation. The [Rust team's stabilization report](https://blog.rust-lang.org/2022/10/28/gats-stabilization/)
described borrow checker limits in a lending filter. In 2025,
[felstead's tree traversal](https://users.rust-lang.org/t/borrow-scope-in-gat-lending-iterator-seems-to-extend-beyond-where-it-should/130442)
hit a conflict when returning a child borrow on one branch and
replacing the child on another. Start with concrete shared views.
Require a branch-sensitive test before generalizing lending adapters.

### Go and Alunan callbacks

[Go's range statement](https://go.dev/ref/spec#For_range) passes a
`yield` function to the producer. After a break, `yield` returns false
and the producer must stop. [The design discussion](https://github.com/golang/go/discussions/56413)
shows the benefit for a recursive tree walk. The producer's call stack
holds the path. A pull cursor must store that path itself.

[Alan Donovan proposed a diagnostic](https://github.com/golang/go/issues/65795)
for producers that ignore the reply. Converting to pull with
[Go's `iter.Pull`](https://pkg.go.dev/iter#Pull) also obliges the
consumer to call `stop` on early exit. Keep the consumer in charge
of the next call. No producer remains suspended between steps.
Keep [`visitLines`](../../src/library/visitLines.alu) for whole scans.
Its Boolean records a match and deliberately allows more visits.
Changing it to mean stop would change existing programs.

## Adoption and checks

### Stage 1. Value cursors

The [byte scan](../../tests/programs/value-cursor.alu) compares `skipZero`
with an indexed search. The [interpreter and native test](../../tests/native_grep.rs)
checks one call for empty input, one for a single zero and two for
`b"a\0b"`. After a `break` at that zero, the next call returns
`Some(b'b')`. A stored [option](../../src/adr_0059_compiler_data.rs)
can also pass through a function and a `match`. The native backend
uses a 16-bit integer for `Option<u8>` and reserves 256 for `None`.
In `lastByte`, [let-else](0227-let-else.md#prototype-checks) must bind
255 after the loop stops at zero. Only the following pull may take
the exhaustion branch.

For a repeating loop, the [checker](../../src/adr_0045_termination.rs)
excludes fields the body can write on a path back to the header.
The [solver](../../src/adr_0061_constraint_checking.rs) compares
the remaining `usize`, `u32` and `u64` fields with their values at
method entry. One field must increase on every `Some` return or
decrease on every `Some` return. The comparison runs at compile time.
The same rule applies to a `loop` whose first statement matches
`cur.next()` directly. The `None` arm must exit before the back edge.

The [diagnostic tests](../../tests/incremental.rs) change the method
and the loop body after a successful check. They cover a stalled
step, a change of direction, direct and aliased resets, use after
move and a missing effect. A single pull needs no progress proof.
The header requires a named receiver. It rejects temporary receivers
and `?` on a step that returns `Option<u8>` directly.

### Stage 2. Composition

Can a second loop over `first` read past the first `None`? Follow
`first` to [the adapter](../../tests/programs/prefix-cursor.alu), then
read both `next` methods.

```sh
rg -n 'impl (Prefix|ByteCursor)|move cur|inner\.next|self\.left|first\.next' tests/programs/prefix-cursor.alu
rg -n 'prefix_cursor' tests/native_grep.rs tests/incremental.rs
```

[Method resolution](../../src/adr_0036_compiler_architecture/lower/records.rs)
accepts a direct field of a named receiver for an inherent
`next(&mut self) -> Option<u8>` call. The field must hold a concrete
struct without owned resources. The loop header still needs a name.
The call borrows only `inner`, so the proof that `left` is positive
survives the call. The [interpreter](../../src/adr_0036_compiler_architecture/interpret.rs)
follows the field address to the stored cursor. The native call passes
its address directly. Neither engine needs an exhaustion flag.

The [two engines](../../tests/native_grep.rs) agree with the indexed
scan for limits 0, 1 and 4 on three bytes. A break after `a` leaves
one request for `b` with a limit of 2. The resumption test changes
the second step of `ByteCursor` to advance and return `None`. After
another call and a new loop, the input position is still 2. Moving
the input out and calling it directly returns `c`.

The [edit tests](../../tests/incremental.rs) reject a missing decrement,
an unsafe subtraction, a reset on a repeating path and use of the
moved input. They also reject a shared `inner`, a conflicting borrow
of the adapter and a write to bytes still needed by the adapter.

To inspect both scans with unknown inputs, save the output of
`alunan dump-c tests/programs/prefix-cursor.alu` as `scan.c`.
Check the function numbers under the comments for `scan` and `indexed`.
Append these wrappers and run `xcrun clang -O2 -S scan.c`.

```c
_Bool scan(Bytes data, size_t limit) { return f2(data, limit); }
_Bool indexed(Bytes data, size_t limit) { return f3(data, limit); }
```

For the [unlimited scan](../../tests/programs/value-cursor.alu), wrap
`byteIter` and `skipZero` together so the call count stays local.

```c
_Bool scan(Bytes data) { R0 cur = f0(data); return f2(&cur); }
_Bool indexed(Bytes data) { return f1(data); }
```

On macOS arm64, Apple Clang 21 inlined both cursor scans. Each loop
loads one byte with `ldrb` and uses its end test for indexing, as
does its indexed counterpart. Neither scan allocates, calls a function
or stores an option. For `Prefix`, Clang selects the smaller of the
limit and the input length before the loop. It still decrements
`left` and increments the index. It compares both counters at exit
to produce the Boolean. The indexed loop advances the pointer and
counts down. These observations apply to this build.

### Stage 3. Fallible steps

Can the reader request another byte after the body fails? Follow
`src.next()?` to [the implementation](../../tests/programs/fallible-cursor.alu),
then follow `Input.read` to the handler installed in `main`.

```sh
rg -n 'ByteSource|src.next|Input.read|Script|calls|defer' tests/programs/fallible-cursor.alu
cargo test cursor
```

The handler counts requests. The [interpreter test](../../src/adr_0004_allocation/tests.rs)
and [native test](../../tests/native_grep.rs) record each release and
each line printed after the `attempt`. Both produce the same
[traces](../../tests/support/exit_scopes.rs).

| Script | Requests | Events in order |
| --- | ---: | --- |
| Byte 255, then `ReadError.Cancelled` | 2 | Free `work`, report cancellation, free `outer` |
| Zero count, then another byte available | 1 | Report exhaustion, free `outer` |
| Byte 255, then `BoundsError` in the body | 1 | Free `work`, report the body error, free `outer` |

To check the body failure, remove the release on the `getByte` error
edge in a temporary copy of the generated C. The program still returns
2 and prints `body`. The native trace loses the `-ii` line and records
only one release for two allocations.

After exhaustion, `nextIsZero` makes another call through the trait.
`Reader.ended` prevents another request. A generic caller can pull once.
Only a concrete method supplies a progress proof for a repeating loop.
The [read analysis](../../src/adr_0045_termination.rs) recognizes a direct
`Ok(None)` on a path without a read. That path still rules out using
the method as a read helper in a loop that repeats on every `Ok`.
The analysis does not track exhaustion through arbitrary stored options.

The [finite cursor](../../tests/programs/fallible-finite-cursor.alu)
uses a decreasing field and needs no imports or `Stall`. A guard reads
`&opt` before let-else consumes the option with `move opt`.
Both engines reserve 256 for `None` in the success payload. The error
tag stays separate. The
[field proof](../../src/adr_0061_constraint_checking.rs) checks every
returned byte, including 0 and 255.

The [edit tests](../../tests/incremental.rs) remove `Input`, `Stall`,
`needs F` and `?` separately. They also check missing suspension authority,
a caught read error that yields a byte, reuse after a move and a counter
reset through a mutable trait receiver. A direct `src.reset()` and a
generic `rewind(&mut src)` both invalidate the field proof. Either call
can precede a `break` because that path never repeats. The same invalid
edits fail on a clean check, a cached check, build, run and both
compiler dumps.

### Stage 4. Lending byte pairs

When can the caller advance `pairs` again? In
[the pair scan](../../tests/programs/lending-cursor.alu), follow
`from self` through `nextOrReset` to the last read of `tail`.

```sh
rg -n 'from self|nextOrReset|pairs\.next|move saved|tail|pause' tests/programs/lending-cursor.alu
cargo test lending_cursor
```

The [interpreter and native test](../../tests/native_grep.rs) checks
that empty input and `b"a"` yield no pairs and leave `at` at 0.
On `b"abc"`, the loop yields `b"ab"` and `b"bc"` and stops at 2.
The [progress proof](../../src/adr_0061_constraint_checking.rs)
represents `None` as `-1` and `Some` as the view length. It rejects a
step that returns a view longer than 255 bytes without advancing `at`.

The [loan checker](../../src/adr_0060_loan_analysis.rs) keeps the
whole receiver borrowed through the last use of a view returned
`from self`. A stored lifetime can still select a field's input.
In `nextOrReset`, the `None` arm resets the cursor before `move saved`.
The empty option carries no loan. The `Some` arm can reset the cursor
only on the path that discards the view and returns `None`.

The [edit tests](../../tests/incremental.rs) insert a second pull
before or after `pause()`. Both edits fail because `tail[0]` still
needs the view. The signature of `pause` permits suspension even
though the body returns immediately.
The tests also reject a view that escapes a local cursor, an implicit
option move and a counter reset on a repeating path. They compare cached
and clean diagnostics with run, build and both compiler dumps.

Can a task still use `tail` after another task runs? Search the
[connection handler](../../tests/library/task-output.alu) for
`tail`, `writeWhenReady` and `pairs.next`. The [native test](../../tests/library/task-output.py)
fills both output pipes. A third peer receives `556done` while two
writers wait. Draining stdout lets the first writer return `112done`.
Shutdown cancels the stderr write and the second writer returns
`334stop`. Each writer sends its saved byte before pulling the next
pair. Run `cargo test --locked --test packages task_output` to check
both replies and reject an early pull in the cancellation arm.

Lending loops accept an inherent method on a named cursor. The
[trait checker](../../src/adr_0036_compiler_architecture/resolve/traits.rs)
still rejects borrowed views and owners. Fallible loops and direct
calls on cursor fields still yield bytes by value.

Keep the byte scan in [core](0070-core-by-default.md) without a host,
allocator or runtime iterator interface. Defer a universal item type
parameter, borrowed trait results, mutable or resource-owning items,
implicit collection conversion, generators, asynchronous polling,
automatic collection and a general adapter library.
