# Which callback failures can reach the caller?

The [writer](../../tests/programs/callback-result.alu) propagates a
returned write error with `sink(line)?`. A caller can supply a writer
that uses a service. If the writer can also raise, the marker has two
possible destinations. We need to rule that out before generating code.

## Compare the declarations

Run `cargo build --locked --release` and
`python3 docs/research/pilot/callbacks.py`. The model enumerates all
32 subsets of `Stdout`, `Save`, `Stall`, `Panic` and `Raise<Issue>`.
A writer may use any of the first three. Its caller should need only
the permissions the writer declares. The fixed lists model a helper
whose signature requires every permission it lists. The model assumes
a callback can use fewer permissions than the list allows.

| Declaration policy | Valid sets accepted out of 8 | Exact caller permissions out of 8 | Invalid sets accepted out of 24 |
| --- | ---: | ---: | ---: |
| `E: NoRaise` | 8 | 8 | 0 |
| Infer the same restriction from `Result` | 8 | 8 | 0 |
| Fixed `Stdout` | 2 | 1 | 0 |
| Fixed `Stdout, Save, Stall` | 8 | 1 | 0 |

An explicit bound costs nine characters per parameter. It also works
when [two callbacks share E](../../tests/programs/callback-bound.alu).
Search for `NoRaise` to see why `inspect(line)` needs no marker.
Under inference a reader must inspect the other callback's result to
recover this fact. Changing that result to `Unit` removes the inferred
restriction on both callbacks. The explicit bound survives the edit.

## Compare the compiled writers

To reproduce the earlier compiler, build it in a temporary directory.
Run the following commands at the repository root with CMake on PATH.

```sh
old=$(mktemp -d)
git archive 87baba0 | tar -xf - -C "$old"
cargo build --locked --release --manifest-path "$old/Cargo.toml"
cargo build --locked --release
python3 docs/research/pilot/callbacks.py "$old/target/release/alunan"
```

The previous compiler inferred the restriction for each individual
Result callback. Removing `: NoRaise` was the only source change for
that compiler. The original comparison at `7abf47a` produced identical C
for the two programs. Adding the slice pair declaration and removing
proof slots later changed the generated source. The script now reports
both sizes and compares the assembly from Clang with `-O2`.

| Program | C bytes at `87baba0` | C bytes after slot removal | Optimized arm64 assembly |
| --- | ---: | ---: | --- |
| Terminal writer | 5,235 | 5,281 | Identical |
| Captured allocator | 6,306 | 6,314 | Identical |

Both interpreters printed two lines for the terminal writer and
`one two` for the captured allocator. The fixed lists above are a model only.

Run `cargo test --locked callback` for the failure cases. The tests
include the first and second writes failing, allocation failure,
an unbounded forwarder, a sibling callback that can panic, and a
writer that declares a typed raise.
