<img src="assets/icon.svg" width="64" height="64" alt="">

# Alunan

Alunan is a programming language with an experimental compiler written in Rust.
Our first design question is
[what an agent can learn by searching and reading the source](docs/adr/0008-source-readability.md).
We prefer [compile-time enforcement](docs/adr/0032-compile-time-enforcement.md)
and make necessary runtime checks explicit.
Our [tooling principle](docs/adr/0058-tooling-defaults.md) is that
correctness checks run by default.

## Run the grep matcher

Install stable Rust, CMake, Python 3 and a C++ toolchain. Cargo builds
the bundled Z3 solver on the first build.

```sh
cargo build --locked
target/debug/alunan check examples/line.alu
printf 'bark\nark ark\noak\n' | target/debug/alunan run examples/line.alu ark
```

The command prints `bark` and `ark ark` on separate lines. Rust reads
standard input. Alunan [searches each line and requests output](examples/line.alu).

## Try a different handler

`report` requires `Output`. The [matcher](examples/line.alu) defines two
handlers for it. In `main`, change `with Terminal` to `with BrokenPipe`.
Run the command above again. The first matching line now triggers a
write error and exit status 2. A nonmatching line never requests output.

`BrokenPipe` needs no host services, so you can also remove `needs Stdout`
from `main`. Switch back to `Terminal` with that permission still absent
and `alunan check` points to the handler that requires it.
See the [effect rules](docs/adr/0001-typed-effects.md) for nested calls.

The [full grep pilot](examples/grep.alu) still needs streaming input,
ownership checks and explicit allocation.

See the [implementation checklist](docs/implementation.md) for tests and
Rust modules, the [design records](docs/README.md) for decisions and the
[pilot cases](docs/grep.md) for expected behavior.

[Ideas to explore](IDEAS.md)
