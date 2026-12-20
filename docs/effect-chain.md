# Trace an effect from a call to the host

```alunan
effect Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError>;
}
```

Which handler receives `Output.line`? Run [line.alu](../examples/line.alu) from the repository root.

```sh
printf 'oak\nbark\n' | alunan run examples/line.alu -- ark
```

Only `bark` prints. Now trace that line.

## Start with the smallest function

```alunan
fn matches(line: Bytes, pattern: Bytes) -> Bool {
    if pattern.len() > line.len() {
        return false;
    }
    // The scan follows.
```

`matches` has no `needs` clause. It can compare bytes. Add a direct write and the compiler rejects the missing effect.

## Request an operation

```alunan
fn report(line: Bytes, pattern: Bytes) -> Result<Bool, WriteError> needs Output {
    if !matches(line, pattern) {
        return Ok(false);
    }

    Output.line(line)?;
    Ok(true)
}
```

`oak` takes the early return. `bark` requests a write. Both paths share the signature. The `?` propagates a failed write.

## Choose a handler

```alunan
handler Terminal implements Output {
    fn line(bytes: Bytes) -> Result<Unit, WriteError> needs Stdout {
        Stdout.line(bytes)
    }
}

fn visit(pattern: Bytes, line: Bytes) -> Result<Bool, WriteError> needs Stdout {
    handle report(line, pattern) with Terminal
}
```

`Terminal` supplies `Output` and asks for `Stdout`. Remove `needs Stdout` from `visit` in a scratch copy. The checker reports `Terminal.line requires Stdout`.

Keep the shorter signature and switch to the file's second handler.

```alunan
fn visit(pattern: Bytes, line: Bytes) -> Result<Bool, WriteError> {
    handle report(line, pattern) with BrokenPipe
}
```

Rerun the same input. `BrokenPipe` returns an error without writing. The program prints `write failed` to stderr and exits with status 2.

## Follow the remaining requests

```sh
alunan explain --host examples/line.alu
```

On the original file, look for these paths.

```text
request main -> visit -> report -> Output.line at examples/line.alu:29
request main -> visit -> Terminal.line -> Stdout.line at examples/line.alu:10
```

## Allocation is an effect

```alunan
fn main<A>(argv: &[Bytes], alloc: &mut Allocator<A>) -> Int
    needs Stdin, Stdout, Stderr, Stall, Alloc<A>, Free<A> {
```

[visitLines](../src/library/visitLines.alu) buffers a line that spans reads. Growing the buffer needs `Alloc<A>`. Releasing it needs `Free<A>`. The allocator argument selects the allocator. The signature declares what the function can do with it.

```alunan
let mut pending: Buffer<A> = Buffer.empty();
defer Buffer.free(move pending, alloc);
```

Remove `Alloc<A>` from `main` and run `alunan check` on your copy. Even for a four-byte line, the checker must account for the growth path.

```text
error: visitLines requires Alloc<A>
```

## Choose the check

| Question | Check |
| --- | --- |
| Which effect is missing? | `alunan check` |
| Can a call allocate or wait? | [Declare what it forbids](rust.md#put-a-limit-on-the-call). |
| Who supplies the operation? | `alunan explain --host` |
| Can the process access this directory? | [Try a directory grant](system-effects.md#run-the-same-binary-twice). |
| Does the original write error reach the caller? | [Check the Lean proof](lean.md). |
