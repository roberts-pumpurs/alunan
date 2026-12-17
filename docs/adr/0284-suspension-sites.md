# 0284. Mark calls that may suspend in Vim

Accepted for saved files that pass `alunan check FILE`. Implements
[the editor check in ADR 0005](0005-suspension.md#checks-for-the-prototype).

## Question

Why does Vim underline `apply(wait)` and leave `apply(quiet)` alone?

```sh
rg -n 'fn (apply|wait|quiet)|apply\(' tests/suspension.vim
rg -n 'call_providers|callback_argument|providers_suspend' src/adr_0036_compiler_architecture/lower.rs
rg -n 'bound_suspends|providers_suspend' src/adr_0284_suspension_sites.rs
```

Both calls use the same helper. Its effect parameter comes from the
callback. Follow the callback binding at each call to the signature of
`wait` or `quiet`. Only `wait` declares `Suspend`. If a callback needs a
locally handled effect, follow the binding to the handler methods too.

## Use it

Use Vim 9.1 with `+textprop`. From the repository root, build the compiler
and open the lending cursor example.

```sh
cargo build --locked
export PATH="$PWD/target/debug:$PATH"
vim -S editors/vim/alunan.vim tests/programs/lending-cursor.alu
```

Run `:AlunanSuspension` to enable marks in this buffer. Vim underlines
`pause()` even though its body is empty. The `AlunanSuspend` highlight
group controls the underline.

An edit clears the marks. Saving or reloading the file runs the checker
synchronously. A failed check leaves the buffer unmarked. Run
`alunan check FILE` for diagnostics. Run `:AlunanSuspension` again after
an imported file changes. Vim does not watch dependencies.

## Decision

`alunan check --suspension-sites FILE` runs the usual file checks. On
success it prints one JSON object. For the lending cursor it prints
`{"calls":[[53,5,53,12]],"version":1}`. Each range gives the start line,
start column, end line and exclusive end column. Lines and UTF-8 byte
columns start at one. The compiler maps module names back to the original
source and reports each range once in source order. Only the named file
gets marks. This command does not select packages or workspaces.

Collect spans while the checker still has the trait contract and the
callback bindings. A concrete method can declare fewer effects than its
trait. Reading only the implementation would miss that promise. Mark
declared `Suspend` on calls and operations. For an operation with a local
handler, inspect the selected method. For a helper, include the methods of
its bound handlers and callbacks. Any such method can make the call
suspending even if the helper never invokes it. Blocking I/O or `Stall`
alone does not qualify.

The marks describe possible suspension at a binding site. Inside a shared
helper, a call through an unresolved callback parameter has no concrete
binding to mark. An unmarked expression alone cannot establish that the
function rules out suspension. The compiler enforces that guarantee
without Vim and emits no report on failure.

## Checks

```sh
cargo test --locked --test suspension
PATH="$PWD/target/debug:$PATH" vim -Nu NONE -i NONE -n -es -V1 -S tests/suspension.vim
```
