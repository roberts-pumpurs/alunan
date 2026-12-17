# 0250. Check two suspended writers at different offsets

Accepted for [suspended writes](0240-write-all-when-ready.md).

## Question

Two connections call `send` with `abcdef`. The first confirms two bytes
and the second confirms three. Both park. If the second wakes first,
which bytes does each offer? What does each peer learn if shutdown
cancels both writes?

```sh
rg -n 'connection|send\(|Cancelled' verification/write-ready.alu
rg -n 'writeAllWhenReady|WhenReady|Output.write|at |Uncertain' src/library/writeAll.alu
rg -n 'write_when_ready|socket_ready|park\(|switch_task|waiting\[i\]' src/adr_0071_host_environments
rg -n 'untilPark|pairAgrees|pairTrace' verification/ReadyChecks.lean
rg -n 'poll_output|writer_id|paired_native|paired_writes' verification/write-pair.c tests/lean.py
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
both continuations before supplying either wake. The kernel checks the
requests, offers, waits, wakes, replies and results for each machine.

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
park, the probe enables one task and waits for it to finish before
enabling the other. Python checks both orders. A third run raises
`SIGTERM` at the second park. Neither task may retry. Python compares
each task's trace and its peer's reply with Lean.

Moving each retry back one byte in generated C changes the offers to
`bcde` and `cde`. The lengths still match and both peers receive `ok`.
The comparison detects both wrong offers.

## Evidence and limits

Run with Lean 4.36.0 and a C compiler.

```sh
cargo build --locked
cargo test --locked --test lean
python3 -Bu tests/lean.py
cargo test --locked --test packages task_output
```

Lean allows 64 steps to reach each park and 64 to finish each call.
It takes the counts and wakes as inputs. Its two per-writer traces
apply to either wake order. Python checks the native switch order.

The comparison trusts the exporter, the probe and the mapping of
tasks to peers. The [dispatcher](../../src/adr_0071_host_environments/network.c)
normally polls the same descriptor for both tasks. To see which entry
the test suppresses, follow `ready_binary` into `poll_output`.
These runs leave other schedules, eventual readiness and delivery
to stdout open.
