# 1000. Freeze ten tasks before comparing agent repairs

## Question

If a program acquires the first resource and the second request fails,
can the caller tell whether the program released the first resource?

```sh
rg -n 'openAppend|close|move hits' tests/programs/record-grants.alu
rg -n 'release|acquire|return 2' scripts/ergonomics/public/{tasks/10,repair}
rg -n 'starter|submission|invoke' scripts/ergonomics/run.py
rg -n 'leases|leak|double' scripts/ergonomics/private
```

In [the file example](../../tests/programs/record-grants.alu), follow
`hits` into the error arm of the second open. The caller must consume
`hits` even though it never writes the record. An exit code alone cannot
distinguish that cleanup from a leak.

## Decision

Use the [same ten requests](../post-wave-6.md#ten-tasks) in Alunan,
Rust and Go. Give each agent a copy of one prompt, its examples and
the matching starter. The [runner](../../scripts/ergonomics/run.py)
chooses the broken starter for task 10. Follow `submission` to see which
sources reach the compiler. The runner rebuilds those sources in private
after the session ends. This keeps private cases out of the project and
prevents an old binary from passing after a broken edit.

Task 10 represents each resource as a lease. The caller grants the first
lease and denies the second. It must observe one release of the first
lease before exit. Follow the `+-` case in
[`leases`](../../scripts/ergonomics/private/check.py) through `finish`.
The broker expects `a`, EOF and exit 2. The
[controls](../../scripts/ergonomics/private/controls.py) omit that byte
or duplicate a release on success. A reader has to follow both ends
of the exchange to interpret a byte. A correct transcript cannot prove
that a native file descriptor closed. Keep the [file grant checks](0283-record-grants.md)
for that guarantee.

The same limit applies to the other tasks. A peer can withhold job
replies until both prerequisites arrive. That establishes overlapping
requests without assuming a thread count. A stalled client can expose
a blocking broadcast at a fixed payload size. It cannot establish
progress under every schedule. A committed log prefix and a versioned
file exercise recovery and stale edits without claiming crash durability
or database isolation.

The [operator instructions](../../scripts/ergonomics/README.md) separate
session observations from private verification. A successful rebuild
cannot recover the first diagnostic or a missing token count. Keep those
observations unknown when the original log lacks them.
