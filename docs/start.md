# Quickstart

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

Save this as `hello.alu`. The program prints one line and exits with status 0. A failed write returns 1.

## Install

Use a native Apple silicon shell on macOS 27 or later. If you need Apple's Command Line Tools, run `xcode-select --install` first.

```sh
curl -fsSL https://roberts-pumpurs.github.io/alunan/install.sh | sh
export PATH="$HOME/.local/bin:$PATH"
alunan targets
```

Look for `aarch64-apple-darwin` and `run (native default)`. The [installer](../scripts/install.md) bundles MLIR and LLVM. Add the export to your shell profile for future sessions.

## Build and run

```sh
alunan check hello.alu
alunan build hello.alu -o hello
./hello
```

```text
Hello, Alunan!
```

## See a check fail

Change the signature to `fn main() -> Int {`. Run `alunan check hello.alu`.

```text
error: Stdout.line requires Stdout
```

The import makes the name available. Restore `needs Stdout` to declare the request. Run `alunan explain --host hello.alu` to see who supplies it.

## Choose a path

* [Build a package](tutorial.md) and [test its boundary cases](testing.md).
* [Call Rust](rust.md) with a borrowed slice or an owned object.
* [Follow an effect through a handler](effect-chain.md) and [prove how errors propagate](lean.md).
* Browse the [language reference](reference/README.md), [host contracts](host/README.md) or [design decisions](adr/README.md).
