# 0035. Define policies in libraries

Status: Accepted

## Context

Can application code declare a policy that accepts every name and
use it to write into the audit directory? Search for
`implements PathPolicy` to find the rules, then `AppendDir<Audit`
to find the capabilities. Follow a generic helper's directory argument
to see which rule it requires. A new policy cannot change the type of the
directory the host supplied.

[Checked paths](0033-checked-paths.md) settle the behavior. The
remaining question is how much of it belongs in the language.

## Decision

Use the same language features for standard and application libraries.
Libraries define domain rules such as which paths or message topics
match. The compiler checks general rules for types, refinements,
ownership and effects. The host supplies access to external resources.

Start with ordinary declarations. Add specialized syntax only when a
concrete example shows that it improves readability or diagnostics.
For example, compare the code a reader must follow to change only
the audit rule. A shorter declaration alone tells us little about
the work of reviewing that change.

### When a name needs its own type

Can a caller pass an order ID to a function expecting a user ID?
Search for the parameter type, then find its declaration.

```text
type PositiveId = { n: u64 | n > 0 }

struct UserId { value: PositiveId }
struct OrderId { value: PositiveId }

type CustomerId = UserId
```

- `struct` creates a type with its own identity. The same fields in
  `OrderId` and `UserId` do not make them interchangeable.
- `type CustomerId = UserId` gives the existing type another name.
- The [refinement](0034-general-refinements.md) restricts the field
  value. Both kinds of ID reject zero.

Use `UserId { value: 42 }` to construct a user ID. Searching for
`UserId {` finds the declaration and construction sites using that
spelling. A one-field struct costs a field name at construction
and access. It follows the existing [move and copy rules](0013-moves-and-copies.md).
Keep this form for now. A `distinct` shorthand could save a few
characters, but it would give a reader another spelling to search for.

### Apply the same rule to policies

Give each policy its own declared type. The library defines a
[trait](0006-traits-and-effects.md) for the data its matcher needs.
The examples use a provisional associated constant, a value that the
compiler can read from a type without constructing an instance.
The decision leaves the spelling of this configuration open.

```text
trait PathPolicy {
    const pattern: Bytes
}

struct Logs implements PathPolicy {
    const pattern: Bytes = b"*/*.log"
}

struct Audit implements PathPolicy {
    const pattern: Bytes = b"*/*.log"
}

type AppLogs = Logs
```

The declarations give `Logs` and `Audit` separate identities. This
is called nominal typing. `AppLogs` still means `Logs`. A generic
helper that accepts `AppendDir<Logs, G>` also accepts
`AppendDir<AppLogs, G>`. It rejects `AppendDir<Audit, G>`.

Keep the [Unix matching rules](0029-scoped-io.md) in the file
library. It can check the pattern syntax once when the policy is
known. The example uses `Bytes` for `&[u8]`.

```text
fn pathMatches<S: PathPolicy>(raw: Bytes) -> Bool {
    matchGlob(S.pattern, raw)
}

type ScopedPath<S: PathPolicy> = { p: Bytes | pathMatches<S>(p) }

fn openChecked<S: PathPolicy, G>(
    dir: &AppendDir<S, G>,
    name: ScopedPath<S>
) -> Result<AppendFile<S, G>, OpenError> needs FsOpenAppend<S, G> {
    dir.openChecked(name)
}
```

Given a directory `logs: &AppendDir<Logs, G>`, check the name once
and use [automatic narrowing](0034-general-refinements.md).

```text
if !pathMatches<Logs>(raw) {
    return Err(PathError.InvalidName)
}
let file = openChecked(logs, raw)?
```

The caller still owns `file` and must close or transfer it.
A search for `pathMatches` finds generic and concrete guards. Finding
the actual pattern takes one more lookup at the policy type.
A dedicated `scope` keyword would give readers one search term
across libraries. With traits, search for `implements PathPolicy`
or `implements TopicPolicy` to find each family of policies.

The library supplies the matcher. Authors choose a pattern. This
keeps the meaning of slash, NUL and leading dots consistent even
when several teams define policies. A library for another domain
can choose different data and a different matcher.

## A library for message topics

Suppose a handler publishes grep matches to byte strings such as
`app/hits`. It accepts a topic when the bytes start with the
configured prefix.

```text
trait TopicPolicy {
    const prefix: Bytes
}

struct Metrics implements TopicPolicy {
    const prefix: Bytes = b"app/"
}

fn topicMatches<S: TopicPolicy>(raw: Bytes) -> Bool {
    raw.startsWith(S.prefix)
}

type Topic<S: TopicPolicy> = { p: Bytes | topicMatches<S>(p) }

effect Publish<S: TopicPolicy> {
    fn send(out: &Publisher<S>, topic: Topic<S>, data: Bytes)
        -> Result<Unit, SendError>
}

fn sendHit(out: &Publisher<Metrics>, raw: Bytes, line: Bytes)
    -> Result<Unit, TopicError | SendError> needs Publish<Metrics> {
    if !topicMatches<Metrics>(raw) {
        return Err(TopicError.InvalidName)
    }
    Ok(Publish<Metrics>.send(out, raw, line)?)
}
```

