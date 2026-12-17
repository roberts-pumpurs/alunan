# Search for literal bytes

Run these commands from the repository root on a
[supported native host](../../docs/adr/0120-managed-directories.md).

```sh
cargo build --locked
(
    cd examples/search &&
    ../../target/debug/alunan check --locked &&
    ../../target/debug/alunan test --locked &&
    ../../target/debug/alunan fmt --check &&
    ../../target/debug/alunan build --locked --bin search -o ../../target/search &&
    ../../target/debug/alunan build --locked --bin recursive -o ../../target/recursive &&
    ../../target/debug/alunan build --locked --bin parallel -o ../../target/parallel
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

```text
search [--json | --color] [--] PATTERN [FILE ...]
```

Choose at most one output option. Only `--json`, `--color` and `--` have
special meaning before the pattern. Use `search -- --color` to find the
literal bytes `--color`, or `search --json -- --color` to get those hits
as JSON. After the pattern, every argument names a file.

Use a nonempty, case-sensitive byte pattern without LF. The host cannot
pass NUL in an argument. With no files, the command reads stdin. A file
named `-` is an ordinary file.

Each file must be a basename under the granted directory. The command
rejects leading dots, slashes, links and directories. It reads files
in argument order, including repeated names. It applies no ignore rules.

## Output

Only LF ends a line. Each matching line produces one result, even if the
pattern occurs twice. Line numbers start at 1 for each input. The command
preserves CR, NUL and invalid UTF-8 bytes. It ends each result with LF
even when the input lacks a final LF.

By default, `search` writes `path:line:text` with the filename as supplied.
`--color` makes the path magenta and the line number green, even in a pipe.
Both modes pass through any control bytes in the filename and text.

Use `--json` for scripts. Each line contains a JSON object. Decode
`path_hex` and `line_hex` as lowercase hexadecimal byte pairs. If line 2
of stdin is `hit`, then `search --json hit` prints this record.

```json
{"path_hex":"3c737464696e3e","line_number":2,"line_hex":"686974"}
```

Check the exit status before accepting the stream. A write failure can
leave a partial record. Diagnostics go to stderr.

| Exit | Meaning |
| --- | --- |
| 0 | At least one line matched and the search succeeded. |
| 1 | The search succeeded without a match. |
| 2 | The arguments, grant, allocation or I/O failed. Earlier output can remain on stdout. |

See [ADR 0330](../../docs/adr/0330-literal-search.md)
for file access and [ADR 0370](../../docs/adr/0370-search-output.md)
for output formats.

The [library](src/lib.alu) exports `search::matches(line, pattern)`.
It returns false for an empty pattern. The command checks for LF in the
pattern before it reads any input. The [matcher tests](tests/matcher.alu)
need no directory or stream grants.

## Recursive search

```text
recursive [--json | --color] [--ignore] [-g GLOB] [--] PATTERN
```

By default, `recursive` searches every regular file under one directory,
including hidden files and files named in ignore rules.
Set all four grants to the same managed absolute path. Keep output files
outside the tree.

```sh
root="managed:$PWD/docs"
ALUNAN_DIR_LIST="$root" ALUNAN_DIR_INSPECT="$root" \
    ALUNAN_DIR_DESCEND="$root" ALUNAN_DIR_READ_SearchRoot="$root" \
    target/recursive openChecked
```

The command skips links and other nonregular entries.
It sorts names before opening files and prints
`./` before each relative path. It compares raw bytes one component at
a time, so `./a/f` precedes `./a.txt`. A separate read grant lets the
launcher choose a different directory for file contents. The runtime
checks that the three traversal grants agree.

Both commands use the same literal pattern, line rules and exit codes.
The output modes include the same `./` prefix in the displayed path or
encoded path bytes. Both commands run serially. See
[ADR 0331](../../docs/adr/0331-recursive-search.md) for the storage costs
and path limits.

### Select recursive inputs

Quote the glob so the shell passes it to the command. This example
searches Alunan files under `examples` and respects nested `.ignore` files.

```sh
root="managed:$PWD/examples"
ALUNAN_DIR_LIST="$root" ALUNAN_DIR_INSPECT="$root" \
    ALUNAN_DIR_DESCEND="$root" ALUNAN_DIR_READ_SearchRoot="$root" \
    target/recursive --ignore -g '*.alu' -- openChecked
