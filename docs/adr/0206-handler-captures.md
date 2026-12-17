# 0206. Carry handler state between reads

Accepted for [machine extraction](0100_formal_verification/0104-machines.md).

## Question

When the first read returns `ab` and the second returns `c\nd`, does
the scanner report `abc` once? Does it wait for EOF before reporting `d`?

```sh
rg -n 'cursor|Input.read|pending|Output.line|with Source' verification/split.alu
target/debug/alunan dump-lean --machine --item installed verification/split.alu
rg -n 'capture|readReplyFits|returning' verification/Alunan.lean
rg -n 'expected|allSplits|cancelledWrite' verification/Split*.lean
```

Follow `cursor` from the installation through `scan` to `Source.read`.
The same instruction requests each read. Compare the replies in order
and inspect the caller's slots after each reply. A request records the
destination before the write. It omits the handler's private state.

## Decision

Export [borrowed handler state](0063-stateful-handlers.md) as leading
`.capture` parameters. Resolve each provider to its installation and pass
the captured slots through every helper that receives that provider.
This adds parameters to the exported helper. A reviewer has to follow
their positions to find the original bindings. The graph records which
counter each installation borrows even when both counters have the same type.

Lean suspends the caller's counters and [byte ranges](0197-mutable-ranges.md).
It restores them on success and error. The [read bound](0202-read-count.md)
applies to the declared destination. Captured arrays do not contribute
to its length. Assumptions cannot supply mutable state.

## Check

Run `cargo build --locked`, `cargo test --locked --test lean` and
`python3 -Bu tests/lean.py`. The interpreter and native executable check
the collected bytes, terminal cursor and result. Lean compares the
machine's entire request and reply history with a whole-input split
on newline. The four interior cuts of `abc\nd` use two data reads.
The two endpoints use one. The final read returns zero or `Cancelled`.
Only zero flushes the suffix. At cut two, Lean also checks the byte
written by the cancelling handler.

The tests repeat the first byte of each chunk, skip the EOF flush,
rewind the cursor and issue a second write after the collector fills.
The last change preserves the return value. The extra request and
`Full` reply change the trace. A damaged six-byte count stops the
machine before it can reply to a five-byte request.

## Limits

The proof covers this five-byte input, fixed arrays and at most three
reads within 640 machine steps. It checks every line without filtering.
It does not cover arbitrary inputs, the growable buffer or allocation
failures in [stream.alu](../../examples/stream.alu). Host input, terminal
delivery and handler methods that require another provider remain outside
the export. Captures support mutable `usize` and mutable byte slices.