An application can implement `TopicPolicy` with an empty prefix.
That accepts any topic under the new policy. The application still
needs a publisher for that policy. Only the issuing module can
construct one. A handler that reaches the host must expose the
[effects it uses](0007-explicit-effects.md).

Here the publisher type distinguishes policies. Two publishers
with the same policy can reach different destinations. If an API
also requires one particular publisher, carry an independent
[grant parameter](0031-grant-identity.md) through the capability
and effect. Declaring a type never creates a fresh grant per call.

## What the compiler still has to do

The difficult case is a guard for `Logs` followed by an open under
`Audit`. Expanding both predicates to their bodies too early makes
both facts look like `matchGlob(b"*/*.log", raw)`. That loses a
distinction [ADR 0033](0033-checked-paths.md) requires.

1. During type checking, keep the resolved predicate, its type
   arguments and the unchanged input together. For dynamic input,
   use the named predicate's contract without expanding its body.
   For a literal, evaluate the predicate the declared type requires.
   Expand type aliases. Accept a guard for `AppLogs` where `Logs` is
   required. Reject `Audit` even if the implementations agree.
2. After checking both explicit guards, specialize their pure calls.
   Reuse the result when they call the same matcher with identical
   constant arguments on the same bytes. Invalidate reuse if a rule
   or the matcher changes. No runtime policy comparison is needed.
3. Keep the directory or publisher private to its issuer. Check
   the effect independently. A successful predicate cannot authorize
   an open or a publish.

This requires a general rule for preserving the identity of a
predicate applied to a type parameter. A plain alias for a structural
condition such as `{ p: Bytes | matchGlob(b"*/*.log", p) }` would
lose that identity. Test the rule against ordinary arithmetic
refinements too. We should still be able to infer that `n > 1`
implies `n > 0`.

Associated constants, the exact trait syntax and the rules for
specializing generic calls remain open. No part of the checker
needs a list of supported path or topic patterns. The host still
implements filesystem confinement and issues grants.

## Rust experiment

The [topic model](../research/policy_library.rs) uses a private
wrapper to stand in for Alunan's refined byte view. Rust 1.96.1 on
Apple silicon accepted a caller-defined policy and an alias for
`Logs`. It rejected an audit publisher given a log topic with E0308
and an attempt to construct a publisher from outside the library
with E0423.

The earlier [file model](../research/scoped_paths.rs) evaluated both
explicit checks on success. In this experiment, `both` explicitly
compares the two prefix constants at compile time. The optimized
`same_rule` calls the matcher once. `changed_rule` calls it again if
the first prefix matches. This tests one possible implementation.
Rust did not infer the reuse. The model does not check Alunan effects.

```sh
out=$(mktemp -d)
src=docs/research/policy_library.rs
rustc --edition=2024 --test "$src" -o "$out/check"
"$out/check"
rustc --edition=2024 -O --crate-type=lib --emit=link,asm --out-dir "$out" "$src"
rustdoc --edition=2024 --test "$src" --extern policy_library="$out/libpolicy_library.rlib"
rg -M 170 'same_rule|changed_rule|has_prefix' "$out/policy_library.s"
```

## Checks for the prototype

1. Accept a `CustomerId` where a `UserId` is required. Reject an
   `OrderId` at that call and zero at either ID's construction.
2. Change only the audit pattern. Find the affected guards and
   grants using source search. Verify that cached and clean builds
   agree about which calls share a check.
3. Define the topic library outside the standard library. Check it
   without adding a compiler rule for topics. Reject a caller that
   has the right topic but lacks the required publisher or effect.

## Checked field values

Run `cargo test --locked library_policies`. The [ID program](../../tests/programs/positive-id.alu)
uses `usize` to accept the argument count. The
[fixed-width example](../../tests/programs/fixed-width.alu) uses the
`u64` declaration above and checks the largest possible ID.
The guard before `CustomerId { value: n }` proves that the ID is positive.
The function `index` can subtract one without repeating the guard.
Both [zero constructors](../../tests/programs/zero-id.alu) fail at the
initializer. The diagnostic points to the field and the alias definition.

In the [byte example](../../tests/programs/refined-word.alu), `valid(raw)`
checks the exact view stored in `Pattern`. A later call can pass
`pattern.word` to a function that requires `Valid`. The compiler also
checks a length bound on `Header.line` and uses it to prove that the
method can read byte zero. Both execution paths store only the field.

Changing `n > 0` to `n >= 0` breaks the subtraction. Changing it to
`n > 1` breaks construction. The incremental test compares the full
diagnostic against a fresh check for each edit.

