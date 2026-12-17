# 0703. Refresh Vim diagnostics when a saved dependency changes

## Question

Why does Vim underline a call in an unchanged file after someone saves
`routes.alu` in another package?

```sh
rg -n 'issue_api|decode\(' examples/issue-api/tests/caller/{src/lib.alu,alunan.toml,alunan.lock}
rg -n 'mod routes|pub use|pub fn decode' examples/issue-api/src/{lib,routes}.alu
```

The [caller](../../examples/issue-api/tests/caller/src/lib.alu) passes
five arguments to `decode`. The [lock](../../examples/issue-api/tests/caller/alunan.lock)
selects `../..` for `issue_api`. Follow the
[re-export](../../examples/issue-api/src/lib.alu) to the
[declaration](../../examples/issue-api/src/routes.alu).
Add `extra: Int` as the first parameter of `decode`.
The locked check reports `decode expects 6 arguments, got 5` at line 11,
byte column 23 of the caller. Removing the parameter fixes the call.

## Decision

Let the developer choose which saved files can trigger another
[package check](0701-saved-diagnostics.md). A path dependency can live
outside the package directory. The lock identifies the package, but
it cannot tell Vim which files the developer wants to monitor.
The adapter never searches directories for files to watch.

Set `$ALUNAN` to the absolute path of a trusted compiler. Start Vim
in the repository root and open `examples/issue-api/tests/caller/src/lib.alu`.

```vim
:source editors/vim/diagnostics.vim
:let g:alunan_compiler = $ALUNAN
:let g:alunan_root = getcwd() . '/examples/issue-api/tests/caller'
:let g:alunan_watch = [getcwd() . '/examples/issue-api/src/routes.alu']
:AlunanDiagnostics
```

Save the signature change in another editor. Vim underlines the call
and adds the error to the location list. Save the repair there and
both clear. Leave the caller untouched.

The [Vim client](../../editors/vim/diagnostics.vim) passes the absolute
`.alu` paths to the [adapter](../../editors/diagnostics.py) when the
session starts. Run `:AlunanDiagnostics` again to change the selection.
An unset or empty list keeps the original open and save behavior.
Source searches reveal the dependency, but the active selection lives
in Vim. A change to an unlisted file alone cannot trigger a check.

Each refresh runs `alunan check --json --locked` in the trusted package.
The watch list grants no authority to the program. The compiler still
reads the package and its dependencies and runs required proofs.
[Definition lookup and import completion](0702-saved-navigation.md)
remain separate requests.

## When a result expires

```sh
rg -n 'alunan_watch|job_start|changedtick' editors/vim/diagnostics.vim
rg -n 'file_stamp|snapshot|async def diagnostics|await cancel' editors/diagnostics.py
```

The caller's `changedtick` stays the same when a dependency changes.
The adapter records each selected file's device, inode, size, modification
time and status change time. It checks those values every 200 ms and
when the compiler returns. Looking up the path again detects an atomic
rename over the original file. Polling costs one lookup per path per
interval and can miss a change that leaves the same metadata.

On a change, the adapter discards the old result, stops any pending
check and checks the package again. Vim clears old marks while it waits.
Editing the caller suspends watching until the next save. Closing the
document or running `:AlunanDiagnostics!` stops the check and the watch
in the same session.

## Checks

The [Vim test](../../editors/vim/test-watch.vim) replaces `routes.alu`
twice by rename. It checks the 49-byte underline and waits for the
compiler to confirm the repair. The caller's bytes and buffer version
must stay unchanged. The [protocol tests](../../editors/test_diagnostics.py)
hold a check open during a replacement and close the document during
a recheck. Both cases require the old compiler process to exit.

```sh
export ALUNAN="$PWD/target/debug/alunan"
python3 -B editors/test_diagnostics.py
vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-watch.vim
```
