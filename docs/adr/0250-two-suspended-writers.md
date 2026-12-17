# 0250. Check two suspended writers at different offsets

Accepted for [suspended writes](0240-write-all-when-ready.md).

## Question

Two connections call `send` with `abcdef`. The first confirms two bytes
and the second confirms three. Both park. If the second wakes first,
which bytes does each offer? If shutdown follows the first completed
write, how many bytes can the other writer confirm?

```sh
rg -n 'connection|send\(|Cancelled' verification/write-ready.alu
rg -n 'writeAllWhenReady|WhenReady|Output.write|at |Uncertain' src/library/writeAll.alu
rg -n 'write_when_ready|socket_ready|park\(|switch_task|waiting\[i\]' src/adr_0071_host_environments
rg -n 'untilPark|pairAgrees|pairTrace' verification/ReadyChecks.lean
rg -n 'poll_output|released|paired_native|paired_writes' verification/write-pair.c tests/lean.py
```

Follow [send](../../verification/write-ready.alu) through the imported
[writeAllWhenReady](../../src/library/writeAll.alu) to `writeAllWith`.
Each call keeps its own `at`. The handler passes the slice to
`Stdout.writeWhenReady`. On `EAGAIN`, the [provider](../../src/adr_0071_host_environments/native.c)
waits inside the same call. The loop cannot advance until the handler
replies.

## Decision

[ReadyChecks](../../verification/ReadyChecks.lean) starts two machines
from the same exported `send`. It steps each to `parkWrite` and keeps
both continuations before supplying either wake. Each machine gets its
own wake. The kernel checks the requests, offers, waits, wakes, replies
and results for all four pairs of wakes.

| Writer | Confirmed | Pending and retried on readiness | Cancelled before retry |
| --- | --- | --- | --- |
| a | 2 | `cdef` | `Uncertain(2, Cancelled)` |
| b | 3 | `def` | `Uncertain(3, Cancelled)` |

The [native probe](../../verification/write-pair.c) identifies each task
by its address on the first write. It scripts the short counts and
`EAGAIN`. The [comparison](../../tests/lean.py) observes the dispatcher
regain control with each task waiting for `POLLOUT` on stdout. It
records the wake when `switch_task` returns inside `park`.

Both tasks share one writable pipe. The probe passes a negative
descriptor to `poll` to suppress readiness for one task. Once both
park, the probe enables one task at a time. Python checks both orders.
A third run raises `SIGTERM` at the second park. Neither task may retry.

Two more runs raise `SIGTERM` in `released` after the dispatcher cleans
up the first task. The other task must wake on shutdown without another
write. Python compares each task's trace and its peer's reply with Lean.

| First task to finish | Only retry | Peer a | Peer b |
| --- | --- | --- | --- |
| a | `cdef`, four bytes | `ok` | `cancelled 3` |
| b | `def`, three bytes | `cancelled 2` | `ok` |

Python checks that the dispatcher releases each task once, before the
next wake or exit. The probe checks that the dispatcher closed the
stream and cleared the mapping pointer. Available admission slots plus
live tasks must equal the initial capacity. Both peers must see EOF
and the process must exit successfully.

Moving each retry back one byte in generated C changes the offers to
`bcde` and `cde`. The lengths still match and both peers receive `ok`.
The comparison detects both wrong offers. A second change retries the
cancelled suffix and returns the original error. Both replies still
match the table. The trace exposes the extra `def` or `cdef` after
the shutdown wake.

## Evidence and limits

Run with Lean 4.36.0 and a C compiler.

```sh
cargo build --locked
cargo test --locked --test lean
python3 -Bu tests/lean.py
cargo test --locked --test packages task_output
```

Lean allows 64 steps to reach each park and 64 to finish each call.
It takes the counts and wakes as inputs. Lean checks each writer
separately. Only the native runs check switch order and cleanup.

The comparison trusts the exporter, the probe and the mapping of
tasks to peers. The [dispatcher](../../src/adr_0071_host_environments/network.c)
normally polls the same descriptor for both tasks. To see which entry
the test suppresses, follow `ready_binary` into `poll_output`.
These runs leave other schedules, eventual readiness and delivery
to stdout open.
