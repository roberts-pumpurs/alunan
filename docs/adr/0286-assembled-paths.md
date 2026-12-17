# 0286. Prove a path from the bytes written into a caller's array

Accepted for [ADR 0034, prototype check 3](0034-general-refinements.md).

## Question

How can `visit` open `api/today.log` when neither argument ends in
`.log` and no guard checks the completed name?

```sh
rg -n 'pattern|accepts<|out\[|openChecked|with grant|visit\(' tests/programs/assembled-path.alu
```

Follow `folder` and `stem` through the two loops in
[the writer](../../tests/programs/assembled-path.alu). Each passes
`Component.pattern`, which requires a nonempty name with no leading
dot, slash or NUL. The caller lends 16 bytes. The writer reserves five
bytes for the slash and suffix before adding either input length.
It returns 2 before the first write if the name will not fit.

The slice ends after the `g`. For `api` and `today`, it excludes the
last three bytes of the array. Searching for `Logs` finds the required
pattern and effects. To see why the bytes match, you still have to
follow the offsets and the stores.

## Decision

At a direct `openChecked`, use the concrete pattern of the directory
declaration. The [checker](../../src/adr_0034_general_refinements/assembled.rs)
walks back one loop per wildcard. Each loop has one entry and one
exit at its length test. The loop copies `src[i]` to the next position
plus `i`, starting at zero and advancing by one until `src.len()`.

In execution order, track the end of the written prefix as a list of
source lengths plus a constant. Each complete copy adds its length
and contributes one wildcard. Each constant store must write the next
byte. Require the exact pattern and a slice from zero to the computed
end. The slice must immediately precede the open in the lowered block.

The compiler checks the pattern itself with the
[byte matcher](../../src/adr_0029_scoped_io/append.rs). A literal star
is a valid one-byte example for each wildcard. This check rejects
invalid fixed bytes and extra wildcards. Replacing each star with a
checked component keeps it nonempty, preserves the separators and
cannot introduce a leading dot or NUL. Search for `proves_component`
to see how the checker requires a successful `*` predicate on every
path to each copy. The [ordinary policy check](0033-checked-paths.md)
still distinguishes declarations with identical patterns.

The proof covers this sequence of counted loops and straight-line
stores. A helper call inside the sequence, an early loop exit or a
different slice needs separate evidence. Use an explicit predicate
guard on the result for other builders. The compiler still checks
loans, bounds, effects and the grant. It adds no runtime fallback.

## Evidence

```sh
cargo test --locked --bin alunan --test native_grep --test packages -- assembled_path
```

The [interpreter](../../src/adr_0033_checked_paths/unix.rs) and
[sanitized native test](../../tests/native_grep.rs) count calls to the
spelling matcher. For `api/today.log` both count two component checks,
zero checks of the completed name, one open and one close. The
[shared cases](../../tests/support/assembled.rs) include a 16-byte name
that reaches the host and a 17-byte name that never does.

The [managed directory test](../../tests/packages.rs) opens an existing
regular file. A missing grant prevents entry. A missing file and a
symlink both fail at open. The matcher counts exclude the host's own
NUL check and copy into a terminated pathname. Search for
`open_regular` in [the host](../../src/adr_0071_host_environments/files.c)
to follow those checks and the confined lookup.
