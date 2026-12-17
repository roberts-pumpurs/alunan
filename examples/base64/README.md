# Encode Base64 into a caller buffer

Add the [package](alunan.toml) to a sibling application's `alunan.toml`.

```toml
[dependencies]
base64_codec = { package = "base64", path = "../base64" }
```

Import `use base64_codec::{base64, EncodeError};`. Run `alunan check`
in the application and commit its updated `alunan.lock`. Keep the
two packages together when you copy the application.

Call `base64(input, &mut dest)` with a byte slice and a writable buffer.
The [encoder](src/lib.alu) needs only core. It requires no allocator,
host grants or effects.

* On `Ok(n)`, read `&dest[0..n]`. The compiler checks that `n <= dest.len()`.
  Each group of up to three input bytes produces four bytes with
  `=` padding as needed. Empty input returns zero. The remaining
  capacity stays untouched.
* On `Err(EncodeError.Full)`, discard the output. The encoder leaves
  complete groups in place. For example, encoding `foox` into `!!!!!`
  leaves `Zm9v!`.

## Verify

Run in this directory with Alunan on your path.

```sh
alunan test --locked
python3 -B verify.py "$(command -v alunan)"
```

The [verifier](verify.py) copies the library and a [locked application](tests/caller)
to a temporary directory. It checks for host requests and runs the
application in the interpreter and as a native executable. It checks
`wasm32-wasip2` and `wasm32-wasip3` without executing them. It then
removes the library manifest and requires the locked check to fail.
