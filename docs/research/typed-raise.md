# Which failure runs cleanup?

Suppose a function allocates a buffer, checks its contents and returns
the buffer to its caller. Success transfers ownership. A validation
error leaves the function responsible for freeing the buffer.

## What Zig cleans up

Zig's [`defer`](https://ziglang.org/documentation/0.15.2/#defer) runs
when control leaves its scope, including a successful return.
[`errdefer`](https://ziglang.org/documentation/0.15.2/#errdefer) runs
when a function returns an error through that scope. Placing it next
to the allocation lets several later `try` expressions share one
release. An error handled locally can still lead to a successful return.

The [Zig test](errdefer.zig) uses an allocator that counts frees.

```zig
const buffer = try alloc.dupe(u8, input);
errdefer alloc.free(buffer);
try validate(buffer);
return buffer;
```

The same tests call `build` above and a second implementation that
passes a named validator and release to `keepIfValid`. The method
returns the buffer on success and calls the release on failure.
All four cases passed for both strategies on arm64 macOS with Zig 0.15.2.

- Allocation failed. Execution never reached `errdefer`. No free ran.
- Validation rejected a newline. Returning the error ran one free.
- Validation succeeded. The caller read the returned bytes and freed
  them once. The callee made zero frees.
- A second check failed after validation succeeded. The original
  `errdefer` covered both checks. The chained version passed the
  release to a second call to `keepIfValid`. Each freed once.

```sh
SDKROOT=$(xcrun --show-sdk-path) uvx --from ziglang==0.15.2 python-zig test \
  -target aarch64-macos.14.0 -lc docs/research/errdefer.zig
```

### What this means in Alunan

In [`build`](../adr/0049-typed-raise.md#who-owns-the-buffer), a catch
turns the raised error into a `Result`. Alunan's
[`errdefer`](../adr/0051-error-cleanup.md) shortens the body.

```text
let buffer = makeBuffer(alloc)?
errdefer Buffer.free(move buffer, alloc)
(handle checkPattern(buffer.bytes()) with Catch<PatternError>)?
Ok(move buffer)
```

The move in the release occurs on the error path. Moving
at the declaration would invalidate the borrow and the successful
return. The ownership checker must reject a path that transfers
the buffer elsewhere and then returns an error through the release.

Zig's example covers an error return. Alunan also has a local
[`attempt`](../adr/0016-typed-blocks.md), an escaping raise and a
[process abort](../adr/0047-abort.md). A local `?` can exit an
`attempt` while the function keeps using the buffer. A raise can
bypass the function's return altogether. Run the release when the
error leaves the body that declared it. An abort runs no cleanup.
A [failed close](../adr/0018-finish.md) still needs explicit handling.

## Returning a tag through three calls

The [C11 model](backends/raise.c) asks whether a caller can distinguish
two pattern errors from a panic without a runtime cleanup registry.
Compare these two source designs for the same three helpers.

| Helper | Ordinary result | Typed raise |
| --- | --- | --- |
| `checkLength` | `Result<Unit, PatternError>` | `Unit needs Raise<PatternError>` |
| `checkPattern` | `Result<Unit, PatternError>` | `Unit needs Raise<PatternError>` |
| `classify` | `Result<Bool, PatternError> needs Panic` | `Bool needs Raise<PatternError>, Panic` |

Both designs mark the two propagation sites with [`?`](../adr/0050-explicit-propagation.md).
With raises the helpers also declare the effect and the outer caller
installs `Catch<PatternError>` around `classify`. Both versions have
an outer `CatchPanic`. The final
type is `Result<Result<Bool, PatternError>, PanicInfo>`.

The model uses one possible translation for both spellings. A tag
distinguishes success, empty input, a newline and a panic. The outer
call separates a panic from the inner result. This works here because
the possible outcomes are distinct. A call that can both return and
raise the same error needs distinct tags for those two paths.

The five cases passed at both optimization levels. Empty input and a
newline each stop validation before an injected panic. Valid inputs
return both Boolean values. A panic after validation reaches the outer
catch. The test passes a flag to trigger that path.

On arm64 macOS with Apple Clang 21.0.0 the object file's `__text`
section measured 660 bytes at `-O0` and 100 bytes at `-O2`. The
disassembly contained seven and four conditional branches respectively,
including the scan loop and test flag. These numbers describe one
handwritten translation. They cannot establish a performance difference
between `Result` and `Raise`. The compiler comparison below exercises both versions.

```sh
(
  set -e
  tmp=$(mktemp -d)
  trap 'rm -f "$tmp/test" "$tmp/raise.o"; rmdir "$tmp"' EXIT
  src=docs/research/backends/raise.c
  for opt in 0 2; do
    clang -std=c11 -O"$opt" -DTEST_RAISE "$src" -o "$tmp/test"
    "$tmp/test"
    clang -std=c11 -O"$opt" -c "$src" -o "$tmp/raise.o"
    size -m "$tmp/raise.o"
    otool -tv "$tmp/raise.o"
  done
)
```

## Generated classifiers

Run the [object comparison](pilot/raise.py) on arm64 macOS.

```sh
cargo build --locked --release
python3 docs/research/pilot/raise.py
```

[Raise](../../tests/programs/raise-classify.alu) and
[Result](../../tests/programs/result-classify.alu) passed the same
five cases in the interpreter and as native commands. The script
exports the generated `run` function and omits the CLI entry point
before measuring each object. Counts include the scan loop and exclude
unconditional jumps. Apple Clang 21.0.0 produced these measurements.

| Classifier | -O0 text bytes | -O0 branches | -O2 text bytes | -O2 branches |
| --- | ---: | ---: | ---: | ---: |
| Handwritten C | 660 | 7 | 100 | 4 |
| Alunan Raise | 1080 | 8 | 116 | 4 |
| Alunan Result | 1088 | 7 | 116 | 4 |

The C model packs its four outcomes into a single tag. Both Alunan
versions keep the two result layers in the exported return type. They
also check the length before indexing because the checker cannot infer
nonempty input from a successful call to `checkPattern`. These differences
prevent attributing the 16-byte gap to one cause. Keep the shared
translation for now. This experiment measured code size and control
flow, not execution time.
