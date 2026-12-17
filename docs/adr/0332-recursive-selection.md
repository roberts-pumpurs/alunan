# 0332. Select recursive search inputs before opening files

## Question

With `recursive --ignore -g '*.alu' hit`, can `!src/cache/keep.alu`
restore a file below a directory excluded by `cache/`? Can a broken
`src/cache/.ignore` make the search fail?

```sh
rg -n 'cache/|test12' examples/search-filters/verify.py
rg -n 'orderedPaths|selectPaths|applyIgnore|glob\(|readFile|searchFile' examples/search/src
rg -n 'supportedGlob' examples/search{,-filters}/src
rg -n 'readFile|openRead|readInto|close' examples/file-reader/src/lib.alu
rg -n 'applyIgnore|applyRule|directoryOnly|negated' examples/search-filters/src/ignore.alu
rg -n 'nextTree|visit\(|endTree' src/library/walkDir.alu
rg -n 'descend\(|push_tree\(' src/adr_0071_host_environments/walk.c
```

Follow the [recursive command](../../examples/search/src/bin/recursive/main.alu)
from the ordered names to the [selection code](../../examples/search/src/selection.alu).
The directory decision for `src/cache` excludes the entire subtree. The
command opens neither file. Reading the rule for `keep.alu` alone misses
the earlier directory decision.

## Decision

Keep [recursive search](0331-recursive-search.md) unfiltered by default.
Reuse the [path filters](0371-search-filters.md) through a locked path
dependency. The command owns the read grant and supplies raw bytes to
the filters. Both `recursive` and [`parallel`](0333-parallel-search.md)
accept `--ignore` and `-g`. Their [parser](../../examples/search/src/flags.alu) checks
`supportedGlob` before listing, so an invalid pattern fails even on an
empty tree.

With `--ignore`, load each listed regular `.ignore` in an included
directory before deciding on its children. The command looks ahead in
component order because `!first.alu` sorts before `.ignore`. Each entry starts
included. Apply the root rules first, then each deeper file in order.
A deeper rule can override an earlier file decision. It cannot reach
inside a directory that the command skipped.

Apply one positive glob to surviving files. A glob on a basename such
as `*.alu` must allow descent through directories such as `src`.
Unlike ripgrep's command-line overrides, the glob never takes priority
over an exclusion. The [comparison](../../examples/search/verify_selection.py)
checks the two filters separately and their intersection.

The read grant supplies both rule bytes and search input. The three
traversal grants supply only names and kinds. A listed rule file that
fails to open, read or close is an error. A symlink named `.ignore`
supplies no rules. A regular `.ignore` also remains a search candidate
under the same rules as its siblings. The scanner opens it again if
selected.

## Storage and order

The unfiltered command scans the original sorted paths. With either
option, `selectPaths` copies selected paths into a second buffer in that
order. Selection finishes before the first match prints. The scanner
then uses the same loop in both cases.

All descendants of a directory are contiguous. When a path enters a
new directory, `decide` returns the decision and the length of the
ancestor records that still apply. Each record stores the directory
name, a NUL, an eight-byte length and the rule bytes. A filename cannot
contain NUL, but rule bytes can. Adding a sibling's rules can require
copying the common ancestor records. Each entry rescans the applicable
rules. Follow `skipSubtree` to see which paths never reach `readFile`
or `searchFile`.

## Traversal limit

The [walker](0320-recursive-directory-walk.md) opens a directory before
reporting its name. Returning false ends the entire walk. Selection
therefore saves regular file opens but still pays the cost of listing
and sorting names below excluded directories. A listing failure there
still returns 2.

To skip enumeration, the provider would have to defer descent and let
the visitor skip one subtree. The caller would also need to identify a
directory's rule file before the first child decision, independent of
host enumeration order.
