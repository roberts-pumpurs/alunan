# What does a checked path save?

Can a generic helper reuse a path without scanning its bytes again?
The [scope matcher](scoped-io.md#what-can-the-compiler-check) checks
a name against `*/*.log`. The next question is how a caller passes
that result to a helper that knows nothing about glob patterns.

## Two ways to express a fact

A refinement type restricts a base type with a condition.
[The F* tutorial](https://fstar-lang.org/tutorial/book/part1/part1_getting_off_the_ground.html#boolean-refinement-types)
uses `x:int { x > 0 }` for positive integers. A function requiring a
positive integer can accept an ordinary integer where the checker can
prove the condition. [The Flux book](https://flux-rs.github.io/flux/tutorial/01-refinements.html)
shows how a Rust refinement checker can use information from a branch.

A library can also give a fact a name and hide the constructor of a
wrapper. A caller has to obtain that type through an approved function.
Rust checks the type and the lifetime. The library author must ensure
that every constructor checks the right condition. A bug in the
matcher can still admit invalid names.

## Rust experiment

Save just the `const fn log_name` definition from the
[scoped I/O experiment](scoped-io.md#what-can-the-compiler-check) in
`path.rs` and append the following code. This model fixes the scope
to `Logs`. It never opens a file.

```rust
mod paths {
    #[repr(transparent)]
    pub struct LogPath<'a>(&'a [u8]);

    impl<'a> LogPath<'a> {
        pub const fn parse(raw: &'a [u8]) -> Option<Self> {
            if super::log_name(raw) { Some(Self(raw)) } else { None }
        }

        pub fn bytes(&self) -> &'a [u8] { self.0 }
    }
}

use paths::LogPath;

const FIXED: LogPath<'static> = match LogPath::parse(b"api/hits.log") {
    Some(path) => path,
    None => panic!("invalid log path"),
};

#[inline(never)]
pub fn checked(path: LogPath<'_>) -> usize { path.bytes().len() }

#[inline(never)]
pub fn raw(name: &[u8]) -> usize { name.len() }

#[inline(never)]
pub fn fixed() -> usize { checked(FIXED) }

#[test]
fn borrow_name() {
    let source = b"api/hits.log".to_vec();
    let path = LogPath::parse(&source).unwrap();
    assert_eq!(path.bytes().as_ptr(), source.as_ptr());
    assert_eq!(size_of_val(&path), size_of::<&[u8]>());
    assert_eq!(checked(path), raw(&source));
    assert_eq!(fixed(), 12);
    assert!(LogPath::parse(b"api/hits.txt").is_none());
}
```

```sh
rustc --edition=2024 --test path.rs -o path-test
./path-test
rustc --edition=2024 -O --crate-type=lib --emit=llvm-ir,asm path.rs
rg 'checked|raw|fixed' path.ll path.s
```

## Results

I ran the example with Rust 1.96.1 on Apple silicon. The wrapper had
the same size as the byte slice. The returned view pointed at the
original bytes. I compiled three edits independently.

| Edit | Result |
| --- | --- |
| Change the constant to `b"api/hits.txt"` | Rejected during constant evaluation with E0080 |
| Construct `LogPath(&source)` directly outside the module | Rejected with E0423 |
| Make `source` mutable and assign to `source[0]` before the last use of `path` | Rejected with E0502 |

In the optimized build, both `raw` and `checked` compiled to
`mov x0, x1` followed by `ret`. The two instructions return the length.
`fixed` returned the constant 12. None of the three functions scanned
the name. The dynamic parser still contained the byte checks.

This measures a length query on a borrowed name. It says nothing about
the cost of opening a file. [ADR 0033](../adr/0033-checked-paths.md)
applies this distinction to generic file helpers.
