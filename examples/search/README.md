# Search for literal bytes

Run these commands from the repository root on a
[supported native host](../../docs/adr/0120-managed-directories.md).

```sh
cargo build --locked
(
    cd examples/search &&
    ../../target/debug/alunan check --locked &&
    ../../target/debug/alunan build --locked --bin search -o ../../target/search &&
    ../../target/debug/alunan build --locked --bin recursive -o ../../target/recursive
)
ALUNAN_DIR_READ_SearchRoot="managed:$PWD/docs/adr" \
    target/search openChecked 0033-checked-paths.md 0035-library-policies.md
```

The first hit is on line 9 of `0033-checked-paths.md`. The directory
grant determines where the command opens both files. Use a directory
you control, with regular files and stable mounts. The native launcher
requires the grant before it can inspect the arguments. For stdin alone,
grant an empty directory.

```sh
empty=$(mktemp -d)
printf 'skip\nopenChecked' | ALUNAN_DIR_READ_SearchRoot="managed:$empty" target/search openChecked
rmdir "$empty"
```

The result is `<stdin>:2:openChecked` followed by a newline.

## Explicit files and stdin

`search PATTERN [FILE ...]` takes no flags. A leading dash is literal.
Use a nonempty, case-sensitive byte pattern without LF. The host cannot
pass NUL in an argument. With no files, the command reads stdin. A file
named `-` is an ordinary file.

Each file must be a basename under the granted directory. The command
rejects leading dots, slashes, links and directories. It reads files
in argument order, including repeated names. It applies no ignore rules.

Each matching line produces `path:line:text` and LF, even when the input
lacks a final LF. Line numbers start at 1 for each input. Only LF ends
a line. The command preserves CR, NUL and invalid UTF-8 bytes. It writes
the filename as supplied, without escaping colons or newlines.

| Exit | Meaning |
| --- | --- |
| 0 | At least one line matched and the search succeeded. |
| 1 | The search succeeded without a match. |
| 2 | The arguments, grant, allocation or I/O failed. Earlier output can remain on stdout. |

See [ADR 0330](../../docs/adr/0330-literal-search.md) for the file and
stream contracts.

The [library](src/lib.alu) exports `search::matches(line, pattern)`.
It returns false for an empty pattern. The command checks for LF in the
pattern before it reads any input. The [matcher tests](tests/matcher.alu)
need no directory or stream grants.

## Recursive search

`recursive PATTERN` searches every regular file under one directory.
Set all four grants to the same managed absolute path. Keep output files
outside the tree.

```sh
root="managed:$PWD/docs"
ALUNAN_DIR_LIST="$root" ALUNAN_DIR_INSPECT="$root" \
    ALUNAN_DIR_DESCEND="$root" ALUNAN_DIR_READ_SearchRoot="$root" \
    target/recursive openChecked
```

The command includes hidden and ignored files. It skips links and other
nonregular entries. It sorts names before opening files and prints
`./` before each relative path. It compares raw bytes one component at
a time, so `./a/f` precedes `./a.txt`. A separate read grant lets the
launcher choose a different directory for file contents. The runtime
checks that the three traversal grants agree.

Both commands use the same literal pattern, line rules and exit codes.
They search binary data and run serially. Neither command supports globs,
regex, Unicode case folding, color or JSON output. See
[ADR 0331](../../docs/adr/0331-recursive-search.md) for the storage costs
and path limits.

## Compare with ripgrep

After the build, run the [verifier](verify.py) from the repository root.
It needs Python 3, Git, tar, ripgrep and the snapshot commit in local Git
history.

```sh
python3 -B examples/search/verify.py target/search
```

The verifier extracts `git archive 2969554b928b2f01bb2112f06f0926d08a897505`.
It grants each of 127 directories separately and passes the same ordered
basenames to both programs. It compares all output bytes and exit codes
for `openChecked` and `absent-pattern-2969554-zz`. The 1,652 eligible files
contain 41 matching lines for the first pattern and none for the second.
The 21 dot-prefixed basenames fall outside the file policy.

Run the equivalent search for the two sample files in the extracted
`docs/adr` directory.

```sh
rg --no-config -a -F -H -n --color never --no-heading -E none -j1 -- \
    openChecked 0033-checked-paths.md 0035-library-policies.md
```

The verifier passes `-` to ripgrep for stdin. Generated cases cover a
pattern across two reads, CRLF, binary data, missing grants, an error
after a match and files five directories deep. The pipe checks pause
the reader, then try resuming it, closing it and interrupting the writer
in separate runs.

## Verify recursive search

```sh
python3 -B examples/search/verify_order.py target/recursive
python3 -B examples/search/verify_stream.py target/recursive
python3 -B examples/search/verify_recursive.py target/recursive
```

The [snapshot check](verify_recursive.py) runs the
[literal search baseline](../../docs/general-purpose.md#literal-search-baseline)
on the full archive. It compares stdout in program order and checks both
exit codes. On that snapshot, `openChecked` produces 3,877 bytes and exits
0. The absent pattern produces no output and exits 1.
