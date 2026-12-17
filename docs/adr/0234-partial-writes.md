# 0234. Trace partial writes in writeAll

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

If stdout accepts two bytes of `abcd` and the next call fails, did
`writeAll` offer `cd` or repeat `ab`? Both paths can report two confirmed
bytes.

```sh
rg -n 'send|writeAll' verification/write.alu
rg -n 'Direct|writeAllWith|Output.write|at |Uncertain|WriteZero' src/library/writeAll.alu
rg -n 'write_prefix|standard_write|IO_BINDING' src/adr_0039_native_backend/runtime.c src/adr_0071_host_environments/native.c
target/debug/alunan dump-lean --machine --item send verification/write.alu
```

Follow [send](../../verification/write.alu) into the imported
[writeAll](../../src/library/writeAll.alu). It installs `Direct` for
`Output.write`. The loop advances `at` only after a positive count.
`Uncertain` preserves the earlier count and the cause. The count says
nothing about how much of the failed request reached the destination.

## Decision

Export the checked loop, its installed handler and the call to
`Stdout.write`. The [Lean machine](../../verification/Alunan.lean)
records each `Output.write` request, the bytes and raw answer at
`writePrefix`, and the handler reply. The handler's `writeCount` contract
checks the count against that request's slice. The host converts an
oversized answer to `WriteError.BindingError` before the handler returns.
A reader must follow both the host event and the reply to see that
conversion. A line write still reports only success or failure.

[WriteChecks](../../verification/WriteChecks.lean) checks the full trace
and return within 96 steps. The first request offers `abcd` and confirms
two bytes. The second offers `cd`. No case makes a third request.

| Second answer | Result |
| --- | --- |
| Broken pipe | `Uncertain(2, BrokenPipe)` |
| Zero | `WriteZero(2)` |
| Two | `Ok(())`, four bytes confirmed across the two replies |
| Three | `Uncertain(2, BindingError)` |

## Check and limits

Run these commands with Lean 4.36.0 and a C compiler.

```sh
cargo build --locked
cargo test --locked --test lean
python3 -Bu tests/lean.py
```

[The comparison](../../tests/lean.py) replaces the generated C call to
`write` with a [scripted syscall](../../verification/write.c). The native
count check still runs. The interpreter cannot call native `Stdout.write`.
It runs the same private loop with a [handler](../../verification/write-handler.alu.in)
that checks each offer and returns the checked reply. For the oversized
case it supplies `BindingError` directly. Only Lean and C receive the count of three.

The script includes the library source verbatim to reach the private loop.
It checks that exporting `send` with that source gives the same graph as
the import. It then changes the slice to `data[0..data.len() - at]`.
The changed program passes the source checker. Each result stays the same,
but the second request repeats `ab` in all four cases. Lean rejects the
original trace claims. All three engines confirm the replay.

These cases cover one short write through `Direct`. They do not establish
delivery, behavior after reusing an invalid binding, or the behavior of
`writeAllWhenReady`.
