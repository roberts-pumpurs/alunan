# 0033. Carry a checked filename through generic code

Status: Accepted

## Context

Can a name checked for application logs reach the audit log? Search
for `struct Logs` and `struct Audit`. In the [two-policy example](0030-generic-scopes.md)
both accept `*/*.log`. Search for `openChecked`, follow the directory
argument to its grant and the name to a literal or a successful
`pathMatches` guard. Searching only for `ScopedPath` misses callers
that use automatic narrowing.

A log writer may need to reopen a name after rotation. Its spelling
stays valid while the file behind it changes. The
[stdin pilot](../../examples/grep.alu) opens no paths. For a handler
that logs each match, normally open once and lend it the file.

## Decision

Use one policy type in three places. The predicate checks the
name, the directory supplies authority and the effect records the
operation. These examples use the [Unix rules](0029-scoped-io.md).
The [file library](0035-library-policies.md) defines `PathPolicy`
and `pathMatches` using ordinary types and traits.

```text
type ScopedPath<S: PathPolicy> = { p: Bytes | pathMatches<S>(p) }

fn openChecked<S: PathPolicy, G>(
    dir: &AppendDir<S, G>,
    name: ScopedPath<S>
) -> Result<AppendFile<S, G>, OpenError> needs FsOpenAppend<S, G> {
    dir.openChecked(name)
}
```

`pathMatches<S>` is a pure predicate on bytes. It never consults the
filesystem or allocates. The refined type is already a shared byte
view. It keeps the original borrow and adds no tag. The result of
opening carries the [grant identity](0031-grant-identity.md) and
does not borrow the name.

Infer `S` and `G` from the directory. Require the name to satisfy
that exact scope. A helper can use the result without knowing the
glob. A name checked for `Logs` works with two different `Logs`
directories. Each host open can still fail independently.

### What the caller writes

Check a literal at compile time. Reject `b"api/hits.txt"` at its
binding. For dynamic input, use an ordinary guard. This helper
returns the file to its caller, who must close or transfer it.

```text
let fixed: ScopedPath<Logs> = b"api/hits.log"

fn openLog<G>(dir: &AppendDir<Logs, G>, raw: &[u8])
    -> Result<AppendFile<Logs, G>, PathError | OpenError>
    needs FsOpenAppend<Logs, G> {
    if !pathMatches<Logs>(raw) {
        return Err(PathError.InvalidName)
    }
    Ok(openChecked(dir, raw)?)
}
```

The `?` [widens the open error](0017-union-types.md) into the union.
An explicit `let name: ScopedPath<Logs> = raw` after the guard
can make the check easier to find. [Both forms](0034-general-refinements.md)
reuse the validation until the last use of the immutable bytes.
A slice that drops the suffix needs its own evidence.

### What a writer must declare

A helper taking a path must account for opening and closing too.
A helper taking an open file can declare just `FsAppend<S, G>`.

```text
effects AppendSession<S, G> = FsOpenAppend<S, G>, FsAppend<S, G>, FsClose<S, G>
type LogError = OpenError | FinishError<Unit, WriteError, CloseError>

fn record<S: PathPolicy, G>(dir: &AppendDir<S, G>, name: ScopedPath<S>, data: &[u8])
    -> Result<Unit, LogError> needs AppendSession<S, G> {
    let mut file = openChecked(dir, name)?
    let written = file.append(data)
    let closed = AppendFile.close(move file)
    Ok(finish(move written, move closed)?)
}
```

The write result stays intact until [finish](0018-finish.md) can
combine it with the close result. A failed name check reaches no
open. A failed open creates no close obligation.

Keep `openAppend(raw)` for a single fallible open that includes
spelling validation. Use `openChecked(name)` when the caller
established the spelling earlier. Both operations enforce the host's
current grant and confinement rules at every open. A successful
predicate check supplies no authority to open a file.

## Identical patterns, separate declarations

