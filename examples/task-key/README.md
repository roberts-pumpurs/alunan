# Compute a task key

Add `task_key = { path = "../task-key" }` under `[dependencies]` in a
sibling package. The [library](src/lib.alu) uses core. The caller
supplies bytes, storage and dependency keys.

## Hash one file or tool

1. Create a fresh `let mut state = sha256();` and a separate
   `let mut tail = [0u8; 64];` for each active stream.
2. Call `update(&mut state, &mut tail, chunk)` for each read in order.
   Keep the same tail across calls. An empty file needs no updates.
3. At EOF, call `finish(&mut state, &mut tail, &mut digest);` with
   `let mut digest = [0u8; 32];`. Use `&digest[0..32]` as the raw digest.
   Discard the state after this call.

Stop and discard the state if a read fails or a hash operation returns
`false`. SHA-256 accepts at most 2^61 minus 1 whole bytes per stream.

## Hash one task

Use a fresh state and tail. Pass `&mut state, &mut tail` as the first
two arguments to every call below. Check each Boolean result before
continuing. The [manifest caller](tests/caller/src/main.alu) uses
[task_config](../task-config/README.md) to read the selected declaration.

| Order | Call after the first two arguments | Values |
| --- | --- | --- |
| 1 | `startKey(..., name, grant, toolDigest)` | Task name, tool grant name and 32-byte tool digest. |
| 2 | `addField(..., Field.Argument, value)` | One call per argument, including empty arguments. |
| 3 | `addField(..., Field.Environment, entry)` | One explicit `KEY=value` entry per call. |
| 4 | `addField(..., Field.Input, path)` | Each declared input, including directories. |
| 5 | `addField(..., Field.Output, path)` | Each declared output path. |
| 6 | `addFile(..., path, digest)` or `addField(..., Field.Missing, path)` | Each observed path with its 32-byte digest or confirmed absence. |
| 7 | `addDependency(..., name, key)` | Each dependency name with its 32-byte task key. |
| 8 | `finish(..., &mut dest)` | Write the 32-byte task key. |

Preserve array order. An omitted array and an empty array both supply
zero entries. Use a deterministic order for observed paths. For example,
the [verifier](verify.py) visits inputs in declaration order and sorts
the files under each directory. It computes dependency keys before the
tasks that use them. See [ADR 0405](../../docs/adr/0405-task-keys.md)
for the encoding and the limits of a key.

## Verify the package

Run these commands in `examples/task-key` with Python 3.11 or later
and Alunan on `PATH`.

```sh
alunan check --locked
alunan lint --locked
alunan test --locked
alunan fmt --check
python3 -B verify_digest.py "$(command -v alunan)"
python3 -B verify_key.py "$(command -v alunan)"
python3 -B verify.py "$(command -v alunan)"
```

The [digest verifier](verify_digest.py) compares a streaming Alunan
[caller](tests/digest/src/main.alu) with Python's `hashlib`. It checks
padding boundaries, binary input, an 8 MiB file and the compiler itself.

The [field verifier](verify_key.py) checks argument boundaries, field
order, missing paths and changes to individual values in both engines.

The [manifest verifier](verify.py) reads [tasks.toml](../task-config/tasks.toml) with
`tomllib`. It supplies SHA-256 digests of the compiler executable and
the input files. The Alunan caller decodes the same manifest and
compares its result with the Python key. Both engines check the four
original tasks. The native caller also checks which tasks change after
each edit. The verifier runs no manifest commands.
