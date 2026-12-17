# Reuse successful tasks

Use `cached` for serial builds with a trusted [manifest](cached/tasks.toml).
It reads stdin and runs each tool in the current directory. A cache hit
launches no child and replays no output. Use the [preview](README.md#preview-the-order)
to see the full order without grants.

## Run the example

Start in `examples/tasks` with Alunan on your path. Create a fresh project
and private cache outside the source tree.

```sh
work=$(mktemp -d) || exit 2
alunan build --locked --bin cached -o "$work/cached" || exit 2
cp -R cached/project "$work/project"
cp cached/tasks.toml "$work/tasks.toml"
mkdir -m 700 "$work/cache" "$work/tools"
cp cached/tool "$work/tools/generate"
cp cached/tool "$work/tools/copy"
```

Set each read grant to the directory its name describes. Give the
publication grants the same directory as the cache read grant.
Use absolute paths for both executables.

```sh
build_example() (
    cd "$work/project" || exit 2
    export ALUNAN_DIR_LIST="managed:$work/project"
    export ALUNAN_DIR_INSPECT="$ALUNAN_DIR_LIST"
    export ALUNAN_DIR_DESCEND="$ALUNAN_DIR_LIST"
    export ALUNAN_DIR_READ_Project="$ALUNAN_DIR_LIST"
    export ALUNAN_DIR_READ_Tools="managed:$work/tools"
    export ALUNAN_DIR_READ_Cache="managed:$work/cache"
    export ALUNAN_DIR_CREATE="$ALUNAN_DIR_READ_Cache"
    export ALUNAN_DIR_RENAME="$ALUNAN_DIR_READ_Cache"
    export ALUNAN_DIR_SYNC="$ALUNAN_DIR_READ_Cache"
    export ALUNAN_TOOLS=1
    export ALUNAN_TOOL_generate="$work/tools/generate"
    export ALUNAN_TOOL_copy="$work/tools/copy"
    export ALUNAN_ARGV_generate=all ALUNAN_ARGV_copy=all ALUNAN_ENV_generate=all
    : > "$work/launches"
    "$work/cached" < "$work/tasks.toml" || exit $?
    cat "$work/launches"
)
build_example
build_example
printf 'second\n' > "$work/project/source"
build_example
cat "$work/project/bundle.txt"
```

The [tool](cached/tool) logs each launch. The first call prints
`generate`, `bundle` and `docs`. The second prints nothing. The edit
reruns `generate` and `bundle`. The final file contains `v1-second.zip`.

## Adapt the manifest

- Declare every file or directory a task reads. List each generated file
  as an output of its producer and an input of its consumer. Add the
  producer to the consumer's `deps`. Use exact relative paths. Each
  output must be a regular file.
- Omitted or empty `inputs` always force a launch. For a check that
  writes no files, declare its inputs and omit `outputs`.
- Use deterministic tools. Keep their interpreters and external libraries
  stable. Set `ALUNAN_TOOL_<id>` to the file named `<id>` under the
  [tool read root](../task-inputs/README.md#grant-the-project-and-tools-separately).
  The runner cannot compare these grants.
- Keep the tree stable except for the running task's writes. Give one
  runner exclusive use of a [private cache](../task-cache/README.md#configure-the-launcher)
  per project. Keep the cache outside the project and out of reach of
  task commands.

The [serial limits and exit statuses](README.md) apply. Invalid path
syntax exits 1 before any launch. Observation errors, cache errors and
missing outputs after success exit 2. See [ADR 0413](../../docs/adr/0413-incremental-tasks.md)
for the reuse decision.

Run the [native verifier](verify_cached.py) to check which tools launch
after edits, errors and interruption.

```sh
python3 -B verify_cached.py "$(command -v alunan)"
```