Run `cargo test --locked record_fields`. The [Match constructor](../../tests/programs/record-fields.alu)
evaluates `label()` before `mark(7)` even though the struct declares
`marked` before `prefix`. A [guard on one field](../../tests/programs/record-wrong-guard.alu)
cannot justify indexing another. When a local struct holds two views,
the checker tracks each loan through moves, copies and branch joins.
A function returning a struct `from { x, y }` can still keep both loans
live when its caller reads just one view. The signature gives no
field-by-field mapping from the returned views to those inputs.

## Associated byte constants

Search for `implements TopicPolicy` in [the topic program](../../tests/programs/policy-constants.alu).
Both declarations set `prefix` to `b"app/"`. `App` names `Metrics`,
so `Publish<App>` uses the metrics handler. `Publish<Audit>` needs its
own handler even with the same prefix. [The wrong call](../../tests/programs/policy-wrong.alu)
fails at `log(topic)`.

The first implementation accepts traits containing byte constants.
Each implementing struct supplies one byte literal per member.
The compiler resolves `App.prefix` to those bytes. It creates no
policy instance and uses the ordinary literal checks for lengths
and refinements. The program defines `startsWith` in Alunan.

Run `cargo test --locked policy_constants`. With equal prefixes the
native test counts one call to `startsWith` per input. After changing
only the audit prefix to `b"audit/"`, the test counts a second call
when the first check passes. The two handlers retain their own labels
in both builds. These local handlers demonstrate effect identity.
See [host-issued capabilities](#host-issued-capabilities) for external publishers.

## Generic matchers

Search for `send<` in [the generic program](../../tests/programs/policy-generic.alu).
Follow `topicMatches<T>` to `S.prefix`, then check the matching
`implements TopicPolicy` declaration. The compiler checks the body
once with an unknown prefix. Even an unused helper must prove that
the prefix has a byte before reading byte zero. A length guard on
`S.prefix` covers later reads of that constant.

These topic calls name their policies. A helper taking
[`dir: &AppendDir<S, G>`](../../tests/programs/checked-open.alu) can
instead infer `S: PathPolicy` from the directory. An explicit type
argument must agree with it. The compiler emits one copy of the
helper per policy type used. `send<App>` and `send<Metrics>` share
a copy. The call carries no policy argument at runtime. A type that
[implements a different trait](../../tests/programs/policy-generic-wrong.alu)
fails even if it supplies the same member.

Run `cargo test --locked policy_generic`. The [guarded read](../../tests/programs/policy-generic-raise.alu)
returns the first byte for `Metrics` and raises `BoundsError` for the
empty prefix. The tests compare the interpreter with sanitized native
code and compare cached checks with clean checks after a type edit.

## Refined operations

[The publisher](../../tests/programs/policy-operation.alu) declares
`effect Publish<S: TopicPolicy>`. Search for `Topic<S>` to see the
contract on both the input and the returned view. The `Log` handler
uses `App` and `Metrics`, two names for one policy. [A handler using
another policy](../../tests/programs/policy-operation-wrong.alu)
fails at its method declaration.

Run `cargo test --locked policy_operation`. The native test counts
zero runtime checks for the literal `b"metrics"`. With an argument,
`relay` checks the prefix once. Passing the returned view to the
second request reuses the result. The tests also reject an invalid
policy on an unused effect alias. This program writes to standard
output. The following program sends the request to a host callback.

## Host-issued capabilities

Which destination receives `app/count`? In
[host-capability.alu](../../tests/programs/host-capability.alu),
search for `Publish<App>.send`. Follow `b` to `second` in `main`
and then to the second callback in the [host](../../tests/capability_host.c).
Both destinations implement the same policy. The host chooses each
destination independently.

```text
type Publisher<S: TopicPolicy> = Capability<Publish<S>>;

effect Publish<S: TopicPolicy> {
    fn send(out: &Publisher<S>, topic: Topic<S>, data: Bytes)
        -> Result<Unit, SendError>;
}
```

The alias names the effect that can use the capability. The library
chooses the effect name, operation, predicate and refusal error. The
host interface supports one operation with three inputs, a shared
capability, a byte key refined under the same policy, and a byte
payload. The operation returns `Unit` or a single fieldless error
variant. An ordinary Alunan handler can implement other signatures.

A helper can infer the policy from its capability argument. An
explicit argument must agree. The checker rejects a [different
policy](../../tests/programs/host-capability-wrong.alu) even when
both prefixes match. A valid key still requires the capability
and the declared effect or a local handler. An Alunan constructor
cannot issue a capability.

The interpreter takes callbacks in `Grants.requests` in parameter
order. Embedded C takes a context and callback per capability.
The host must review the library contract before supplying a
destination, consume the borrowed bytes during the call and report
failure with a nonzero return. Standalone commands supply no
destination. The example returns 1 for an invalid key and 2 for
a refused call. The interface has no network transport or way
to store a borrowed capability after the command returns.

Run `cargo test --locked host_capability`. The tests cover separate
destinations, refusal at either request, a replacement handler,
a changed prefix and an attempted construction. The native test
counts one predicate call for the dynamic key. The literal needs none.
