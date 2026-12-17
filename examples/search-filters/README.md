# Filter search paths

Add `search_filters = { path = "../search-filters" }` under
`[dependencies]` in a sibling package. The [example caller](tests/caller/src/main.alu)
matches paths and applies rules without filesystem grants.

Supply a nonempty path relative to the search root. Separate components
with `/`. Omit leading and trailing slashes, empty components, `.` and
`..`. The caller supplies the entry kind. The filters do not check
whether the path exists or whether the caller can open it.

## Match a path

`supportedGlob(pattern)` checks the syntax without a path. The
[recursive command](../search/README.md#select-recursive-inputs) uses it
to reject invalid globs even when the directory is empty.

`glob(path, pattern)` returns `Glob.Match`, `Glob.Miss` or
`Glob.Unsupported`. It compares bytes exactly, including invalid UTF-8.
A leading dot has no special meaning.

| Pattern | Matches |
| --- | --- |
| `*.alu` | A basename ending in `.alu` at any depth. |
| `/main.alu` | Only `main.alu` at the root. |
| `src/*` | One direct child of the root's `src` directory. |
| `src/**` | Any descendant of `src`. The directory itself misses. |
| `**/test?.alu` | `test1.alu` and `a/b/test2.alu`. The `?` consumes one byte. |
| `src/**/main.alu` | `src/main.alu` and deeper copies under `src`. |

A slash anchors the pattern to the root. Within a component, `*` consumes
zero or more bytes. A whole `**` component can cross separators.
An empty pattern, a trailing slash, repeated slashes, backslashes,
brackets, braces and embedded double stars such as `a**b` are unsupported.

## Apply one ignore file

Start each entry with `Decision.Include`. For each active file, pass the
previous result to `applyIgnore(path, isDir, scope, rules, prior)`.
Use root-to-leaf order. Pass the directory that contains the file as
`scope`, with `b""` for the root. Pass its contents as `rules`.

Only descendants of that directory use its rules. Patterns see the path
relative to that directory. The last matching line wins. A leading `!`
selects `Decision.Include`. Other matches select `Decision.Exclude`.
A trailing slash restricts a rule to directories. Skip an excluded
directory before reading its children. A negation cannot restore a file
inside a directory the caller skipped.

Use LF or CRLF. The final line needs no terminator. Blank lines and lines
that start with `#` have no effect. Leading spaces count. Trailing spaces
do not. A rule must contain a pattern after the parser removes the
leading `!` and trailing `/`, if present. A missing or unsupported pattern
in an applicable file yields `Decision.Unsupported`, even for a directory
rule tested on a file. Later rules cannot clear that result.

## Check the subset

Run the [verifier](verify.py) at the repository root with Python 3,
ripgrep and a native Alunan compiler.

```sh
python3 -B examples/search-filters/verify.py target/release/alunan
```

The verifier supplies paths and rule bytes to the interpreter and the
native caller. It compares selected files with `rg --files --hidden -0`
on a generated tree. It checks each positive glob with ignores disabled,
then checks nested `.ignore` files without a glob. Separate arguments
exercise invalid UTF-8 even on filesystems that reject those names.

The caller applies ignore rules before a file glob. This example does
not implement ripgrep's command-line override precedence, Git's ignore
source selection, or recursive filesystem access. See
[ADR 0371](../../docs/adr/0371-search-filters.md) for the traversal contract.
