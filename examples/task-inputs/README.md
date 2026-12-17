# Observe the files for a task

Add these dependencies to a sibling package.

```toml
[dependencies]
task_config = { path = "../task-config" }
task_inputs = { path = "../task-inputs" }
task_key = { path = "../task-key" }
```

## Grant the project and tools separately

The [native caller](tests/caller/src/main.alu) takes a recursive
`&ReadDir<Project>` with pattern `b"**"` and a separate
`&ReadDir<Tools>` with pattern `b"*"`. Its launcher sets four grants
to the same [managed project directory](../../docs/adr/0120-managed-directories.md).
The fifth grant allows reads in a directory of tools.

```sh
export ALUNAN_DIR_LIST=managed:/work/project
export ALUNAN_DIR_INSPECT=managed:/work/project
export ALUNAN_DIR_DESCEND=managed:/work/project
export ALUNAN_DIR_READ_Project=managed:/work/project
export ALUNAN_DIR_READ_Tools=managed:/opt/tools
```

A tool ID has 1 to 64 ASCII letters, digits, underscores or hyphens.
For `tool = "alunan"`, put the regular executable at `/opt/tools/alunan`.
A launcher that also runs the command must keep
`ALUNAN_TOOL_alunan=/opt/tools/alunan` bound to that same file throughout
the run. The [execution grant](../../docs/adr/0402-granted-tools.md)
gives no read access. This package never launches the tool.

## Compute the two digests

1. Validate the entire manifest with [task_config](../task-config/README.md).
   Keep its bytes as `data` and select a declaration with `task`.
2. Call `projectPaths(&mut paths, alloc)` to refill a `Buffer<A>`.
   This clears any previous listing. Pass `paths.bytes()` unchanged
   to every task on this stable tree.
   Free the buffer even on failure. Repeat the walk after files change.
3. Call `toolDigest(tools, id, &mut digest)` with the exact tool name
   and a 32-byte destination. Pass `&digest[0..32]` to `startKey`.
4. Add the declared arguments, environment, inputs and outputs in
   [task_key order](../task-key/README.md#hash-one-task). Then call
   `addInputs(&mut state, &mut tail, project, paths.bytes(), data, move inputs)`
   with the selected task's input span. Add the dependency keys and finish.
5. Call `outputDigest(project, paths.bytes(), data, move outputs, &mut output)`
   with the output span and another 32-byte destination. Compare both
   digests against the record of a successful run. A missing output
   prevents reuse. After the command succeeds, collect fresh observations
   before recording its outputs.

Check every Boolean result. On failure, discard the partial state and
any destination bytes. A failed observation can never justify reuse.
See [ADR 0409](../../docs/adr/0409-task-inputs.md) for path rules and
the launcher's obligations.

## Verify the package

Run in `examples/task-inputs` with Python 3.11 or later and Alunan on
`PATH`.

```sh
alunan check --locked
alunan lint --locked
alunan test --locked
alunan fmt --check
(cd tests/caller && alunan build --locked)
python3 -B verify_files.py "$(command -v alunan)"
python3 -B verify.py "$(command -v alunan)"
```

The [file verifier](verify_files.py) uses a C compiler to inject short
reads, a read failure and an interrupted close. It checks the digest
and counts how many times the caller closes the file.

The [manifest verifier](verify.py) passes the manifest text and one or more task
names as arguments. It supplies one 32-byte dependency key on stdin per
dependency in declaration order. The caller writes the 32-byte task key
and the 32-byte output fingerprint for each selected task. Discard all
output on a nonzero exit.
