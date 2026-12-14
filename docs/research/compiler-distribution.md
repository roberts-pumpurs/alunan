# What does someone need to install to use Alunan?

Imagine three people. One builds the Alunan compiler in Rust. Another
uses the released compiler to build grep. The third downloads grep.
Each needs a different set of tools.

| Person | What they need under [the distribution decision](../adr/0040-compiler-distribution.md) |
| --- | --- |
| Alunan contributor | Rust and the tools needed to build and test the compiler |
| Alunan programmer | The Alunan package for checking and interpreting code, plus Apple's developer tools for native builds |
| Grep user | The finished executable and a compatible macOS system |

## What Clang does

Alunan checks a function such as [`report`](../../examples/grep.alu)
and writes [C code](backends/report.c). Clang is a C compiler.
Its [command-line driver](https://clang.llvm.org/docs/Toolchain.html)
runs the steps needed to produce an executable.

1. Clang reads C and its headers. Headers describe types and functions
   the program can use. LLVM optimizes the code and generates machine
   instructions. The compiler stores those instructions in object files.
2. The linker connects the object files to one another and to libraries.
   For example, it connects the call in `report` to the implementation
   of `matches`.
3. At launch, macOS loads the executable and the system libraries it
   names. Neither the C source nor the compiler participates.

The macOS software development kit, or SDK, supplies system headers
and descriptions of library symbols for linking. Running Clang with
`-###` on this Mac showed a separate linker, `ld`, and the SDK path.
Copying the Clang executable alone would leave out parts of the build.

## Two ways to deliver those tools

With a **system toolchain**, Alunan uses what the programmer already
has. Apple supplies Clang, the linker and the SDK in its
[Command Line Tools package](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools).
A programmer can install it with `xcode-select --install` or use the
tools included with Xcode.

With a **self-contained distribution**, the Alunan download includes
everything needed to build the supported programs on a compatible OS.
It can be a directory of executables and support files. The programmer
can unpack it and build offline. The project takes responsibility for
packaging and updating those tools. A finished grep can still use
libraries that ship with macOS.

## A test with the developer tools blocked

I built the [report test](backends/report.c) with Apple Clang 21.0.0
and the macOS 27.2 SDK. I then ran it with developer tools unavailable.
Next I tried building it in the same restricted environment.

[Zig 0.16.0](https://ziglang.org/download/0.16.0/release-notes.html)
ships macOS headers and link information for the system library.
Its `zig cc` command reported Clang 21.1.0. I used the official
[Apple Silicon archive](https://ziglang.org/download/) and checked its
SHA-256 against the [download index](https://ziglang.org/download/index.json).
The archive was 52,238,004 bytes, about 50 MiB. The full unpacked
directory used 411 MiB on this Mac. That includes the Zig compiler,
documentation and support for other targets. It gives no lower bound
on the size of an Alunan package.

The [script](backends/distribution.sh) uses temporary caches, an empty
tool search path and a macOS sandbox profile. It blocks networking,
the standard Command Line Tools and Xcode directories, and execution
of system compiler launchers. It checks that Apple Clang and an SDK
header are inaccessible. The rest of the machine remains intact.

| Operation under those restrictions | Result |
| --- | --- |
| Run the Apple-built executable | Passed |
| Compile and link the same C with `zig cc` | Passed |
| Run the Zig-built executable | Passed |

Both executables passed the match, miss and failed-write cases.
`otool -L` listed only `libSystem` for each one. The test covers a
small C program on an Apple M4 Pro running macOS 27.2.1. A clean Mac,
the full grep pilot and programs using Apple frameworks remain untested.

## Reproduce

On an Apple Silicon Mac with Apple's tools and `sandbox-exec`, unpack
Zig 0.16.0 and pass its absolute path. From the repository root, run
the following commands.

```sh
sh docs/research/backends/distribution.sh /absolute/path/to/zig
cd docs/research/backends
xcrun --sdk macosx clang -### -std=c11 -O2 -DTEST_REPORT matcher.c report.c
```
