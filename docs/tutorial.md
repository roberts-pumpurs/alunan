# Build a byte classifier

Write a library that recognizes a comment when the first byte is `#`. A blank line is valid input. The first challenge is reading byte zero safely.

## Create the package

```sh
mkdir -p comments/src comments/tests
cd comments
```

Save the manifest as `alunan.toml`.

```toml
[package]
name = "comments"
version = "0.1.0"
```

## Let the compiler find the missing case

Save this first attempt as `src/lib.alu`.

```alunan
pub fn isComment(line: Bytes) -> Bool {
    line[0] == b'#'
}
```

Run `alunan check`. The index needs a proof that the slice contains at least one byte. A `Bytes` parameter alone permits an empty slice.

## Guard the read

Replace the function with this version.

```alunan
pub fn isComment(line: Bytes) -> Bool {
    line.len() > 0 && line[0] == b'#'
}
```

The right side of `&&` runs only when the left side is true. That fact is available at the read. The function borrows the line and needs no allocator or I/O service.

```sh
alunan check
alunan check --locked
```

The first command can write the package lock. The second requires it to be current. Keep the lock with the source.

## Decide what counts as a comment

Should `b" #"` count? This implementation looks only at byte zero, so it returns false. [Write tests](testing.md) for that choice and the empty slice before changing the rule.
