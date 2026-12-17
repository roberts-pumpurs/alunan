# 0330. Search explicit files and stdin for literal bytes

## Question

Can `search openChecked first missing` print a match from `first` and
still exit with status 2? Can a caller omit the directory grant when
it pipes the same text to stdin?

```sh
rg -n 'fn main|SearchRoot|openRead|ReadFile.close|matches\(' examples/search/src
rg -n 'directory_grant|release_root|failed' src/adr_0039_native_backend/entry.rs
rg -n 'directory_grant|open_regular|NOFOLLOW|S_ISREG' src/adr_0071_host_environments/files.c
(cd examples/search && ../../target/debug/alunan explain --host --locked --bin search)
```

Follow the argument loop in [main](../../examples/search/src/main.alu)
through the open, scan and close of each file. A hit changes the
success status. It cannot cancel the next open or erase a later error.
The [native launcher](../../src/adr_0039_native_backend/entry.rs)
acquires every directory before calling `main`. Even a successful scan
can exit with status 2 if the launcher fails to release the root.

## Decision

Use one native entry point for `search PATTERN [FILE ...]`. With no
files it reads stdin. Otherwise it reads each named file in order.
The [directory policy](0121-directory-inputs.md) selects
`ALUNAN_DIR_READ_SearchRoot`. Its pattern `*` admits one nonempty
component that does not start with a dot. The
[provider](../../src/adr_0071_host_environments/files.c) checks the
actual open and rejects links and nonregular files. An argument never
grants access. There is no directory listing or implicit ignore rule.

The shared entry point costs stdin callers a
[managed directory](0120-managed-directories.md) grant. An empty
directory suffices. A separate stdin binary could drop that requirement
but would give callers two commands for the same search.

Use one `scan` loop for both inputs. Follow `Input.read` to the handler
installed by `searchStdin` or `scanFile` to tell which descriptor supplies a
chunk. This extra lookup keeps line numbering and EOF handling in one
place. The library's [visitLines](../../src/library/visitLines.alu)
reads only stdin and [readFile](../../examples/file-reader/src/lib.alu) buffers
the whole file.

Split on LF and search each line as bytes. Finish a nonempty suffix
at EOF. Keep CR, NUL and invalid UTF-8. Match a nonempty literal at
any byte offset. Emit each matching line once with the supplied name
or `<stdin>`, its one-based decimal line number and the line itself.
Separate the fields with colons and terminate the result with LF.
Raw output preserves filename bytes but a colon or LF in a name makes
the fields ambiguous.

Stream completed lines to stdout as they match. Storage for a line
can grow with the longest input line. A slow reader can block the
writer. A later error can leave output behind. Scripts must check the
status before they treat the results as complete. Return 0 for a hit,
1 for no hit and 2 for an invalid invocation or a failed operation.

## Check

Run the [package checks](../../examples/search/README.md#compare-with-ripgrep)
against ripgrep. The fixture driver grants each directory separately.
Only the driver enumerates the snapshot. The application rejects
`child/data` even when the caller can search `data` under a separate
grant for `child`.
