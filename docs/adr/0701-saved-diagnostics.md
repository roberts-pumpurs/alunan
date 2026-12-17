# 0701. Show diagnostics for a saved Alunan file in Vim

## Question

Why should Vim mark byte column 35 if the language server reports
character 31? In a copy of the search package, replace the line
`    let i = args.index;` with this line and save the file with CRLF.

```alu
    let label = "é🌊"; let i = badToken;
```

```sh
rg -n 'let i = args.index|Ok\(Options' examples/search/src/{main,output}.alu
rg -n 'let n = ifMatch.len' examples/issue-api/src/routes.alu
rg -n 'check_report|plan.execute' src/adr_0058_tooling_defaults.rs
rg -n 'source_range|publishDiagnostics|changedtick|utf-16' editors
```

In the original search package, `args.index` gives the index of the
first argument after the options. Follow the replacement through the
[compiler report](0700-check-diagnostics.md), the server's
[`source_range`](../../editors/diagnostics.py) and Vim's reply handler.
The compiler counts both bytes in each CRLF. Here it reports the
half-open byte range `[714, 722)`.
The line prefix occupies 34 UTF-8 bytes and 31 UTF-16 code units.
The Language Server Protocol counts from zero. Vim counts bytes from one.
The eight bytes of `badToken` start at column 35 in Vim.

## Decision

Run one local language server over standard input and output for the
selected buffer. The client supplies the compiler path and the trusted
package directory. Trust includes the enclosing workspace, dependencies
and proof tools. For example, [search](../../examples/search/alunan.toml) imports
`../search-filters`. The compiler can read outside the selected directory.
`--locked` checks dependency selection. It provides no sandbox.

Opening or saving the document runs `alunan check --json --locked` in
that directory. Checking the package resolves imports and runs its
required proofs. An error in another module can stop the check before
the compiler reaches the selected file. The server sends those errors
as messages. It includes related locations under the selected directory
in `relatedInformation` and skips locations outside it.

The compiler reports byte ranges without a document version. The
server compares the buffer text with the saved file, allowing Vim to
normalize CRLF to LF. It checks the saved bytes again after the compiler
returns and attaches the document version to `publishDiagnostics`.
Vim clears the old marks on edit and checks the buffer version again
when a reply arrives. Otherwise a check that started before the edit
could restore a mark after Vim cleared it. Saving a repair replaces
the previous diagnostics with an empty list. The server does not watch
other files. Save the selected file again after a dependency changes.

An exit status of 1 with an empty compiler report means a required
proof remains open. Exit 2 means the check could not run to completion.
The server reports these failures with `window/showMessage`. Neither
failure supplies a source range.

## Use it

Use Python 3.9 or later and Vim with job, LSP channel and text property
support. The client uses `uri_encode()` and the UTF-16 argument to
`byteidxcomp()`. The checks below ran on Vim 9.1.1752.

From the repository root, set `ALUNAN` to the absolute path of your
compiler and open a saved file in a package you trust.

```sh
export ALUNAN="$PWD/target/debug/alunan"
vim -S editors/vim/diagnostics.vim examples/search/src/main.alu
```

```vim
:let g:alunan_compiler = $ALUNAN
:let g:alunan_root = getcwd() . '/examples/search'
:AlunanDiagnostics
:lopen
```

Vim underlines each error and lists its message in the location list.
Related locations use one-based line numbers and UTF-16 columns.
To check the route decoder, open `examples/issue-api/src/routes.alu`,
set `g:alunan_root` to `getcwd() . '/examples/issue-api'` and run
`:AlunanDiagnostics` again. The command replaces the previous session.
Use `:AlunanDiagnostics!` to stop.

## Checks

```sh
python3 -B editors/test_diagnostics.py
vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-diagnostics.vim
```

The [protocol tests](../../editors/test_diagnostics.py) control when
the compiler replies and check how the server handles a changed file,
an open proof and a failed command. The [Vim test](../../editors/vim/test-diagnostics.vim)
edits copies of both packages. It checks the eight-byte underline and
the location list, discards a late reply, then waits for the server to
confirm the repair.
