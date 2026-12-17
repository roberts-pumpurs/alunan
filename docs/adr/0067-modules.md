# 0067. Organize each crate as an explicit module tree

Status: Proposed

## Context

Can an application construct a publisher for an arbitrary topic by
importing its type? [Library policies](0035-library-policies.md) depend
on the issuing module controlling construction. In the example below,
search for the public name, then follow the re-export to the fields.

```sh
rg -n 'mod issuing|use .*Publisher|struct Publisher|Publisher \{' docs/adr/0067-modules.md
```

```text
// src/lib.alu
mod issuing;
pub use crate::issuing::Publisher;

// src/issuing.alu
pub struct Publisher<S> {
    endpoint: Endpoint<S>,
}
```

Assume the issuer already holds a private endpoint type. A client can
name `messaging::Publisher<Metrics>` but cannot supply the private field.
To learn who can issue one, inspect constructors in `issuing` and its
descendants. Review every public function that returns one. A re-export
adds a lookup but lets the library move its implementation without
changing the path used by clients.

## Decision

Use Rust's terms. A [package](0068-packages.md) contains one or more
crates. A crate is a separately checked library or executable with one
root module. A module is a namespace and privacy boundary within a crate.
A source file supplies a module when the root or a declaration selects it.

### Declaring modules

