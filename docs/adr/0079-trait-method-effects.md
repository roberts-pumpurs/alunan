# 0079. Carry a trait method's effects through generic calls

Status: Proposed

Scope: [Language guarantees](README.md#language-guarantees)

The prototype follows [ADR 0084](0084-trait-effect-bounds.md) where
this proposal conflicts with the subset rule in ADR 0006.

## Context

Can a formatter write into a caller's buffer without permission to
print? If a caller changes the writer, which signature must change?

```sh
rg -n 'formatFlag|implements Writer|trait Writer' docs/adr/0079-*.md
rg -n 'handler (Capture|Terminal)|Output.line|needs Stdout' examples/{capture,line}.alu
```

Follow the writer argument to its implementation. If that implementation
requests `Output`, follow the enclosing handler to see whether it writes
to stdout. Searching for `Stdout` alone misses the formatter and the
writer. The extra lookup lets both work with a local capture handler.

## Decision

Allow a trait to name an effect set that its implementation supplies.
A method declares where it uses the set. A generic function names the
same set in its trait bound and propagates it through `needs`, just as
it can propagate [callback effects](0001-typed-effects.md).

Select the implementation by receiver type, trait identity and ordinary
trait arguments. That choice fixes the effect arguments. The caller's
available effects, installed handlers and grants never select an
implementation. Keep [trait selection and effect handling](0006-traits-and-effects.md)
separate.

### One formatter and two writers

The declaration syntax is provisional. In `Writer<E>`, using `E` in
`needs` identifies it as an effect parameter. Braces in an effect
argument denote a set. `{}` is empty. The example uses the
[output pilot's](../../examples/line.alu) `Output` and `WriteError`.

```text
trait Writer<E> {
    fn line(&mut self, bytes: Bytes) -> Result<Unit, WriteError> needs E
}

fn formatFlag<E, W: Writer<E>>(out: &mut W, enabled: Bool)
    -> Result<Unit, WriteError> needs E {
    let label = if enabled { b"on" } else { b"off" };
    out.line(label)
}

struct SliceWriter implements Writer<{}> {
    // The writer holds a mutable slice and a cursor.
    fn line(&mut self, bytes: Bytes) -> Result<Unit, WriteError> {
        self.appendLine(bytes)
    }
}

struct OutputWriter implements Writer<{Output}> {
    fn line(&mut self, bytes: Bytes) -> Result<Unit, WriteError> needs Output {
        Output.line(bytes)
    }
}
```

The fragment omits the slice fields and the checked copy in
`appendLine`. It has the same capacity check and newline behavior as
[Capture](../../examples/capture.alu). Mutating borrowed storage needs
an exclusive loan. It adds no effect. Either writer can return a
`WriteError` through the ordinary result.

| Call to `formatFlag` | Bound value of `E` | What reaches the caller |
| --- | --- | --- |
| Pass a `SliceWriter` | `{}` | Nothing |
| Pass an `OutputWriter` with no local handler | `{Output}` | `Output` |
| Handle the second call with `Capture` | `{Output}` | Nothing |
| Handle the second call with `Terminal` | `{Output}` | `Stdout` |

The last two calls select the same method. The handler changes the
requirements of the enclosing expression. It leaves the method's
contract intact.

### Checking declarations

1. Resolve each parameter as a type or an effect set from its declared
   uses. A bound such as `W: Writer<E>` gives `E` the kind of the
   corresponding trait parameter. Reject conflicting or undetermined
   kinds. An effect such as `Emit<T>` takes a type argument even though
   the whole expression denotes an effect.
2. Apply [coherence](0067-modules.md#visibility-and-identity) with the
   effect arguments removed from the selection key. Reject overlapping
   implementations even when their effect sets differ. Each effect
   argument must resolve from the implementation declaration and its
   ordinary inputs, including their trait bounds. Reject an unconstrained
   effect variable or a cycle that never supplies a value.
3. Substitute those arguments in each trait method. Require the
   implementation's declared effects to equal that signature after
   normalization. Check its body against the declaration using
   [ADR 0007](0007-explicit-effects.md). A body may use fewer effects.
   The written contract remains visible until edited.
4. Check a generic body once against its bounds. Treat an unknown
   effect parameter as a symbolic set. A call requiring `E` must be
   covered even if every current use supplies `{}`. Removing `needs E`
   from `formatFlag` fails at `out.line` before any caller is examined.

An implementation that wraps another writer can forward the inner
writer's set through its bound. For example, `Prefix<W>` with
`W: Writer<E>` can implement `Writer<E>` if prefixing adds no effects.
The inner writer determines `E`. A wrapper that also emits diagnostics
must declare the union, written `Writer<{E, Diagnostics}>`.
Neither wrapper needs a runtime effect tag.

### Checking calls

Resolve ordinary types and trait bounds first. For a concrete receiver,
read the effect arguments from its unique implementation. For a generic
receiver, use the matching bound. If several traits supply the same
method and the call does not identify one, report the candidates.
Never break a tie by asking which one the caller could afford.

Bind a bare effect variable to the entire supplied set. An explicit
set in a bound requires equality. Two bounds sharing `E` require
equal sets. To accept different writers use distinct variables and
declare their union.

```text
fn both<E, F, A: Writer<E>, B: Writer<F>>(a: &mut A, b: &mut B, flag: Bool)
    -> Result<Unit, WriteError> needs E, F {
    formatFlag(a, flag)?;
    formatFlag(b, flag)
}
```

Expand [effect aliases](0029-scoped-io.md), flatten unions and remove
duplicates by resolved identity. Preserve type, scope and
[grant arguments](0031-grant-identity.md). Two output writers require
`Output` once. Two appends with different grants remain distinct.
Reject a bound that requires guessing how to split a set among unknown
variables. Use separate bounds to supply the parts.

Substitute the sets into the called signature. Apply explicit handlers
and include their own requirements. Check that the caller's declaration
covers the result. For a still unknown `E`, handling one named request
cannot discharge the whole variable. Keep `E` as a conservative bound.
This proposal adds no syntax for subtracting effects from an unknown
set. Handle the concrete call to obtain the narrower contract shown
in the table.

### Independent methods

```text
trait Duplex<R, W> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize, IoError> needs R
    fn write(&mut self, bytes: Bytes) -> Result<usize, IoError> needs W
    fn capacity(&self) -> usize
}
```

A helper bounded by `D: Duplex<R, W>` that calls only `read` declares
`needs R`. Calling `capacity` requires neither set. A method that
always requests a fixed effect can name it alongside a variable.
Sharing one parameter across methods deliberately gives them the same
contract. Independent parameters cost more names in a bound and let
callers see which operations a helper uses.

### Diagnostics and compatibility

For a caller with an empty declaration that passes an `OutputWriter`,
report the path through the generic signature.

```text
formatFlag requires Output here
  W = OutputWriter
  OutputWriter implements Writer<{Output}>
  Writer.line needs E, so E = {Output}
  caller declares no effects
```

For a missing bound, identify the receiver and required trait. For
conflicting sets show both binding sites. A change to an implementation's
declared set changes its public contract. Recheck dependent callers and
apply the [narrowing rules](0065-contract-narrowing.md) to the whole
contract before suggesting an edit. A local body edit cannot silently
change an implementation's set.

The first design covers statically selected implementations. It leaves
dispatch through erased receivers open. A declared set gives neither
a capability nor proof of nonblocking execution.

## Checks for the prototype

Apply the same rules in `alunan check`, build and run.

1. Exercise all four formatter calls. Require the same bytes and
   newline on success. Exhaust the slice and observe `WriteError.Full`
   without a partial line or terminal request.
2. Add an unhandled `Output.line` to the slice implementation. Reject
   the body. Add `needs Output` to the method alone and reject the
   mismatch with `Writer<{}>`.
3. Give one receiver two implementations differing only in effects.
   Reject both as overlapping. Repeat with an alias for one set.
4. Pass different writers to `both`. Require only `Output`. Replace
   `F` with `E` in the second bound and diagnose unequal sets. Repeat
   with two distinct grant identities.
5. Call only `capacity` on a duplex device. Require no effects. Add a
   read and report only the read set. Check the same calls through
   another generic helper.
6. Instantiate [readCode](0076-portable-hardware-interfaces.md) with
   the script and the physical port. Require the empty set and both
   scoped device effects respectively. Inspect the generated calls
   for runtime effect tests. Require none.
