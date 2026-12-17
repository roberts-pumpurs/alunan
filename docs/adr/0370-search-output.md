# 0370. Stream search results as JSON Lines or colored text

## Question

Can a script recover a filename that contains a newline and a matching
line that contains invalid UTF-8? What does `search --json -- --color`
write when it finds the literal pattern `--color`?

```sh
rg -n 'outputOption|fn report|writeMatch|writeJson|writeHex|writeColor' examples/search/src
rg -n 'fn writeAll|Output.write|WriteZero' src/library/writeAll.alu
```

Follow the argument loop in [options](../../examples/search/src/output.alu).
It consumes `--json`, stops at `--` and passes `--color` to the matcher.
After a hit, `report` calls [writeMatch](../../examples/search/src/output.alu)
with the output mode, path prefix, path, one-based line number and line bytes.
The [recursive command](0331-recursive-search.md) supplies `./` as the
prefix in all three modes. Explicit files and stdin use an empty prefix.
The extra call keeps the three formats independent of file access and
line splitting. Follow the selected arm to see which bytes reach stdout.

## Decision

Keep [plain output](0330-literal-search.md) as the default. Only reserve
`--json`, `--color` and `--` before the pattern so existing searches such as
`search -.*` keep working. Reject a second output option. The caller
chooses the format because a pipe can lead to either a pager or a parser.

[Color](../../examples/search/src/terminal.alu) adds ANSI magenta around
the path and green around the number. Each color ends before the colon.
The line stays raw. A filename can contain a colon, LF or terminal
controls, so neither text format gives scripts reliable field boundaries.

[JSON Lines](../../examples/search/src/json.alu) encodes the supplied
path or `<stdin>` in `path_hex` and the line without LF in `line_hex`.
Each byte takes two lowercase hexadecimal digits. This doubles the size
of both fields but preserves every byte without a UTF-8 check or a second
encoding for binary data. The decimal `line_number` is a JSON integer.

The scanner still buffers at most one unfinished line across reads.
The encoder writes up to 4,096 input bytes at a time through an 8 KiB
array. It never needs a second buffer as long as the line.
[writeAll](../../src/library/writeAll.alu) retries short writes. A failed
write can leave a partial record. A later file error can leave complete
records. Both errors give status 2.

## Check

Run the [output checks](../../examples/search/README.md#check-the-output-modes).
The JSON verifier uses Python's decoder and compares each field with
bytes read independently of the search program. The pipe test resumes
a paused reader and checks the full line, then closes the reader during
a second run and checks the diagnostic and status.