Use [Rust's module conventions](https://doc.rust-lang.org/reference/items/modules.html).
A declaration `mod sensor;` loads a child. An inline declaration
`mod sensor { ... }` defines the entire module in place. Both forms
give the same path. Visibility is independent of file layout.

| Declaring module | Declaration | Candidate files relative to src |
| --- | --- | --- |
| Root in src/lib.alu or src/main.alu | `mod sensor;` | `sensor.alu` or `sensor/mod.alu` |
| Root in src/bin/probe.alu | `mod sensor;` | `bin/sensor.alu` or `bin/sensor/mod.alu` |
| sensor under src/lib.alu, in either layout or inline | `mod calibration;` | `sensor/calibration.alu` or `sensor/calibration/mod.alu` |

Resolve external children by appending the parent module path to the
root directory. Require exactly one candidate. Report both paths at
the declaration if neither or both exist. Prefer `sensor.alu` in new
code so the filename identifies the module in search results.
Use `bin/probe/main.alu` when a binary needs its own child directory.

Reject duplicate child names and recursive file inclusion. A stray file
creates no module. Check every declared module, even when no caller
uses it. Modules have no implicit initialization. Importing a board
cannot claim a pin or run startup code.

### Paths and imports

```text
// src/lib.alu
pub mod sensor;
mod calibration;

// src/sensor.alu
use crate::calibration::adjust;
use drivers::temperature::{Reading, Sensor as Thermometer};

pub fn corrected(raw: Reading) -> Reading {
    adjust(raw)
}
```

* `crate::` starts at the current crate root. `self::` starts at the
  current module. Each leading `super::` walks up one module. Reject a
  walk above the root.
* A dependency's local name starts a path to its library root. A binary
  uses its package's library by that library's name. It has its own
  `crate::` root. A transitive dependency needs a direct dependency edge
  or a public re-export to become reachable.
* Use `::` to traverse modules. Keep existing expression syntax such as
  `file.append(data)` and `Output.line(bytes)`. Importing an effect makes
  its name available. It supplies neither a handler nor permission.
* Follow [Rust's use declarations](https://doc.rust-lang.org/reference/items/use-declarations.html)
  for individual paths, grouped paths, `self` within a group, aliases and
  glob imports. A module-level import applies throughout that module.
  A block import remains local to the block. Child modules can reach a
  parent's private imports through `super::`.
* Resolve the first unqualified component against local declarations
  and explicit imports, then glob imports, then dependency names and
  the [core prelude](0070-core-by-default.md). In expression position check lexical locals
  first. Resolve types and values in their respective namespaces.
  Modules, traits, policies and effects occupy the type namespace.
  Functions and handlers occupy the value namespace. Reject conflicting
  explicit bindings in the same namespace. Distinct glob candidates
  require disambiguation at use. Two paths to one declaration agree.

Collect declarations before resolving imports and signatures. Resolve
chains of re-exports to their original declarations. A cycle with no
defining item fails. Mutually referring sibling functions are legal.
A cycle between packages follows the separate dependency rules.

### Visibility and identity

Use [Rust's privacy rules](https://doc.rust-lang.org/reference/visibility-and-privacy.html).
An unmarked item or struct field is visible to its defining module and
descendants. Support `pub`, `pub(crate)`, `pub(super)` and
`pub(in crate::ancestor)`. Restricted paths must resolve to an ancestor
module. Enum variants and trait members share their parent's visibility.
Methods on concrete types have their own visibility.

Check every segment of an access path. A parent can publicly re-export a public item
from a private child module.
A re-export cannot widen the item's declared visibility. Reject public
contracts whose callers cannot name a required type, policy, effect
or predicate through any public path. Check expanded aliases as well.
Private fields may contain private types. A client cannot construct or
replace those fields through a literal or update.

Resolve identity by crate instance, module path and defining declaration.
Imports, aliases and re-exports preserve identity. Compiling the same
source through separate `mod` declarations in two crates creates two
identities. Put shared policies and effects in a library and import them.
Two policies with identical text remain distinct under
[ADR 0030](0030-generic-scopes.md). A [grant binding](0031-grant-identity.md)
still introduces its own fresh identity.

Apply the [Rust coherence model](https://doc.rust-lang.org/reference/items/implementations.html#trait-implementation-coherence)
to trait implementations. Reject overlapping implementations and apply
the orphan rules at the crate boundary. An alias cannot make a foreign
type local. A library and binary in one package count as separate crates.
Coherence alone cannot certify a hardware fact. See
[trusted declarations](0074-trusted-declarations.md) for who can issue evidence.

### Checks for the prototype

1. Move a child between the two layouts. Preserve its path and resolve
   its grandchild. Add the second candidate and expect both filenames.
2. Import Publisher through the re-export. Accept naming it and reject
   construction outside the issuing subtree, including from the binary.
3. Re-export a policy under two names. Accept a checked path across
   those names. Reject an identically spelled policy in a second crate.
4. Import an effect and call it without declaring or handling it. Expect
   the same error as for a local effect. Repeat through a public alias.
5. Introduce two glob imports with conflicting names. Diagnose the use
   with both origins. Add an explicit import and resolve the conflict.
6. Add a broken private helper to an unused declared module. Require
   check, build and run to reject it under [ADR 0058](0058-tooling-defaults.md).

### Prototype evidence

Can the client call a private method on a value the library gave it?
Search the [package tests](../../tests/packages.rs) for
`methods_and_fields_obey_their_own_module_scopes`. The client imports
`Boxed` as `Token` and aliases it as `Pass`. The compiler rejects both
`x.hidden()` and `Pass.hidden(&x)`. A descendant of the implementation
can call the same method. The native clock provider now marks its
[three accessors](../../src/adr_0071_host_environments/services.alu)
public and keeps the underlying fields private.

The [module resolver](../../src/adr_0067_modules.rs) follows the
bindings a caller can name. Two glob imports of one declaration keep
the wider visibility. Ambiguous names provide no usable path. A
concrete receiver can select a trait method only if the caller has a
path to that trait. The [contract check](../../src/adr_0067_modules/contracts.rs)
follows aliases in exported signatures. A private alias can abbreviate
a public type. An alias of a hidden record still requires a public
path to the record. A private field may hold that record.

These rules apply to module trees. Legacy standalone files with
`import "file.alu"` retain their earlier method lookup.

### Block imports and namespaces

Which branch of the WebSocket client reads stdin? Search the
[client](../../examples/websocket/src/bin/command/mod.alu) with
`rg -n 'binary-stdin|readToEnd|Stdin' examples/websocket/src/bin/command/mod.alu`.
Only the binary input branch imports `readToEnd`. Run
`alunan explain --host --bin client` in the package to trace the call
to `Stdin.read`. The effect on `main` covers every branch.

A block import applies throughout that block and its children.
An inner import can shadow an outer one. A local takes effect after
its initializer. In `let value = value();`, the call can still use
the imported function. A pattern variable belongs to its match arm.
Types and values have separate namespaces. One import can bring in
a public type and a public function with the same name.

The compiler parses each module once to [locate names and scopes](../../src/adr_0062_parser_architecture/names.rs)
and again after [resolving imports](../../src/adr_0067_modules/lookup.rs).
This costs an extra parse at compile time. The executable stores no
lookup table. Search the [package tests](../../tests/packages.rs)
for `lexical_` to see which uses the checker accepts and rejects.
