# 0035. Define policies in libraries

Status: Proposed

## Context

Can application code declare a policy that accepts every name and
use it to write into the audit directory? Search for
`implements PathPolicy` to find the rules, then `AppendDir<Audit`
to find the capabilities. Follow a generic helper's directory argument
to see which rule it requires. A new policy cannot change the type of the
directory the host supplied.

[Checked paths](0033-checked-paths.md) settle the behavior. This
proposal tests whether we need a dedicated `scope` declaration to
express it. The examples below try library syntax in place of
`scope Logs = paths("*/*.log")`. The two spellings are alternatives.

## Proposal

Give each policy its own declared type. Let the library define a
[trait](0006-traits-and-effects.md) for the data its matcher needs.
Try an associated constant, a value the compiler can read from a
type without constructing an instance.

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

`Logs` and `Audit` are distinct because they are separate struct
declarations. This is called nominal typing. `AppLogs` is an alias.
A function expecting `Logs` accepts `AppLogs`. Writing two aliases
for the same generic type and pattern would give us only one policy.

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
Searching for `scope` alone would have found every policy across
libraries. The trait approach gives each library its own search term.

The library supplies the matcher. Authors choose a pattern. This
keeps the meaning of slash, NUL and leading dots consistent even
when several teams define policies. A library for another domain
can choose different data and a different matcher.

## Try a library for message topics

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

## Decision to make

Try the library form first. Compare it with the one-line `scope`
declaration by asking a reader to find all application policies,
change only the audit rule and trace a generic call to its grant.
If we keep a shorthand, it should expand to the same ordinary types
and traits. A library author should be able to express the same
contract for a new domain without changing the compiler.
