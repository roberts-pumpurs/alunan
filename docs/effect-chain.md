# Trace an effect from a call to the host

Which function can write a line? Open [line.alu](../examples/line.alu). The matcher compares bytes, the reporter requests output, and a handler decides what that request does.

## Start with the smallest function

`matches(line: Bytes, pattern: Bytes) -> Bool` has no `needs` clause. It can read its arguments. It cannot call a service such as `Stdout.line` directly. An import alone would only make the name available.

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

The signature covers every path, including the write that runs only for a match. The `?` propagates a failed write. Handling that error locally would still leave the request for `Output`.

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

The handler supplies `Output` locally. Its own request for `Stdout` passes up to `visit`. Remove `needs Stdout` from `visit` in a scratch copy and check it. The compiler points to `Terminal` and reports `Terminal.line requires Stdout`.

Replace `Terminal` in the handle expression with `BrokenPipe`, the other handler defined in the file. It returns a write error without asking the host for output. Now `visit` can omit `Stdout`. This lets a test exercise the error path without a terminal.

## Follow the remaining requests

Run these commands at the repository root on the original file.

```sh
alunan check examples/line.alu
alunan explain --host examples/line.alu
```

Two lines from the report show the request and its implementation.

```text
request main -> visit -> report -> Output.line at examples/line.alu:29
request main -> visit -> Terminal.line -> Stdout.line at examples/line.alu:10
```

The entry point combines these requirements with the work of reading input, managing the buffer and reporting errors. It declares `needs Stdin, Stdout, Stderr, Stall, Alloc<A>, Free<A>`. The host supplies inherited stdout. An operation on a managed directory can require a separate launch grant.

## Choose the check

| Question | Where to look |
| --- | --- |
| Can a callee request a service my function omits? | Run `alunan check`. Supply a handler or declare the service. |
| Can I exclude allocation or waiting? | Put a [forbids clause](rust.md#put-a-limit-on-the-call) on the function and check its calls. |
| Which host operation is reachable? | Read the request paths and bindings in `alunan explain --host`. |
| Does this process have access to the actual directory? | Check the [launch grants](reference/effects.md#host-bindings). A declaration cannot grant access. |
| Will the caller get the original write error? | Follow the [Lean proof](lean.md) of the result and request trace. |
