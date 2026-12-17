# 0331. Search a directory in path order

## Question

If the host lists `a.txt` before `a/f`, which match prints first?
Can the command read either file with only the traversal grants?

```sh
rg -n 'orderedPaths|walkTree|EntryKind|SearchRoot|searchFile|fn before' examples/search/src
rg -n 'openRead|ReadFile.close|fn scan|fn report|stopping\(' examples/search/src
rg -n 'walk_grant|finish_tree|open_regular|grant_read' src/adr_0071_host_environments/{walk,files}.c
(cd examples/search && ../../target/debug/alunan explain --host --locked --bin recursive)
```

Follow `orderedPaths` in the [recursive command](../../examples/search/src/bin/recursive/main.alu).
The [walker](0320-recursive-directory-walk.md) reports names in host order.
The [path module](../../examples/search/src/bin/recursive/paths.alu) decides
which names to save and how to order them. The
[scanner](../../examples/search/src/scanner.alu) opens each file under
the read grant. The list alone gives no authority to open a file.

## Decision

Build a second binary, `recursive [--json | --color] [--] PATTERN`. Its `SearchRoot` policy uses
`b"**"` for relative paths, including hidden names. The
[explicit command](0330-literal-search.md) keeps `b"*"` and needs no
traversal grants. Both call the same scanner. To find the policy for a
generic file open, follow `searchFile` back to the binary's `ReadDir`.

Set the list, inspect, descend and read grants to the same managed
directory. The launcher checks the first three for equality. It opens
the read root independently. A different read root supplies the contents
at the listed names. Use a stable tree under the launcher's control.
A file can change between listing and opening.

Keep regular files, including binary data and files under ignored
directories. Skip symlinks and other nonregular entries. If the walker
reports a vanished entry or fails, stop before printing any matches.
Compare components as unsigned byte strings, with the shorter prefix first.
The component `a` precedes `a.txt`, so `./a/f` prints first. Add `./`
only when printing. Preserve line order within a file.

## Storage and failure

The walker needs one cursor per active directory. It closes the cursors
before the first file opens. The 4,096-byte walk buffer reserves one byte
for the entry kind. A relative path longer than 4,095 bytes fails the
walk. The file provider also requires a path shorter than `PATH_MAX`,
which can impose a lower limit.

Copy each borrowed path into a growable buffer with a NUL terminator.
NUL cannot occur in a filename. For N files and B bytes including the
terminators, merge sort uses O(B) storage and O(B log N) work. Each pass
merges runs into a second buffer and swaps the two buffers. This delays
the first result until every name has been collected and sorted. It
lets the scanner stream matches without saving their contents for a
later sort.

Open one file at a time. The scanner reads 8,192 bytes at a time and
can retain a line across reads. A line without LF can span the whole
file. Close each file before checking the scan result. A failed open,
scan or close returns 2, even after an earlier match. A successful search
returns 0 for a match and 1 otherwise.

The walker checks for cancellation between host operations. Sorting
can delay cancellation. Follow `Cancellation.stopping()` in `FileInput`
to the handler in each binary. The recursive command checks
`Threads.stopping()` before each read and after the last file, since a
signal can arrive while it writes the final line. This needs no thread
grant.

The [native writer](../../src/adr_0039_native_backend/runtime.c) retries
interrupted writes. After SIGINT or SIGTERM, a full output pipe can
still block until the reader drains it or closes it.

## Check

Run the [recursive checks](../../examples/search/README.md#verify-recursive-search).
The [snapshot verifier](../../examples/search/verify_recursive.py) compares
stdout directly with ripgrep. Sorting the result in the verifier would
hide a dependency on directory enumeration order.