Treat `pathMatches<Logs>(raw)` and `pathMatches<Audit>(raw)` as separate facts
during type checking. Index each fact by the resolved scope declaration
and the immutable byte view. A second struct declaration introduces
a fresh identity even when both globs are identical.

Assume the caller has both directories and declares both sets of
effects. Try these calls after the `Logs` guard on dynamic input.

```text
record(logs, raw, data)?     // Accept. The guard established Logs.
record(audit, raw, data)?    // Reject. The directory requires Audit.
```

To target both scopes, make both policies visible.

```text
if !pathMatches<Logs>(raw) || !pathMatches<Audit>(raw) {
    return Err(PathError.InvalidName)
}
record(logs, raw, data)?
record(audit, raw, data)?
```

Check the two uses independently. When generating code, reuse the
first Boolean result if both scopes use the exact same matching
rules on the same unchanged bytes. This includes the glob, byte
semantics and matcher version. Compare these at compile time. Avoid
a runtime scope ID, lookup table or equality branch. Do not try to
prove that different globs accept the same language.

If the pattern on `Audit` changes to `b"security/*.log"`, invalidate the
shared result and run its own check. The guard still precedes both
writes. Two successful name checks cannot make the writes atomic.

This distinction also matters for [content addresses](0002-definition-identity.md).
The compiler can share matcher code. A hash of that code alone
cannot identify a scope in a type or an effect. How to encode
declaration identity in persistent cache keys remains open.

## Alternative and experiment

A private wrapper with a fallible `ScopedPath<Logs>.parse(raw)`
constructor gives readers one operation to search for. The
[wrapper experiment](../research/checked-paths.md) shows that the
wrapper can have the same layout as a slice. Prefer the refinement
because it reuses grep's guard syntax and avoids a second way to
express validation. The cost is following branches to find the guard.

The [Rust model](../research/scoped_paths.rs) checks the identity
rule with distinct marker types. On Rust 1.96.1 for Apple silicon,
`checked` and `plain` emitted the same three moves and indirect branch.
Passing a checked name added no comparison. In `both_scopes`, the
second explicit check still called the same matcher when the first
succeeded. The Alunan compiler must reuse that result deliberately.

The callbacks simulate host decisions. The model tests neither
filesystem access nor Alunan's effect checker. Run the tests and
inspect the assembly from the repository root.

```sh
out=$(mktemp -d)
src=docs/research/scoped_paths.rs
rustc --edition=2024 --test "$src" -o "$out/check"
"$out/check"
rustc --edition=2024 -O --crate-type=lib --emit=link,asm --out-dir "$out" "$src"
rustdoc --edition=2024 --test "$src" --extern scoped_paths="$out/libscoped_paths.rlib"
rg -M 180 'checked|plain|both_scopes|one_scope|log_name' "$out/scoped_paths.s"
```

## Checks for the prototype

1. Reject a mismatched scope even with identical patterns. Point to
   the directory, the guard and the missing predicate.
2. Count zero runtime spelling checks for a valid literal. Check
   dynamic bytes once, pass them through two helpers and reopen after
   rotation. Count two host opens. Let the host deny the second.
3. Reject mutation through the last use of the name. Allow a refill
   after that use even when the file remains open.
4. Check both policies explicitly. Expect one matcher evaluation for
   identical rules. Change only `Audit` and pass `b"api/hits.log"`
   as dynamic input. Expect two evaluations and zero opens. Compare
   a cached build with a clean build.
5. Remove the directory argument or declare only the append effect
   in `record`. Reject either edit before running the program.

## Guard evaluation

The [two-predicate example](../../tests/programs/guard-or.alu) checks
ordinary byte views. In `if !present(raw) || !allowed(raw)` the right
operand runs only if the left is false. After the early return both
facts hold. The [alternative guard](../../tests/programs/guard-either.alu)
allows either input to pass. It cannot establish that the first did.

