# 0700. Report compiler errors at original source ranges

## Question

Which bytes should an editor underline if a developer replaces
`args.index` with `badToken` in the search command?

```sh
rg -n 'let i = args.index' examples/search/src/main.alu
rg -n 'unknown variable' src/adr_0036_compiler_architecture/lower.rs
rg -n 'original_span|diagnostic_sources|for_files' src
rg -n 'check_report|plan.execute' src/adr_0058_tooling_defaults.rs
```

The checker finds the unknown variable in the rewritten program.
Follow `Sources::original_span` to `Original::location` to see how a
rewritten name maps back to disk. The search command imports several
names before this expression. Counting bytes in the rewritten program
can put the underline on a different word.

## Decision

Use the compiler's primary and related labels for both terminal text and
JSON. A terminal caret gives a display column. A tab or a multibyte
character before the error makes that column a poor byte offset.
Inline modules keep one byte of padding per skipped byte so the same
mapping works inside a file. This costs space for the skipped prefix.

Run `alunan check --json --locked --bin search` in a copy of the
[search package](../../examples/search) with its sibling dependency
[search-filters](../../examples/search-filters). Before this change,
`check` underlined the name at line 19, column 13. Adding `--json`
printed usage. Both commands exited 2 with empty stdout.

With that edit, the new command exits 1 and writes one JSON object to
stdout. Here the package lives at `/work/search`.

```json
{"version":1,"diagnostics":[{"path":"/work/search/src/main.alu","start":674,"end":682,"message":"unknown variable `badToken`","related":[]}]}
```

Version 1 uses a string path and integer byte offsets into the original
UTF-8 file. Count both bytes in CRLF. Start at zero and exclude `end`.
A range with equal endpoints marks an insertion point. For example, a
missing `main` points to the end of the binary's root file. Each entry in
`related` has its own `path`, `start`, `end` and `message`. Resolve relative
paths from the command's working directory. Paths use the compiler's
display spelling. They cannot round-trip non-UTF-8 file names. Messages
are for display and can change.

| Exit | Meaning | Output |
| --- | --- | --- |
| 0 | All required checks passed. | One report with an empty diagnostics array. |
| 1 | The compiler rejected source. | One report with source diagnostics. |
| 1 | A required proof remains open. | One report with an empty array. Read the proof failure on stderr. |
| 2 | The command could not complete, for example because a lock was stale. | Read stderr. No report. |

The editor must check the exit status. Only `verify --json` emits proof
evidence. The check command still runs required proofs after compilation.
The flag works with a file or the usual package, workspace, binary and
target selection. Use `--suspension-sites` separately. Ordinary `check`
keeps its text and exit codes.

## Ordering and limits

The command stops at the first failing root in the usual selection order.
It reports the errors that the failing compiler stage collected.
`Error::combine` orders them by start, end and message in compiler source
order before mapping ranges to files. Related labels keep their order
within each error. Sorting by path would separate the report from the
order in the terminal.

Only failures with a source location produce an underline. Package
discovery, lock resolution, tool invocation and proof execution can fail
without a span. Use stderr for details in those cases.

The report describes saved files. It contains no buffer revision.
Discard marks when an input changes, ignore replies for older saves,
and replace all marks after the next check. An editor that uses UTF-16
positions must convert the offsets using the same saved bytes.

Run `cargo test --locked --test check_json` to exercise the
[editor client](../../tests/check_json.rs).
