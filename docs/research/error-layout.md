# Preserving the cause of an error

When `utf8(bytes).mapErr(SearchError.Decode)` fails, the caller needs
the byte offset and the reason validation stopped. A second variant can
wrap the same error type. The caller must distinguish them without
losing either piece of information.

Run `python3 docs/research/pilot/error_layout.py` on arm64 macOS. The
[model](pilot/error_layout.py) compares a packed 32-bit tag with two
named 16-bit fields in the space before the value. Each model checks
256 tags and values near the machine limit. Each timed run then wraps
and unwraps eight million results through two non-inlined functions.
One result in four fails. The script checks the sum and alternates the
order over ten runs.

| Representation | Bytes per result | Executable code bytes | Median CPU ms |
| --- | ---: | ---: | ---: |
| Packed tag | 16 | 352 | 8.994 |
| Named fields | 16 | 336 | 8.899 |

Apple Clang 21.0.0 compiled both at `-O2`. The timing difference is
too small to justify a speed claim. Choose named fields. They fit in
the same space, produced 16 fewer code bytes in this model and let a
reader follow `cause` and `variant` in generated C without decoding a
mask. The [runtime](../../src/adr_0039_native_backend/runtime.c) reserves
variant zero for plain errors. The source declaration index plus one
identifies a wrapper. An error payload can occupy any of the first
65,535 positions. The layout supports one wrapper around a built-in
error or a fieldless enum. It cannot represent two independent causes.

Run `cargo test --locked map_err` and `cargo test --locked owned_results`
for the compiler tests. They cover payload recovery across result
layouts, failed allocation and output, borrowed access and a move after
the borrow. The C model measures only the two layout choices.