Run `cargo test --locked compound_guards`. The output test also checks
that `&&` binds more tightly than `||`. The example does not exercise
generic policy identities, shared matching rules or directory authority.

## Reusing a successful check

Run `cargo test --locked checked_paths`. The [two declarations](../../tests/programs/shared-rule.alu)
use the same first-byte rule. They model the spelling check only.
[Omitting the second guard](../../tests/programs/missing-rule.alu)
fails at the argument that needs `auditName`.

For each declared byte predicate, the compiler compares the typed
instructions, local types, call targets and control flow. A hash
selects candidates. Equality checks the whole rule and ignores names
of local variables and source positions. Functions with their own
handler installations keep separate identities.

The checker tracks the two predicates separately through joins.
After loan and arithmetic checks, the compiler removes a repeated
test if every incoming path established the same rule on that view.
A different slice needs its own check. An intervening write through
the backing array fails even when the second test could be removed.

On `api/hits.log`, the native test counts one call to `startsWith`
and two output lines. Changing only the audit rule to require an
initial `s` gives two calls and no output. A failed first check skips
the second. The test inserts the counter in generated C and runs it
under the address and undefined behavior sanitizers. The interpreter
must agree on output and status. Cached and clean builds must agree
on the checked graph and generated C after each edit.

## Checked opens in the compiler

Search for `visit(` in [checked-open.alu](../../tests/programs/checked-open.alu).
The directory argument fixes the policy and grant. Both `visit` and
`openChecked` take a name refined by that policy. Only the directory
supplies authority. The [missing guard](../../tests/programs/checked-open-missing.alu)
fails at the second call. The diagnostic marks the directory and the
earlier guard for the other policy.

The file library can wrap the same byte operation that a raw open uses.

```text
fn pathMatches<S: PathPolicy>(raw: Bytes) -> Bool {
    matchesPath(S.pattern, raw)
}
```

The [checker](../../src/adr_0033_checked_paths.rs) recognizes a direct
return of the byte matcher applied to the policy pattern and the original
parameter. The wrapper can have any name. Replacing the result with
`true`, testing a different view or defining a local `matchesPath` that
always succeeds cannot justify a checked open. For a different algorithm,
use `openAppend` so the file library checks the bytes itself.

Run `cargo test --locked checked_open`. The interpreter uses an allocator
that fails the test on any request. The native test counts calls to
[the matcher](../../src/adr_0039_native_backend/path.c) under the address
and undefined behavior sanitizers. A valid literal emits no matcher.
With two equal patterns, the dynamic name passes one spelling check
and reaches two host opens. Denying the second leaves the first file
closed. Changing only the audit pattern to `security/*.log` makes
`api/hits.log` fail the second spelling check before either open.
A failed first guard skips the second matcher.

[The refill example](../../tests/programs/checked-refill.alu) changes the
backing array after the open and before close. Moving that write before
the open invalidates the borrowed name. The host must consume the name
during the call. A returned file keeps no reference to it.

## Names selected by a branch

In [path-choice.alu](../../tests/programs/path-choice.alu), search for
`openAppend(path)`. One arm supplies a literal. The other supplies
unchecked bytes. The compiler checks the literal against `Logs.pattern`
and keeps the runtime matcher at the open. Both arms of `fixed` supply
valid literals, so `audit.openChecked(fixed)` needs no matcher.

Before this change, swapping the arms could turn an invalid literal
into an accepted program. The checker dropped the literal when the
first arm it visited had no facts about the dynamic input. It now
tracks that input explicitly, including in a record field. It checks
each literal at each open it reaches, even after finding another
invalid name.

Run `cargo test --locked path_choice` for the [three invalid
names](../../tests/programs/path-choice-invalid.alu), a nested choice
and edits that reverse the arms. Run `cargo test --locked checked_open`
for both engines. With `../hits.log` the host sees no opens. With
`api/hits.log` it sees two opens and two closes. The native test
counts one matcher call in either case.
