# Read a task manifest

Add `task_config = { path = "../task-config" }` under `[dependencies]`
in a sibling package. The [library](src/lib.alu) takes the file as
`Bytes`. The caller owns the bytes and supplies any storage or I/O.

## Task file

The [example manifest](tasks.toml) lists the commands for this package.
A task can refer to a later declaration.

```toml
[tasks.test]
tool = "alunan"
args = ["test", "--locked"]
deps = ["check"]
env = ["LANG=C"]

[tasks.check]
tool = "alunan"
args = ["check", "--locked"]
```

Use at least one `[tasks.NAME]` table. Give each task a unique name and
each field at most once. Names are case sensitive. Use one or more
ASCII letters, digits, underscores or hyphens for task names, tool
names and dependency names.

| Field | Type | Meaning |
| --- | --- | --- |
| `tool` | Required string | The name of an executable grant. The caller resolves the grant. |
| `args` | String array | Each string is one argument, including an empty string. |
| `deps` | String array | Task names in declaration order. The graph builder resolves them. |
| `inputs`, `outputs` | String arrays | Paths as supplied. The decoder grants no file access. |
| `env` | String array | Explicit `KEY=value` entries. Omission supplies no environment. |

Environment keys match `[A-Za-z_][A-Za-z0-9_]*`. Split at the first
`=`. Both `EMPTY=` and `A=x=y` are valid. No field invokes a shell,
expands variables or reads the parent environment.

## Supported TOML

Use UTF-8, LF or CRLF, and one table header or assignment per line.
The last line can end at EOF. Spaces and tabs can separate tokens.
Blank lines and `#` comments outside strings are allowed. Arrays can
span lines and end in a trailing comma.

Use bare keys and double-quoted, single-line strings. Inside a string,
a tab and `#` are literal. The decoder rejects backslash escapes, other
ASCII controls, DEL, literal strings, multiline strings, quoted keys,
dotted assignments, other tables, nested arrays and non-string values
inside arrays. It rejects unknown fields. See the [syntax tests](tests/syntax.alu)
and [schema tests](tests/tasks.alu) for byte locations.

## Read tasks in order

1. Call `validate(data)` before consuming a task. It checks the entire
   file and returns the task count. Match `ConfigError.At(offset, problem)`
   on failure. The zero-based byte offset can equal the file length at EOF.
2. Keep the same bytes. Call `task(data, 0)` for the first task and
   `task(data, next)` for each remaining task. The last `next` equals
   `data.len()`. The [caller](tests/caller/src/main.alu) shows how to
   unpack a `Task` and check its ranges before slicing.
3. Read each `Span` as `start..end`, excluding the end byte. Name and
   tool ranges contain just the identifier. Missing arrays use `0..0`.
   Present arrays include their brackets, even for `[]`.
4. Start a present array with `item(data, span.start + 1)`. Read the
   unquoted bytes at `start..end` and advance to `next`. Stop on
   `done`. An empty string has equal offsets and `done` is false.
   A malformed item returns an error.

Only `validate` checks UTF-8 and repeated task names across the file.
The lower-level `statement` reader recognizes syntax without checking
the task schema. [ADR 0400](../../docs/adr/0400-task-manifests.md)
explains the cost of the duplicate check.

## Verify the decoder

With Alunan on `PATH` and Python 3.11 or later, run these commands in
`examples/task-config`.

```sh
alunan check --locked
alunan lint --locked
alunan test --locked
alunan fmt --check
python3 -B verify.py "$(command -v alunan)"
(cd tests/caller && alunan run --locked --bin inspect_tasks < ../../tasks.toml)
```

The [verifier](verify.py) compares task order and field values with
Python's `tomllib`. The [interpreter caller](tests/caller/src/bin/compare.alu)
reads stdin and compares each field with arguments supplied by Python.
The native caller writes the decoded manifest back as TOML, including
any explicit environment values. Both callers read at most 16,384 bytes
and reject larger files. The library has no fixed input buffer.
