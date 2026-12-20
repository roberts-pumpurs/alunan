# Quickstart

Build your first native program, then turn a byte check into a package with tests. The 0.1.0 preview runs on Apple silicon with macOS 27 or later. Native builds use the bundled MLIR and LLVM tools plus Apple's SDK and linker.

## Install

If you need Apple's Command Line Tools, run `xcode-select --install` and finish the installation first. Run these commands in a native arm64 shell.

```sh
curl -fsSL https://roberts-pumpurs.github.io/alunan/install.sh | sh
export PATH="$HOME/.local/bin:$PATH"
alunan targets
```

Look for `aarch64-apple-darwin` and `run (native default)`. Add the export to your shell profile to keep the command available. The [installer guide](../scripts/install.md) explains checksums, offline installation and rollback.

## Write hello.alu

```alunan
use std::io::*;

fn main() -> Int needs Stdout {
    match Stdout.line(b"Hello, Alunan!") {
        Ok(_) => 0,
        Err(_) => 1,
    }
}
```

The import brings the service into scope. The signature declares permission to request output. The match maps a successful write to exit status 0 and a failure to 1.

```sh
alunan check hello.alu
alunan build hello.alu -o hello
./hello
```

Expect `Hello, Alunan!` on one line. The executable runs without the compiler.

## See a check fail

Remove `needs Stdout` and run `alunan check hello.alu`. The call still asks for output, and the compiler identifies the missing declaration. Restore it and run `alunan explain --host hello.alu` to see which service the host supplies.

## Choose a path

* [Write a small package](tutorial.md) and [test its boundary cases](testing.md).
* [Call Rust](rust.md) with a borrowed slice or an owned object.
* [Follow an effect through a handler](effect-chain.md) and [prove how errors propagate](lean.md).
* Browse the [language reference](reference/README.md), [host contracts](host/README.md) or [design decisions](adr/README.md).
