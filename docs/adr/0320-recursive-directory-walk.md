# 0320. Visit one path at a time under a directory grant

Accepted for macOS and Linux.

## Question

Can a visitor read `src/lib/parser.alu` because the walker listed it?
What closes the three directory cursors if the visitor stops there?

```sh
rg -n 'walkTree|bind\(|openRead|readInto|close\(' tests/library/tree-read.alu
rg -n 'walkTree|beginTree|nextTree|endTree' src/library/walkDir.alu
rg -n 'walk_grant|descend|finish_tree|FsInspect_.*Tree' src/adr_0071_host_environments/walk.c
rg -n 'open_regular|grant_read|RESOLVE_' src/adr_0071_host_environments/files.c
rg -n -F '**' src/adr_0029_scoped_io/append.rs src/adr_0039_native_backend/path.c src/adr_0036_compiler_architecture/lower/append.rs
target/debug/alunan explain --host tests/library/tree-read.alu
```

Follow `bind(visit, input)` in the [reader](../../tests/library/tree-read.alu).
The visitor gets its `ReadDir<Repo>` from `main`. The walker supplies
only the relative name and its kind. Both modules export `FsOpenRead`.
The reader imports the traversal effect as `Descend` to distinguish it
from `FsOpenRead<Repo>`, which opens a regular file.

## Decision

Use `std::fs::walk::walkTree` for recursive traversal. It takes the same
arguments and effects as [walkDir](0189-directory-walk.md). Supply the
same managed absolute directory for `ALUNAN_DIR_LIST`,
`ALUNAN_DIR_INSPECT` and `ALUNAN_DIR_DESCEND`. The launcher must control
the root, ancestors and mounts throughout the walk. The provider checks
the three names at launch. It rejects a symlink at the root.

The walker visits each directory before its children, in depth-first
order. Siblings follow the host's enumeration order. The visitor borrows
raw path bytes separated by `/`, without a leading `./` or a terminator.
Storage must fit one tag byte plus the longest relative path. A short
buffer returns `ListError.Full` if cleanup succeeds. The caller can see
output from earlier visits even when a later step fails.

Skip `.` and `..`. Inspect each name relative to its open parent without
following links. Report a symlink as `Link` and skip its target. Open a
child directory with `O_DIRECTORY | O_NOFOLLOW` before reporting it.
A link substituted after inspection fails the open. A name lost before
inspection or descent yields `Vanished`. The tree can change between
visits and again before a file open.

The [provider](../../src/adr_0071_host_environments/walk.c) keeps one
open cursor per active directory. Each level borrows its name from the
parked parent. This avoids copying the tree or recursing on the native
stack. A deep path can exhaust descriptors. A wide directory costs no
extra cursors. Sorting siblings would require saving names or reopening
directories.

Only the [library loop](../../src/library/walkDir.alu) holds the cursor
handle. A successful `nextTree` advances the stream or ends it. The
[progress check](../../src/adr_0045_termination.rs) recognizes that
operation by its trusted declaration. Callers cannot invoke the cursor
operations directly. End of input and errors release every active level.
A visitor that returns false triggers `endTree` and returns `Ok(false)`
if cleanup succeeds. `SIGINT` and `SIGTERM` request cancellation.
The provider checks between operations and reports `Read(ECANCELED)`.
It cannot interrupt arbitrary visitor code. The existing `ListError` variants preserve a
work failure alongside a close failure.

## Reading a visited name

For a search of the same tree, also set `ALUNAN_DIR_READ_Repo` to
the same managed root. This is a separate grant. The launcher chooses
the read root independently. A caller can bind a shared directory with
a concrete policy to the visitor. The call still needs the file open,
read and close effects. The visitor owns each opened file until close.

The exact `PathPolicy` pattern `b"**"` allows recursive reads, including
`.gitignore` and `.config/item`. Reject empty components, absolute paths,
NUL bytes and components equal to `.` or `..`. Other patterns keep their
component limits and hidden-name rules. Append opens reject `**`.
The [native lookup](0029-scoped-io.md#native-directory-grants) still
requires a regular file, a name shorter than `PATH_MAX` and OS support
for lookup beneath a descriptor without links. A path that fits the
walk buffer can exceed the file provider's limit.

## Checks

Run `cargo test --locked --test packages directory_` and
`sh tests/library/tree-provider.sh`. The [oracle](../../tests/library/tree.py)
compares path bytes, kinds and contents with an independent filesystem
walk. The [fault tests](../../tests/library/tree-provider.c) check
descriptor recovery on cancellation, vanished entries, failed opens and
close errors. Run `sh tests/linux.sh` for both Linux targets. When an
emulator lacks `openat2`, the oracle requires the read to fail and reports
that it could not compare file contents.
