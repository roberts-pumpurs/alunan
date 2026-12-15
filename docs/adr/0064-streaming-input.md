# 0064. Read stdin into a borrowed byte array

Status: Accepted for the prototype

## Context

Can grep find `ark` when one read ends in `a` and the next starts
with `rk`? What stops a handler from returning a count larger than
the destination?

```sh
rg -n 'Input\.read|Stdin\.read|into\.len|i < n|pending|used|n == 0' examples/stream.alu
```

In [the streaming matcher](../../examples/stream.alu), `used` survives
the next read. Follow the writes to `pending` and the two calls to
`report`. A newline ends a line. A successful zero count ends the
stream and lets the matcher report a final unterminated line.
A read error exits through `?` before that last report.

## Decision

Call `main(pattern: Bytes) -> Result<Bool, ReadError | WriteError>`
once per stream. Alunan chooses when to read, splits the stream into
lines and remembers whether any matched. The Rust runner validates the
pattern and maps the result to the process exit status. The two-argument
[line matcher](../../examples/line.alu) still runs once per line.

Keep `Input` in Alunan. Its signature is the one in the
[full pilot](../../examples/grep.alu).

```alunan
effect Input {
    fn read(into: &mut [u8])
        -> Result<{ n: usize | n <= into.len() }, ReadError>;
}
```

The [checker](../../src/adr_0061_constraint_checking.rs) verifies the
bound at each return. It tracks the parameter by position, so a handler
can rename it. At a call, the checker uses the actual destination's
length. Together with `i < n`, the bound proves `chunk[i]` safe. It
does not prove that the handler wrote the bytes it claims to have read.

Follow `with StandardInput` to see which handler needs `Stdin`.
Only [the host](../../src/adr_0064_streaming_input/mod.rs) calls the Rust
reader. It retries interrupted reads and rejects counts beyond the
destination. The [tests](../../src/adr_0064_streaming_input/tests.rs)
also install a stateful Alunan handler that supplies one byte per call.

An [exclusive borrow](0012-ownership.md) lasts through the call.
A helper can pass the same array on to another call. Shared slices can
overlap. The prototype accepts slices of arrays as direct arguments
and rejects calls that could return those views. General return
dependencies still need [loan analysis](0060-loan-analysis.md).

Require [`Stall`](0045-termination.md) on the stream loop and its callers.
The prototype recognizes a loop whose first block propagates a fallible
read with `?`. The service can keep returning bytes. Each scan of a
single chunk still needs a bounded counter that advances on every pass.

## Capacity and failure

The example uses an 8192-byte read buffer and copies each line into
a fixed 1 MiB array. The newline takes no space in that array. The
first extra data byte returns `ReadError.LineTooLong`, even on a line
that would never match. Earlier output stays visible. A failed write
stops the search before the next read.

This costs a copy even for a line contained in one chunk. The full
pilot borrows complete lines directly and grows split lines through
an [explicit allocator](0004-allocation.md). That work remains open.
