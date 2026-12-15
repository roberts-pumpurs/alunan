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
