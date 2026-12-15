# Which buffer does grep borrow after an if?

Can [grep](../../examples/grep.alu) move `pending.clear()` above
`report(line, pattern)?`? Try the search below.

```sh
rg -n 'let part|let line|pending\.bytes|report\(line|pending\.clear|defer' examples/grep.alu
```

With one read of `b"bark\n"`, `line` points into `chunk` through
`part`. With reads of `b"ba"` and `b"rk\n"`, grep appends `rk` to
`pending` and borrows the complete line there. Clearing before
`report` would invalidate the view in the second case. Refilling
`chunk` would invalidate it in the first.

## The common case in Alunan

Keep the pilot unchanged. Infer the possible sources of a local view.
The view still has type `Bytes`. The compiler can track the sources
without a runtime tag, an extra copy or a new annotation.

1. Check each arm of `if` or `match` separately. Reject a view into a
   local owner that dies when the arm ends.
2. Combine the possible sources of arms that reach the next statement.
   An arm that returns contributes no view there. A failed
   `appendGrowing(...)?` exits before `line` exists.
3. Reject an operation that conflicts with any possible live borrow.
   Keep the [field permissions](../adr/0023-mixed-field-borrows.md)
   separate. Borrowing one field need not block an unrelated field.
4. Follow derived views too. Reading a subslice through another
   binding still counts as a use. In grep, `report` retains nothing.
   The borrow ends on either return. Success can clear the buffer.
   Failure can run the [scheduled free](../adr/0052-defer.md).

This fits the [last-use rule](../adr/0012-ownership.md). At a branch
join, combine *possible sources* by taking their union. Keep only
[guaranteed facts](../adr/0034-general-refinements.md) that hold on
every incoming path. Both arms guarantee a readable slice. Only
the first lets us clear `pending` before reading `line`.

If someone moves the clear, point to the arm that makes it unsafe.

```text
error: cannot clear pending while line may borrow it
    pending.bytes()           this arm borrows pending
    pending.clear()           would invalidate the borrow
    report(line, pattern)?    still reads line
help: move pending.clear() after report
```

Across a call, use the existing [`from` contract](../adr/0024-permission-aliases.md).
A reader can check both dependencies without opening the helper.

```text
fn choose(a: &[u8], b: &[u8], takeA: Bool) -> &[u8] from { a, b }
```

The caller protects both inputs through the result's last use.
The signature does not say which input `true` selects.

## What other designs buy us

- [Futhark's alias rules](https://futhark.readthedocs.io/en/latest/language-reference.html#alias-propagation)
  give an `if` result the combined aliases of its alternatives. This
  prevents an in-place update followed by a read through a possible
  alias. Futhark checks array consumption. Alunan also has to track
  the owner that will eventually release the storage.
- [Oxide's branching rule](https://arxiv.org/pdf/1903.00982#page=15)
  combines the loans in each region across branches. A loan records
  which storage a reference borrows. Removing loans that no live
  reference needs lets grep reuse both buffers in the same iteration.
- [The Move borrow checker, sections 5.1 and 5.2](https://arxiv.org/pdf/2205.05181#page=12)
  combines borrow graphs, removes redundant edges and rejects a
  merged graph with a cycle. The compiler tracks last uses and source
  locations. Alunan could keep the arm that introduced each borrow
  for diagnostics even when both arms produce the same type.
- [Austral's specification](https://austral-lang.org/spec/spec.html#expr-borrow)
  limits an anonymous borrow to one statement. A longer borrow needs
  a [named block](https://austral-lang.org/tutorial/borrowing).
  Putting `report` in each arm would make the source clear but give
  grep two places to maintain the same write.

## Where the simple rule rejects safe code

Suppose `left` and `right` are distinct buffers and `takeLeft` is an
immutable Boolean. The following fragment is safe.

```text
let line = if takeLeft { left.bytes() } else { right.bytes() }
if takeLeft {
    right.clear()
}
report(line, pattern)
```

If the clear runs, `line` came from `left`. A compiler that kept only
the two possible sources has lost that relationship. The simplest
rewrite keeps the clear inside the arm that justifies it.

```text
let line = if takeLeft {
    right.clear()
    left.bytes()
} else {
    right.bytes()
}
report(line, pattern)
```

[Coet and Buchs, figure 4](https://www.jot.fm/issues/issue_2026_01/a14.pdf#page=6)
keep separate sets of bindings for different paths. With ten independent
binary choices, a direct enumeration can have 1,024 combinations.
[Place Capability Graphs, section 3.5](https://pm.inf.ethz.ch/publications/GrannanBilyFialaGeerMedeirosMuellerSummers25.pdf#page=16)
share graph structure and label edges with branch choices. That work
models programs Rust already accepts. To accept the first fragment,
Alunan would also have to connect the two tests of `takeLeft`.

[ADR 0053](../adr/0053-conditional-borrows.md) accepts both forms.
The compiler remembers which value of the immutable `takeLeft`
selected each borrow. Two calls to `pending.len()` can see different
values after a mutation. Matching the text of the tests would be
unsound. The [next experiment](refinement-borrows.md) asks when
different comparisons can establish the same guarantee.

## Rust experiment

The [probe](conditional_borrows.py) compiles a Rust translation of
the relevant part of one iteration. It uses a `Vec<u8>` and a callback
for `report`. It checks borrowing only. It neither runs grep nor tests
Alunan's cleanup rules.

```sh
python3 -u docs/research/conditional_borrows.py
```

I ran stable Rust 1.96.1 and nightly 2026-11-25 with
`-Zpolonius=off`, `-Zpolonius=legacy` and `-Zpolonius=next`.
All four configurations agreed on nine cases.

| Edit | Result |
| --- | --- |
| Reuse both buffers after the last read, with `if` or `match` | Both accepted |
| Clear `pending` or overwrite `chunk` before the read | Both rejected, E0502 |
| Keep a subslice and read it after clearing | Rejected, E0502 |
| Return a view of a vector local to the second arm | Rejected, E0597 |
| Return from the second arm, then clear `pending` on the remaining path before printing | Accepted |
| Test the same immutable Boolean again to clear the other buffer | Rejected, E0502 |
| Move that clear into the first arm | Accepted |

A tenth case returns a borrowed map entry on a hit and inserts on a
miss. Both `legacy` and `next` accepted it. The [engine experiment](polonius.md)
explains the difference between the two implementations. The
[Polonius loan rules](https://rust-lang.github.io/polonius/rules/loans.html)
track where a borrow can flow through the program. The hit returns
before the insertion. In the repeated Boolean case both arms reach
the second test. Proving which buffer the program can clear requires
an additional fact about the condition.
