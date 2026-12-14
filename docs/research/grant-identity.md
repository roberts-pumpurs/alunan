# Does checking one grant require a runtime comparison?

Can a helper tell whether two open files came from one directory
grant? The [generic scope experiment](../adr/0030-generic-scopes.md)
accepted two files from different grants under the same policy.
This experiment fixes the policy to `Logs` and varies only the grant.

## Rust model

A counter stands in for a file. Each call to `grant` introduces
a fresh lifetime that acts as a compile-time identity. The
[allocator experiment](allocator-identity.md) explains why the marker
requires an exact match. The module keeps both constructors private.

```rust
mod host {
    use std::marker::PhantomData;

    type Id<'g> = PhantomData<fn(&'g ()) -> &'g ()>;
    pub struct LogDir<'g>(Id<'g>);

    #[repr(transparent)]
    pub struct LogFile<'g>(u32, Id<'g>);

    pub fn grant<R>(body: impl for<'g> FnOnce(LogDir<'g>) -> R) -> R {
        body(LogDir(PhantomData))
    }

    impl<'g> LogDir<'g> {
        pub fn open(&self) -> LogFile<'g> {
            LogFile(0, self.0)
        }
    }

    impl LogFile<'_> {
        pub fn append(&mut self) {
            self.0 = self.0.wrapping_add(1);
        }

        pub fn count(&self) -> u32 { self.0 }
    }
}

use host::{LogFile, grant};

#[inline(never)]
pub fn pair<'g>(first: &mut LogFile<'g>, second: &mut LogFile<'g>) {
    first.append();
    second.append();
}

#[inline(never)]
pub fn plain(first: &mut u32, second: &mut u32) {
    *first = first.wrapping_add(1);
    *second = second.wrapping_add(1);
}

pub fn check() {
    assert_eq!(size_of::<LogFile<'_>>(), size_of::<u32>());
    grant(|a| {
        let mut first = a.open();
        let mut second = a.open();
        grant(|b| {
            let mut other = b.open();
            pair(&mut first, &mut second);
            other.append();
            assert_eq!((first.count(), second.count(), other.count()), (1, 1, 1));
        });
    });
}

#[cfg(test)]
#[test]
fn same_grant() { check(); }
```

## Results

I ran the test with Rust 1.96.1 on Apple silicon. Save the example
as `grant.rs` to reproduce the checks.

```sh
rustc --edition=2024 --test grant.rs -o grant-test
./grant-test
rustc --edition=2024 -O --crate-type=lib --emit=llvm-ir,asm grant.rs
rg 'pair|plain' grant.ll grant.s
```

The test passed. Both the counter and the branded wrapper occupied
four bytes. I compiled the following edits separately.

| Edit | Result |
| --- | --- |
| Supply `&mut other` as the second argument to `pair` | Rejected with E0521 |
| Choose between `&mut second` and `&mut other` at runtime for that argument | Rejected with E0521 |
| Return the handle from `grant(\|a\| a.open())` | Rejected because the lifetime was too short |
| Give the second parameter its own lifetime and pass `&mut other` | Compiled |

For the last edit I checked only compilation. Changing the destination
also changes the expected counters.

With optimization, LLVM made `plain` an alias of `pair`. I marked both
functions `inline(never)` to keep their bodies available for inspection.
The shared body contained these instructions.

```asm
ldr w8, [x0]
add w8, w8, #1
str w8, [x0]
ldr w8, [x1]
add w8, w8, #1
str w8, [x1]
ret
```

There is no grant argument or comparison. This result covers the
identity check in a Rust model. It measures neither filesystem access
nor Alunan's effect implementation. [ADR 0031](../adr/0031-grant-identity.md)
proposes the corresponding rule for Alunan.
