# 0409. Observe declared files under separate project and tool grants

## Question

Why does editing `src/lib.alu` change only the key for `test`, while
replacing `alunan` changes all four keys?

```sh
rg -n 'tasks\.|tool =|inputs =' examples/task-config/tasks.toml
rg -n 'projectPaths|toolDigest|startKey|addInputs|outputDigest' examples/task-inputs/{src,tests/caller}
rg -n 'before|runEnd|lookup|covered' examples/task-inputs/src
rg -n 'walkTree|EntryKind' src/library/walkDir.alu
rg -n 'open_regular|O_NOFOLLOW_ANY|RESOLVE_NO_SYMLINKS' src/adr_0071_host_environments/files.c
```

Only `test` declares `src`. All four declarations name the same tool.
Follow [observe](../../examples/task-inputs/tests/caller/src/main.alu)
to see where each digest enters the [task key](0405-task-keys.md).
The declaration identifies the tool by name. To find the executable
you must also inspect the launcher's grants.

## Decision

Walk the project once per stable tree. Retain the relative path and kind
of each entry. The [collector](../../examples/task-inputs/src/paths.alu)
stores one kind byte, the path and a NUL terminator. It merges adjacent
runs of ordered entries until the buffer has one sorted run.
[Search](../../examples/search/src/paths.alu) discards
directories and links in `orderedPaths`. That would make an empty input
directory indistinguishable from an absent path and hide links under
a declared directory.

Use exact relative names with slash separators. Reject empty names,
empty components, `.` and `..`. Visit declarations in array order.
For a directory, include every regular file below it, including hidden
files. Order by component bytes, so `a/file` precedes `a-`. Include
each file once, even when two declarations cover it. An empty directory
adds no files. A confirmed missing input adds a `Field.Missing` record.
Follow [lookup](../../examples/task-inputs/src/inputs.alu) to find the
range for one declaration. Then follow `covered` to see which earlier
declarations already supplied the same files.

A link on the selected path or inside the selected tree fails observation.
An open or read failure cannot establish absence.

Hash each tool and file as a stream with SHA-256. For outputs, start a
separate SHA-256 stream with ASCII `alunan.task-outputs` and version
byte 1. Append each declared output in order with `addFile`, which
frames its path and raw digest. Every output must be a regular file.
A missing output prevents a hit. An edited output changes the fingerprint
without changing the task key unless it is also an input.

## Tradeoffs

The [walk grants](0320-recursive-directory-walk.md) must cover the same
project as the file read grant. The launcher must use the exact spelling
of names on disk and keep the tree stable during observation. The walk
can fail on an unreadable directory outside the selected inputs. The
walk buffer holds one tag and up to 4,095 path bytes. Longer paths fail
the walk. Sorting needs scratch space proportional to all path bytes.
Each declaration scans the list, but only selected files cost content
reads. Rebuild the list after a task changes the tree.

The [tool directory](../../examples/task-inputs/README.md#grant-the-project-and-tools-separately)
has a separate read grant. Each tool name is one component and names
the executable itself. The launcher must keep `ALUNAN_TOOL_<id>` set
to that same absolute file throughout the run. The package cannot
compare grants or prevent a change between observation and execution.
