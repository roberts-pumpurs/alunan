# 0005. Show possible suspension in function signatures

Status: Accepted

## Context

Grep reads from a pipe. When the pipe is empty, a blocking reader can hold
the thread until bytes arrive. An asynchronous reader can suspend the search
and let another task run on that thread. The search loop looks the same in
both cases. A caller holding a lock needs to know which behavior is possible.

## Decision

Make possible suspension part of the function type. Use ordinary calls
without requiring `async` or `await`. Editors can highlight calls that may
suspend using the compiler's type information.

In this pseudocode, `Suspend` means the current task may yield to the
scheduler. The spelling is open.

```text
fn search() -> Result<Unit, SearchError> needs Input, Output, Suspend {
    let line = Input.readLine().mapErr(SearchError.Read)?
    if matches(line, "ark") {
        Output.line(line).mapErr(SearchError.Write)?
    }
    Ok(())
}
```

The editor can mark the read and write as possible suspension points.
The byte comparison cannot suspend. The read can return immediately if
the pipe already has data.

## What the compiler checks

A function whose type rules out suspension must keep that promise through
helpers, callbacks and installed handlers. If an asynchronous writer can
suspend, handling `Output` locally still leaves the possibility of suspension.
The checker must reject that writer where the caller requires a
non-suspending write. This guarantee still allows a blocking system call.

For the first checker, treat a declared `Suspend` as a possibility at every
call to that function. Even a caller that supplies a blocking reader must
allow suspension if the signature above stays fixed. To give that caller a
stronger guarantee, try carrying the reader's and writer's effects through
the signature, as in the [callback example](0001-typed-effects.md).

## Checks for the prototype

1. Change a helper to call a suspending reader. Reject the first caller
   that promises it cannot suspend. Show the call path to the read.
2. Pass a suspending callback through a helper. Check that the editor marks
   the helper call and the compiler enforces the same rule with no editor.
   See [the Vim integration](0284-suspension-sites.md#use-it).
3. Use a blocking reader with a signature that rules out suspension.
   Accept the call even when the pipe is empty.

## Open implementation questions

The first checker can test these rules with declared operations. A later
experiment can use a handler that saves the search and resumes it at most
once when bytes arrive. Before choosing that implementation, decide where
the saved state lives, who owns the buffer and how cancellation releases it.
