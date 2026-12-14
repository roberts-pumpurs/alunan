# Can the compiler distinguish two instances of the same allocator?

Give grep two arenas of the same type. One holds the pattern and the
other holds temporary lines. A generic `String<Arena>` would let either
arena release either string. A lifetime shared by the two arenas would
also fail to distinguish them.

## Rust experiment

The [GhostCell paper, section 2](https://plv.mpi-sws.org/rustbelt/ghostcell/paper.pdf#page=8)
ties an index to a particular vector. The authors call the shared
identity a *brand*. The [GhostToken implementation](https://docs.rs/ghost-cell/latest/src/ghost_cell/ghost_cell.rs.html)
introduces a fresh brand each time a caller enters a scope.

I adapted that technique to check which allocator can accept an owner.
The following Rust program models the type signatures. It allocates
no string storage and implements no effects.

```rust
use std::marker::PhantomData;

mod memory {
    use super::PhantomData;

    type Id<'a> = PhantomData<fn(&'a ()) -> &'a ()>;
    pub struct Alloc<'a>(Id<'a>);
    pub struct Text<'a>(Id<'a>);

    pub fn scope<R>(body: impl for<'a> FnOnce(&mut Alloc<'a>) -> R) -> R {
        body(&mut Alloc(PhantomData))
    }

    pub fn make<'a>(_: &mut Alloc<'a>) -> Text<'a> {
        Text(PhantomData)
    }

    pub fn grow<'a>(_: &mut Text<'a>, _: &mut Alloc<'a>) {}
    pub fn free<'a>(_: Text<'a>, _: &mut Alloc<'a>) {}
}

use memory::*;

fn main() {
    scope(|saved| {
        let mut pattern = make(saved);
        scope(|scratch| {
            let line = make(scratch);
            grow(&mut pattern, saved);
            free(line, scratch);
        });
        free(pattern, saved);
    });
}
```

The `for<'a>` means the body must work for any fresh identity the scope
supplies. The result type `R` is chosen outside that scope. It cannot
depend on the new identity. The function type in `Id` makes the lifetime
*invariant*. Rust must match it exactly, even when both borrows could
otherwise be shortened to the same lifetime. The module hides the
constructors so callers cannot invent a matching allocator.

I compiled each edit separately with Rust 1.96.1 and the 2024 edition.

| Edit | Result |
| --- | --- |
| Run the program as written. | Accepted |
| Change `free(line, scratch)` to `free(line, saved)`. | Rejected with E0521 |
| Change `grow(&mut pattern, saved)` to `grow(&mut pattern, scratch)`. | Rejected with E0521 |
| Return `line` from the inner scope and free it through `saved` outside. | Rejected because the lifetime was too short |
| Free `line` inside, return `make(saved)` and free that owner outside. | Accepted |

Rust reported an escaping borrow for the wrong allocator. Alunan could
point to the allocation and name both arenas at the mismatched call.

## How effects use the same identity

[Koka's local heap example](https://github.com/koka-lang/koka/blob/dev/samples/handlers/named/heap.kk)
uses the same scope parameter in `heap<s>` and `ref<s, a>`. A helper can
return a reference to a caller inside the heap scope. The scope prevents
the reference from escaping to a caller outside it.

[Koka's heap effects](https://arxiv.org/pdf/1406.2061#page=6) allow a
function to hide local state when the heap cannot escape. Alunan has
a different constraint. A scratch arena request counts toward the
[allocation guarantee](../adr/0004-allocation.md) even after all the
scratch data is gone. [ADR 0027](../adr/0027-allocator-identity.md)
proposes how to keep that request visible.
