# 0081. Restrict what can happen during a call

Status: Proposed

Scope: [Language guarantees](README.md#language-guarantees)

## Context

Can a cache call a visitor while it holds a lock if the visitor logs
through a handler that waits for the same lock?

```sh
rg -n 'NoRaise|fn (send|forward|write)' tests/programs/callback-bound.alu
rg -n 'Suspend|with Writer|helper' tests/programs/hidden-suspension.alu
rg -n 'whileLocked|tryRecord|WaitingLog' docs/adr/0081-*.md
```

Follow the callback through the forwarder to the selected handler.
Then inspect the contract of the operation that acquires the lock.
The [bounded callback](../../tests/programs/callback-bound.alu) can
write to stdout even though it satisfies [NoRaise](0050-explicit-propagation.md).
The [suspension check](../../src/adr_0005_suspension.rs) follows a
declared `Suspend`. Neither check excludes a synchronous wait.

## Decision

Let a function type forbid behaviors throughout an invocation. Use
`forbids` as provisional syntax. A restriction applies to work done
before the call exits, including locally handled requests and cleanup.
A [needs clause](0007-explicit-effects.md) describes the effects the
caller must supply. Keep both visible in the signature.

Start with one new restriction, `Wait`, and allow existing language
effects in the same list. `Wait` identifies an operation that can hold
the executing thread until a condition changes. It has no operation,
handler or grant of its own. An ordinary function with no restriction
makes no promise about waiting.

### A visitor under a lock

```text
fn whileLocked<E: NoRaise>(
    entry: &mut Entry,
    visit: fn(&mut Entry) -> Result<Unit, Busy> needs E
        forbids Wait, Suspend, Stall
) -> Result<Unit, Busy> needs E {
    visit(entry)
}

fn tryRecord(entry: &mut Entry) -> Result<Unit, Busy>
    forbids Wait, Suspend, Stall {
    entry.tryMark()
}
```

Assume the cache already holds the lock and lends the entry for
[one invocation](0080-callback-lifetimes.md). Here `tryMark` checks
a local slot once. It records the mark or returns `Err(Busy)` without
waiting for space. Its declaration must promise the same restrictions.
The cache owner still has to release the lock on either result.

The restriction binds the callback. A larger wrapper can wait to
acquire a lock before entering the restricted part. Put the clause on
the wrapper too if its callers need the same guarantee for the whole
call. The closing parenthesis in the example separates the two types.

### Three independent checks

| Restriction | What it rules out | What it still permits by itself |
| --- | --- | --- |
| `Wait` | Blocking on a lock, I/O readiness, another task or a timer, including a timed wait | An unbounded loop of immediate attempts |
| [`Suspend`](0005-suspension.md) | Yielding the current task through a suspension point | Blocking the executing thread |
| [`Stall`](0045-termination.md) | Computation without a termination proof under the service return assumptions | One call that waits indefinitely for input |

Use all three for a nonblocking callback that must finish its own work.
A finite number of immediate probes followed by `Busy` qualifies.
Retrying until another task releases the lock requires `Stall` unless
the checker can prove a finite bound. Calling a timed lock operation
once violates `Wait` even if its timeout is short. A zero timeout
qualifies only under a contract that excludes waiting on every path.

The guarantee concerns program behavior under admitted operation
contracts. It supplies no elapsed time bound, fairness, immunity to
preemption or bound on ordinary instruction latency. A long finite
calculation can qualify. A deliberate delay until a clock reaches a
deadline still waits. A computation that must return normally also
needs restrictions on exits.

### Checking declarations and calls

* Check each restricted body against its written promises. Include
  conditions, argument evaluation inside the body, helper calls,
  callbacks, method implementations, installed handlers and cleanup on
  every exit. Check declared calls even on an unreached branch. Apply the same rules to private functions.
  A restriction on a callee starts after its caller evaluates the
  arguments. A surrounding restriction covers that evaluation too.
* Require a called function's contract to establish every active
  restriction. A stronger promise can satisfy a weaker requirement.
  Reject a missing promise even when a visible body happens to be safe.
  Check built-in operations directly. Arithmetic and local field access
  need no annotation. Never infer a public promise from inlining.
* Reject a concrete `needs` entry that the same signature forbids.
  A generic `needs E` on a restricted callback constrains each
  substitution for that callback. Reject a conflicting effect and
  require the callable's execution promises separately. Two callbacks
  sharing `E` can have different execution promises.
* A forwarder must preserve the required restrictions on its callback
  parameter. A [trait method](0079-trait-method-effects.md) states
  the restrictions available to generic callers. Check every
  implementation against them. A stronger implementation cannot rescue
  a generic body checked against a weaker trait declaration.
* Check loops and recursion using the existing termination rules.
  Reject a forbidden operation even if it is followed by an early
  return. Include [defer](0052-defer.md) and
  [error cleanup](0051-error-cleanup.md) when they run. Report the
  registration site and the exit that runs the cleanup.

A restricted function can call another restricted helper without
exposing its body to clients. The cost is repeating promises on helper
signatures. Removing a promise requires rechecking callers. Generate
no runtime operation filter, timeout, hidden retry or fallback thread.

### Handlers and exits

Suppose `record` handles a request locally with `WaitingLog`. Its
handler calls a lock operation that can wait. Installing the handler
can remove the service name from `needs`. The execution restriction
still reaches the selected handler method. Reject the restricted body
even if the underlying call needs no host grant.

```text
record cannot promise forbids Wait
  whileLocked requires its visitor to forbid Wait
  record handles Log.record with WaitingLog
  WaitingLog.record calls lock.acquire
  lock.acquire permits waiting
```

For a request handled inside the restricted body, check the installed
method against the restriction. For an open request that can reach an
outer handler, require the service operation's declaration to promise
the restriction. Check that promise on every handler installation.
An unrestricted service cannot cross this boundary merely because the
current executable selects a fast handler. The same rule applies when
a handler delegates to another service.

`E: NoRaise` continues to exclude escaping `Panic` and `Raise<T>`
from the callback's effect set. It permits a locally caught panic.
In contrast, `forbids Panic` rejects the panic where it occurs even
if the function catches it. Use `forbids Alloc` to exclude allocation
through any allocator identity. Use `forbids Abort` to exclude process
termination. None of these restrictions creates a recovery path.

### Provider evidence

For each [admitted operation](0074-trusted-declarations.md), record
which restrictions it guarantees and under which resource state.
Check internal locks, retries, allocation, failure and cleanup paths.
A missing guarantee disqualifies the operation in a restricted context.
A name such as `tryRead`, a readiness observation or a possible
`WouldBlock` result cannot prove it.

For example, the [host transfer contract](../host/contracts.md)
allows a blocking read. A separate immediate operation can use the
same read grant if it requires no additional authority. If its behavior
depends on a mode bit, establish the mode at acquisition and maintain
it against aliases for the loan. Reject the promise if another handle
can change the mode while the operation runs.

### Interrupts as a library application

The [interrupt interface](0078-interrupts-and-concurrency.md) can
require its handler and masked callback to declare
`forbids Wait, Suspend, Stall, Alloc, Panic, Abort`. Use `NoRaise`
where an open callback effect set must exclude escaping raises.
Check the entry and exit operations against the provider contract.
The provider still has to establish interrupt-safe access, exclusion
and teardown. Target tools must check stack demand. None of these
facts follows from a function's name or from the absence of waiting.

## Checks for the prototype

Apply the same rules in `alunan check`, build and run. The existing
[callback](../../tests/programs/callback-bound.alu) and
[handler](../../tests/programs/hidden-suspension.alu) examples exercise
the earlier rules. The following cases require the proposed extension.

1. Accept `tryRecord` on success and on a full slot. Replace the probe
   with a timed wait and reject it even with an empty effect set.
2. Forward a restricted callback through two helpers. Remove the
   middle promise and report the forwarding site. Repeat with a
   trait method whose implementation has a stronger promise.
3. Accept a locally installed handler that updates a counter. Replace
   it with `WaitingLog` and trace the rejection to acquisition. Reject
   an unrestricted outer handler for a restricted service operation.
4. Put a blocking release only on the error path. Diagnose it at
   cleanup. Catch a panic locally and accept `NoRaise` alone. Add
   `forbids Panic` and reject the same body.
5. Check an unbounded retry of an immediate probe, a single suspending
   request and a single synchronous wait. Diagnose `Stall`, `Suspend`
   and `Wait` respectively. Accept three immediate probes and a return.
6. Replace a provider with one that can wait internally. Reject the
   affected restricted call on a warm build as on a clean build.
   Keep the same grant and accept an unrestricted caller.

## Checking effect arguments

Can a helper declare `needs E forbids Stdout` and accept a callback
that needs Stdout if the helper never calls it? Search for
`callback_substitutions` in the [package tests](../../tests/packages.rs).
The helper still declares the callback's effects in its own signature.
Substituting Stdout would contradict that signature. The checker
rejects the call and identifies the argument that supplies Stdout.

When forwarding an unknown callback, either the forwarding function
or the callback must exclude the conflicting effect. An effect-free
callback supplies no effects. `NoRaise` excludes escaping Panic and
Raise. Wait cannot appear in an effect argument. These facts apply
only to substitution. Invoking a callback under a restriction still
requires the callback's execution promise. For example, `NoRaise`
alone permits a locally caught panic.

## Event loops and generic file opens

Can a callback run forever even when each request finishes? Search for
`event_loops` in the [checker](../../src/adr_0081_execution_restrictions.rs).
A [Never](0046-never.md) function may repeat a service request
without declaring Stall. An explicit `forbids Stall` excludes this
loop. Receiving another event proves progress to the next iteration.
It gives no bound on the number of events. A bounded loop followed by
`abort()` can promise `forbids Stall` when it declares Abort.

Does a generic directory open wait? Search for `PathCheck::Raw` in
[lowering](../../src/adr_0036_compiler_architecture/lower/append.rs).
The directory policy supplies the path pattern at specialization.
The operation already identifies a read or append open. Check its
wait restriction and target binding even if no caller selects a
policy. Only a reachable call requires a grant at launch.

Run `cargo test --locked --test packages -- restrictions_distinguish generic_directory_opens`
to check both rules through check, build and run.

## Deferred releases in the prototype

Which exit can block in a function whose main work never waits?
Run `rg -n 'restricted_cleanup|errdefer release|validate\(valid\)' tests/packages.rs`.
In the [example](../../tests/packages.rs), the success path returns
the buffer to the caller. A failed `validate(valid)?` instead calls
the registered release. The reader has to follow both the question
mark and the release declaration to see the possible wait.

The [compiler](../../src/adr_0036_compiler_architecture/lower/buffers.rs)
records the exit for each deferred release it emits in a restricted
body. A single registration can run on several exits. The
[diagnostic](../../src/adr_0081_execution_restrictions.rs) shows
the registration and the exit that caused the rejection. A direct
allocator release can wait. A named release needs a matching promise.
If the only exit returns the owner successfully, `errdefer` never
runs and adds no call to check. The compiler drops the exit locations
before execution.
