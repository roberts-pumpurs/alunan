# 0702. Follow imported functions and complete public names in Vim

## Question

Where does the HTTP server decode a request? Can the server import
the helper that reads the version?

```sh
rg -n 'decode\(|issue_api' examples/issue-http/{src/lib.alu,alunan.toml}
rg -n 'mod routes|pub use|pub fn decode|fn version' examples/issue-api/src/{lib,routes}.alu
```

The [caller](../../examples/issue-http/src/lib.alu) imports
`issue_api::decode`. The [manifest](../../examples/issue-http/alunan.toml)
maps `issue_api` to `../issue-api`. Follow the
[re-export](../../examples/issue-api/src/lib.alu) through the private
`routes` module to [the function](../../examples/issue-api/src/routes.alu).
The server can import `decode`. It cannot import `routes` or `version`.

With `use issue_api::decode as parseRoute;`, a search for `parseRoute`
stops at the import. Follow the original name through the same files.
The compiler also knows when a local binding hides an import. A search
for the spelling alone misses that distinction.

## Decision

Run each query in the selected package directory with the
[saved document](0701-saved-diagnostics.md) and its trusted compiler.
For a workspace member, select the directory with the member's
`alunan.toml`. A request can read dependencies outside that directory.
Each query runs a locked check for the native target, including
required proofs. This avoids a second module index in the editor.
Completion waits for the full check even when only the prefix changes.

```text
alunan editor --locked definition FILE BYTE
alunan editor --locked exports FILE MODULE
```

`FILE` is the absolute path to the saved caller. `BYTE` is a zero-based
offset in the function name. Count both bytes in CRLF. `MODULE` names
an Alunan module as seen at the top of that file, such as `issue_api`.
The editor reads one version 1 JSON object on success. A failed command
gives no answer.

- `definition` is null when the cursor has no target. Otherwise it gives
  the absolute `path`, the byte range `[start, end)` of the declaration
  name and the lowercase hexadecimal `sha256` of the file bytes.
- `exports` lists distinct public names in sorted order. A re-export
  contributes its public spelling. For example, the
  [search library](../../examples/search/src/lib.alu) exports
  `scanStatus` for the function named `status`.

To trace the answer, search the resolver and the command handler.

```sh
rg -n 'positions.local|edits.push' src/adr_0067_modules.rs
rg -n 'fn (public_names|definition|reference)' src/adr_0067_modules/editor.rs
rg -n 'query.answer|plan.execute|query.report' src/adr_0058_tooling_defaults.rs
```

The [resolver](../../src/adr_0067_modules.rs) rewrites a reference to
the symbol of its declaration. It skips names bound to locals. The
[query](../../src/adr_0067_modules/editor.rs) follows the rewrite at
the cursor and finds the public function with that symbol in another
module. Put the cursor on the final name in a qualified call. Only
functions declared in package source files have jump targets.
The method name in `lamp.sample()` has no such rewrite, even when the
[caller](../../examples/weather/simulation/src/main.alu) imports
`station::sample`.
For completion, the same resolver checks the module path and looks up
each candidate in the type and value namespaces. A private or ambiguous
binding contributes no name.

The compiler keeps the module tree through parsing and drops it before
type checking. The command holds the answer until the checks succeed.

The [adapter](../../editors/diagnostics.py) handles
`textDocument/definition` and `alunan/exports`. The latter takes
`textDocument` and a `module` string. An explicit module lets Vim ask
for names while the saved program still parses. Inserting a partial
`use` first would break the check.

The adapter checks the saved caller again after the compiler returns.
It compares the destination bytes with the compiler's digest before
converting the range to UTF-16 positions. Vim counts byte columns
from one. It ignores a late jump if the caller changed or the cursor
moved. It also checks the destination on disk and in the buffer before
jumping. Other package inputs must stay stable during a request. Run the
command again after a dependency changes.

## Use it

Start Vim in the repository root with the compiler built locally.

```sh
export ALUNAN="$PWD/target/debug/alunan"
vim -S editors/vim/diagnostics.vim examples/issue-http/src/lib.alu
```

```vim
:let g:alunan_compiler = $ALUNAN
:let g:alunan_root = getcwd() . '/examples/issue-http'
:AlunanDiagnostics
/decode(
:AlunanDefinition
```

Keep the cursor on `decode` while the check runs. Vim opens
`examples/issue-api/src/routes.alu` at the declaration.

To try completion, open `examples/search/src/flags.alu`. Set
`g:alunan_root` to `getcwd() . '/examples/search'` and run
`:AlunanDiagnostics`. Type `:AlunanImport search_filters::gl` and
press Tab. Vim waits for the compiler and completes `glob`. Press
Enter to insert `use search_filters::glob;` at the top of the buffer.
Vim leaves the edit unsaved. Completion lists exports even if you
already imported them. Save to check for conflicts or a mistyped name.

## Checks

```sh
cargo test --locked --test packages -- editor:: lexical_
cargo test --locked --test check_json
python3 -B editors/test_diagnostics.py
vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-diagnostics.vim
vim -Nu NONE -i NONE -n -es -V1 -S editors/vim/test-navigation.vim
```
