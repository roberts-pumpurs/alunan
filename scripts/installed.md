# Alunan for arm64 macOS

Run these commands in the extracted directory. The compiler includes
the interpreter, constraint solver, byte operations and host services.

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

The executable runs without Alunan. The tool versions used for this
compiler build are in `macos-toolchain.txt`. Dependency notices are
in `notices/`.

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
