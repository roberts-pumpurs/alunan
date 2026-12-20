# Build a byte classifier

```alunan
pub fn isComment(line: Bytes) -> Bool {
    line.len() > 0 && line[0] == b'#'
}
```

This function accepts `b"# heading"` and rejects `b""`. Try removing the length check to see why it matters.

## Create the package

```sh
mkdir -p comments/src comments/tests
cd comments
```

Save the function in `src/lib.alu` and this manifest in `alunan.toml`.

```toml
[package]
name = "comments"
version = "0.1.0"
```

Run `alunan check`. Keep the generated `alunan.lock` with the source.

## Let the compiler find the missing case

Replace the function with this version and run `alunan check --locked`.

```alunan
pub fn isComment(line: Bytes) -> Bool {
    line[0] == b'#'
}
```

```text
error: cannot prove the byte index is below the slice length
```

An empty slice has no byte zero.

## Guard the read

Restore the original expression.

```alunan
line.len() > 0 && line[0] == b'#'
```

The right side of `&&` runs only when the length is positive. Run `alunan check --locked` again. It succeeds without changing the lockfile.

## Decide what counts as a comment

| Input | Result | First byte |
| --- | --- | --- |
| `b"# heading"` | `true` | `#` |
| `b" #"` | `false` | Space |
| `b""` | `false` | None |

[Turn these cases into tests](testing.md).
