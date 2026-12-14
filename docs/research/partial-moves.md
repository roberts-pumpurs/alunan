# What can you call after moving a field?

Consider `SearchState { file: File, buffer: Buffer, count: Int }` in
pseudocode. The state owns the file and buffer. After handing the file
to another function, can we pass the state to a helper that counts
matches in the buffer? What if the helper takes the whole state but
never touches the file?

## Rust checks the receiver

I compiled four variations with Rust 1.96.1, a `std::fs::File`, a
`Vec<u8>` and a `usize` count. Both `hits` functions below read only
`count`. Start each variation with a fresh mutable `state` and
`let file = state.file;`.

| Next operation | Result |
| --- | --- |
| Read `state.count` and call `state.buffer.len()` | Accepted |
| Call `state.hits()` with receiver `&self` | Rejected with E0382 |
| Call `hits(&state)` with parameter `&SearchState` | Rejected with E0382 |
| Assign a replacement file to `state.file`, then call `state.hits()` | Accepted |

Rust [tracks moved fields](https://doc.rust-lang.org/rust-by-example/scope/move/partial_move.html).
The binding keeps its declared type. To predict which calls work, a
reader must trace the moves and assignments leading to the call.
The [Rust view types proposal](https://smallcultfollowing.com/babysteps/blog/2025/02/25/view-types-redux/)
would let a method declare which fields it borrows. That addresses
overlapping borrows. It leaves a separate question about what the caller
owns after moving a field out.

## Austral splits the entire record

[Austral's specification](https://austral-lang.org/spec/spec.html#stmt-let-destructure)
requires a linear record to be split into its fields to extract a linear
field. The pattern lists field names and types. It omits the record name.
Once split, the caller can pass the buffer to a helper. To call a helper
that needs the full record, the caller must assemble one again.

[Pony](https://tutorial.ponylang.io/reference-capabilities/consume-and-destructive-read)
offers another solution when a replacement is already available.
Assigning the replacement returns the old field. The record stays
complete, much like [Rust's `mem::replace`](https://doc.rust-lang.org/stable/std/mem/fn.replace.html).
Grep has no replacement file when it closes the input for good.

## Cogent marks the field as taken

Suppose `SearchState` names a writable Cogent record and `File` is
linear. The [pattern](https://cogent.readthedocs.io/en/latest/surface.html#take-put)
`s {file = f}` binds the file to `f` and the rest of the record to
`s`. The [type of the remainder](https://cogent.readthedocs.io/en/latest/surface.html#record-types)
is `SearchState take file`. It still has a place for `file`, but the
type checker rejects a second attempt to take it.

Search for `take file` in the helper's signature. A helper that accepts
`SearchState take file` can take `buffer` and `count`, update the count
and put both fields back. It can return the remainder with the same
type. If the signature requires `SearchState`, the type checker rejects
the call even if the helper only reads the count.

With the returned remainder `s` and a file `g`, the `put` expression
`s {file = g}` produces a complete `SearchState`. The
[ownership rules](https://trustworthy.systems/publications/papers/Chen%3Aphd.pdf#page=41)
allow a replacement file. The caller must still account for the original
linear file, for example by passing it to a function that consumes it.

## Mezzo separates the file's identity from permission to use it

Suppose the file requires exclusive permission. Reading `s.file` into
`f` gives the file [a second name](https://protz.github.io/mezzo/tutorial/tutorial.html.pp.html#must-alias).
The type checker records two facts. The field holds `f`, and the caller
has permission to use `f` as a file. At this point a call that requires
the whole state still works.

Now pass `f` to a function that [consumes](https://protz.github.io/mezzo/tutorial/tutorial.html.pp.html#consumes-keyword)
that permission and returns none. The field still holds `f`. Reading it
again cannot recover ownership. A call that requires the whole state
now fails. The counting helper can still accept the record if its
structural permission specifies `unknown` for `file` and retains the
types of `buffer` and `count`.

If the caller regains permission for the same file and can still prove
the field holds it, Mezzo can [recombine the permissions](https://cambium.inria.fr/~fpottier/publis/pottier-protzenko-mezzo.pdf#page=6)
without a write. Installing a different file requires exclusive access
to a mutable record.

## Alternatives considered for Alunan

Separate [object destructuring](https://www.typescriptlang.org/docs/handbook/variable-declarations.html#object-destructuring)
from [TypeScript's structural typing](https://www.typescriptlang.org/docs/handbook/type-compatibility.html).
We can omit the struct name in a pattern when the input already identifies
one struct. The compiler checks the fields against that declaration.
It never has to guess a type by searching for matching field names.

Try these patterns independently on the original three-field state.

```text
let { count } = &state
let { file, buffer, count } = move state
```

The borrow leaves the owner intact. One option for a move is to require every
field. Reject `let { file } = move state` and `let file = move state.file`.
Adding a field would force an edit at every consuming pattern. In exchange,
searching for `move state` finds the point where all ownership splits.
Searching for `SearchState` misses an unnamed pattern, so follow the
binding back to its parameter or the function that produced it. Require
the member name when matching a union of structs with overlapping fields.

If the buffer and count often travel together, try naming that pair.

```text
struct Progress { buffer: Buffer, count: Int }
struct SearchState { file: File, progress: Progress }

fn split(state: SearchState) -> (File, Progress) {
    let { file, progress } = move state
    (move file, move progress)
}
```

After `let (file, progress) = split(move state)`, a reader can search for
`Progress` to find its methods. The type checker only sees complete
values. This requires choosing field groups in advance. If several
helpers need different overlapping groups, compare that cost with
Cogent's approach. For the original three-field state, an Alunan spelling
could make the remainder a separate binding with its own type.

```text
let { file, ..rest } = move state
fn hits(rest: &(SearchState without { file })) -> Int
```

Here `rest` has type `SearchState without { file }`. A function that needs
`&SearchState` rejects `&rest`. A reader can search for `without { file }`
to find helpers that accept it. This adds a type operation and requires
rules for branches that extract different fields.

[ADR 0021](../adr/0021-typed-remainders.md) adopts typed remainders.
[ADR 0022](../adr/0022-receiver-fields.md) explores which methods a
remainder can call.
