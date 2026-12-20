# Contributing to Alunan

Start with a small program that shows the behavior you want to change.
For a compiler bug, include the command, expected result and actual
diagnostic or output. Remove credentials, private paths and customer data.
Report suspected security problems privately to the maintainer.

## Build and test

On Apple silicon, install Xcode and Nix. The [release shell](flake.nix)
selects Rust 1.99.1. Install that toolchain with the Rust documentation
component. In the shell, build the matching LLVM and MLIR tools once.
The initial build needs several gigabytes and can take a long time.

```sh
nix develop .#release
rustup toolchain install 1.99.1 --profile default
. ./scripts/llvm-tools.sh
cargo build --locked
export ALUNAN="$PWD/target/debug/alunan"
cargo test --locked --test mlir
python3 -B scripts/mlir/test_dialect.py
python3 -B tests/conformance/run.py
```

Source the tools script again in a new shell. CMake reuses its build
directory. For the other targets and their checks, see the
[conformance guide](tests/conformance/README.md). Rust bridge tests
also need the toolchains listed in the [README](README.md#build-a-package).

## Send a change

* Add a focused test that fails before the fix. For a wrong-code bug,
  compare output bytes as well as the exit status.
* Run `cargo fmt --all -- --check` and the tests for the code you changed.
  Include the commands and host platform in the pull request.
* For a language change, update the [reference](docs/reference/README.md)
  and its executable cases. For a new design decision, follow the
  [source readability guide](docs/adr/0008-source-readability.md).
* Keep generated binaries and local caches out of the commit.

Unless you explicitly state otherwise, contributions are available under
the same [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) terms as Alunan.
