# 0240. Trace suspension in writeAllWhenReady

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

A connection writes two bytes of `abcdef`, waits, then writes one more.
What does it offer next? How many bytes can it confirm if shutdown
cancels the next wait?

```sh
rg -n 'send|writeAllWhenReady' verification/write-ready.alu
rg -n 'WhenReady|writeAllWith|Output.write|at |Uncertain' src/library/writeAll.alu
rg -n 'write_when_ready|socket_ready|park\(|switch_task' src/adr_0071_host_environments
target/debug/alunan dump-lean --machine --item send verification/write-ready.alu
```

Follow [send](../../verification/write-ready.alu) through the imported
[writeAllWhenReady](../../src/library/writeAll.alu). It installs
`WhenReady` for the same loop that [writeAll](0234-partial-writes.md)
uses. The loop advances `at` on a positive reply. To find the retry,
follow `Stdout.writeWhenReady` into the [native provider](../../src/adr_0071_host_environments/native.c).
The loop receives no reply while the provider waits.

## Decision

Keep the pending write at its instruction in the
[Lean machine](../../verification/Alunan.lean). On `WouldBlock`,
`writeWhenReady` records `parkWrite` with the offered bytes and marks the
destination slot as waiting. Only a wake can resume that instruction.
Readiness clears the marker and retries the same slice. Cancellation
completes the instruction with `WriteError.Cancelled`. The handler
returns only when the instruction completes. A synchronous write can
still return `WouldBlock` directly.

[ReadyChecks](../../verification/ReadyChecks.lean) checks the full event
sequence and result within 128 steps. The first request offers `abcdef`
and confirms two bytes. The second offers `cdef`, parks, resumes and
offers `cdef` again. It confirms one byte. The third offers `def` and parks.

| Second wake | Next offer | Result |
| --- | --- | --- |
| Ready | `def`, three bytes accepted | `Ok(())` |
| Ready | `def`, broken pipe | `Uncertain(3, BrokenPipe)` |
| Cancelled | None | `Uncertain(3, Cancelled)` |

## Evidence and limits

Run with Lean 4.36.0 and a C compiler.

```sh
cargo build --locked
cargo test --locked --test lean
python3 -Bu tests/lean.py
cargo test --locked --test packages task_output
```

Lean takes the raw write answers and wakes as inputs. It checks which
bytes the loop offers, when the handler replies and which count survives
failure. A count in place of a wake leaves the machine stuck.
The exporter and the mapping of `EAGAIN` to a parked task remain trusted.

[The comparison](../../tests/lean.py) runs the same caller in a native
connection task. A [scripted syscall](../../verification/write-ready.c)
supplies short counts, `EAGAIN` and `EPIPE`. The probe observes the
[dispatcher](../../src/adr_0071_host_environments/network.c) regain control
with stdout registered for `POLLOUT`. It observes the task return from
`switch_task` after a real poll on a writable pipe or a `SIGTERM` during
the second wait. The peer receives the caller's result. The interpreter
has no native task scheduler.

Skipping `socket_ready` in generated C preserves every offer and the
successful return but loses both waits. The comparison detects the
missing switches. Lean rejects three source changes that replay a
prefix, reset the confirmed count or use synchronous output.

These traces cover one connection and two waits. They leave eventual
readiness and delivery of the failed request open. The separate
[task output test](0171-task-output.md) exercises full pipes and other peers.
