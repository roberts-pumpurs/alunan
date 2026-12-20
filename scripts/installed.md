# Alunan for arm64 macOS

Use this archive on an Apple silicon Mac running macOS 27 or later.
You can move the extracted directory. Keep `bin/` and `libexec/` together.
Native builds use MLIR. The compiler finds its LLVM and MLIR tools in
`libexec/alunan/`. Run `bin/alunan targets` to see which targets support
only source checks.
You don't need Nix, Rust or a separate LLVM installation.

Run these commands in the extracted directory. Checking source and
running this example in the interpreter need no developer tools.

```sh
bin/alunan check examples/grep.alu
printf 'bark\noak\n' | bin/alunan run examples/grep.alu ark
```

The example writes `bark` and exits with status 0. No matching line
gives status 1. An invalid pattern or an I/O failure gives status 2.

Native builds need Apple's Command Line Tools or Xcode. Use
`xcode-select --install` if neither is installed.

```sh
bin/alunan build examples/grep.alu -o grep --trace
printf 'bark\noak\n' | ./grep ark
```

The trace shows which tools Alunan used to build `grep`. The executable
runs without Alunan. See `macos-toolchain.txt` for the compiler build
versions, `LICENSE-MIT` and `LICENSE-APACHE` for Alunan's licenses,
and `notices/` for dependency licenses.

## Build the WebSocket example

The example READMEs describe a source checkout. In this installation,
use `bin/alunan` from the extracted directory. The package checks and
builds use the included lockfile.

```sh
(cd examples/websocket && ../../bin/alunan check --locked)
(cd examples/websocket && ../../bin/alunan build --locked)
ws=examples/websocket/target/aarch64-apple-darwin/websocket
ALUNAN_THREADS=all ALUNAN_LISTEN=127.0.0.1:8080 "$ws/server"
```

The server listens on the local machine and starts one worker per
available CPU. In a second terminal in the extracted directory, run

```sh
ws=examples/websocket/target/aarch64-apple-darwin/websocket
ALUNAN_CONNECT=127.0.0.1:8080 "$ws/client" 127.0.0.1:8080 /echo hello
```

The client prints `hello`. Press Control-C in the server terminal to stop it.
The two executables can run without the compiler.

## Highlight calls that can suspend

For a saved standalone file, use Vim 9.1 with `+textprop`. From the
extracted directory, replace `your-file.alu` with the file to check.

```sh
PATH="$PWD/bin:$PATH" vim -S editors/vim/alunan.vim your-file.alu
```

Run `:AlunanSuspension` to underline calls that may suspend. Editing
clears the marks and saving runs the checker again. Run the command
again after changing an imported file. A file that fails
`bin/alunan check your-file.alu` shows no marks.