```

Use `--` before a literal pattern such as `-g` or `--ignore`.
Use `-g` once with a positive glob. A pattern without a slash matches
basenames at any depth. A slash anchors the pattern to the search root.
Within a component, `?` matches one byte and `*` matches zero or more.
Use `src/**/main.alu` to match `src/main.alu` and deeper copies.

With `--ignore`, each regular `.ignore` file supplies rules relative to
its directory. The command applies rules from the root down. The last
matching line wins. A trailing slash restricts a rule to directories.
A leading `!` restores a match unless an ancestor directory remains
excluded. The command skips all file reads below an excluded directory,
including nested rule files. It still lists the tree and reports listing
errors.

The glob filters the files that survive these rules, regardless of option
order. It cannot restore an ignored file. A rule file can itself appear
in the results. The command reads no Git or global ignore settings.

Empty globs, negative globs, bracket classes, braces, escapes and
embedded double stars such as `a**b` are unsupported. An invalid glob,
an unsupported rule in a loaded file or a failed read returns 2.
See the [pattern syntax](../search-filters/README.md) and
[ADR 0332](../../docs/adr/0332-recursive-selection.md).

## Parallel search

Use `recursive` by default. In the [measurements](../../docs/adr/0333-parallel-search.md#measurements),
starting workers for each batch cost more time than it saved on the
repository snapshot. To exercise one or two workers, pass the count
before the same options and pattern. Grant threads separately.

```sh
root="managed:$PWD/examples"
ALUNAN_DIR_LIST="$root" ALUNAN_DIR_INSPECT="$root" \
    ALUNAN_DIR_DESCEND="$root" ALUNAN_DIR_READ_SearchRoot="$root" \
    ALUNAN_THREADS=all target/parallel 2 --ignore -g '*.alu' openChecked
```

The parent reads one file at a time and joins the workers before
printing in path and line order. It retains the sorted paths. A batch
holds up to 64 KiB or one longer line. A blocked output pipe can delay
shutdown until the reader drains or closes it.

```sh
python3 -B examples/search/verify_parallel.py target/debug/alunan target/recursive target/parallel
python3 -B examples/search/measure_parallel.py target/recursive target/parallel
```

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

## Check the output modes

```sh
python3 -B examples/search/verify_json.py target/search
python3 -B examples/search/verify_color.py target/search
python3 -B examples/search/verify_output.py target/search
```

The JSON check compares decoded records with the original input bytes.
It reports a skip if the filesystem rejects an invalid UTF-8 filename.
The color check compares plain and colored output byte for byte with
their expected records. The last check covers option parsing, missing
grants, a missing file after a hit, output before EOF and readers that
pause or close the pipe.

## Verify recursive search

```sh
python3 -B examples/search/verify_order.py target/recursive
python3 -B examples/search/verify_stream.py target/recursive
python3 -B examples/search/verify_recursive.py target/recursive
python3 -B examples/search/verify_selection.py target/recursive
```

The [snapshot check](verify_recursive.py) runs the
[literal search baseline](../../docs/general-purpose.md#literal-search-baseline)
on the full archive. It compares stdout in program order and checks both
exit codes. On that snapshot, `openChecked` produces 3,877 bytes and exits
0. The absent pattern produces no output and exits 1.

The [selection check](verify_selection.py) compares the same snapshot
with `-g '*.alu'` against ripgrep. Expect ten matching lines in six files.
On the [31-file tree](../search-filters/verify.py), `--ignore` selects
18 files and `-g '*.alu'` selects 12. Together they select nine.
