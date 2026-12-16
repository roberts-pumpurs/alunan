# 0066. Put resource restrictions in capability types

Status: Proposed

## Context

Can `openConfig` open `secrets.toml` if someone changes its body but
leaves its signature alone? Start with the directory parameter and
follow its policy.

```sh
rg -n 'fn openConfig|struct ConfigOnly|ReadDir<ConfigOnly|FsOpenRead<' docs/adr/0066-resource-restrictions.md
```

The example uses the [file library's policy syntax](0035-library-policies.md)
with an exact relative name. The host chooses the actual directory.

```text
struct ConfigOnly implements PathPolicy {
    const pattern: Bytes = b"config.toml"
}

fn openConfig<G>(dir: &ReadDir<ConfigOnly, G>)
    -> Result<ReadFile<ConfigOnly, G>, OpenError>
    needs FsOpenRead<ConfigOnly, G> {
    dir.openRead(b"config.toml")
}
```

Changing the literal to `b"secrets.toml"` must fail at the open.
Following `ConfigOnly` costs one lookup. In return, a search for
`ConfigOnly` finds the concrete contracts affected by a policy edit.
For a generic helper, follow the capability argument to find the
policy. Follow the grant binding to learn who supplied the directory.

## Decision

Put the resource restriction in the capability type through a named
library policy. The effect names the operation and references the same
scope and grant. Define the path rule once. Keep path expressions out
of `needs` clauses.

| Source | What the reader can establish |
| --- | --- |
| `ReadDir<ConfigOnly, G>` | The holder can request read opens under the ConfigOnly policy through grant G. |
| `FsOpenRead<ConfigOnly, G>` | This call may request such an open, including through a helper or handler. |
| `ReadFile<ConfigOnly, G>` | The owner has one open file obtained under that policy and grant. |
| `FsRead<ConfigOnly, G>` | The call may read through that grant. This effect alone permits no open. |

Use [exact scope identity](0030-generic-scopes.md) and
[grant identity](0031-grant-identity.md). Infer the parameters at the
operation from the capability. Check the resulting effect against the
enclosing declaration. Keep the parameters on the effect because a
handler can capture a second grant that never appears in the helper's
arguments. Two handles with the same G can still refer to different
objects. To limit a helper to a particular open file, lend it that file
and withhold other sources of authority.

### Passing less authority

Suppose the application has a directory that allows every project file.
It cannot pass that directory as `ReadDir<ConfigOnly, G>` by changing a
type annotation. The compiler does not compare globs or silently create
a narrower grant.

If the application chooses the file, let it open the name under its
existing policy and lend the resulting handle to the reader.

```text
fn readConfigChunk<S: PathPolicy, G>(
    file: &mut ReadFile<S, G>,
    into: &mut [u8]
) -> Result<{ n: usize | n <= into.len() }, ReadError>
    needs FsRead<S, G> {
    file.read(&mut into)
}
```

The caller retains the close obligation. The helper can read the supplied
file without choosing a sibling. It accepts any readable file, so a
reviewer must follow the caller to verify which file it chose. If the
helper itself must guarantee ConfigOnly provenance, require
`ReadFile<ConfigOnly, G>` instead. A file opened through a broader policy
retains that policy even if its name happened to be `config.toml`.

If a library must reopen the name after rotation, supply the restricted
directory in the first example. The host can issue it directly. Any
future operation deriving a restricted directory from a broader grant
must preserve the parent's restrictions and enforce the child policy
on every open. This decision adds no implicit conversion or general
policy inclusion proof.

### What the compiler can prove

Apply [checked paths](0033-checked-paths.md) and
[compile-time enforcement](0032-compile-time-enforcement.md). Check a
literal against a known policy at compile time. For a dynamic name,
reuse a successful `pathMatches<S>` check on the same immutable bytes
or validate the name at the fallible raw open. A checked name carries
no directory authority.

Erase static policy and grant evidence. Each open still enforces the
host's current grant and [resolution rules](0029-scoped-io.md). The
policy restricts the name used at open time. It cannot prove a unique
underlying file or prevent a later rename.

### What the compiler should suggest

Keep [effect narrowing](0065-contract-narrowing.md) separate from
changing a parameter. If a reader already takes `ReadFile<S, G>` and
only reads, suggest removing a redundant open effect after checking
the candidate. If the reader takes a directory and opens one literal,
that literal is evidence about the current body. Requiring a new policy
would change which directories callers may pass.

In that case explain the existing authority and point to the open.
Do not invent a policy, change a parameter or move the open automatically.
Moving the open also moves responsibility for errors and cleanup.
Follow [contract diagnostics](0057-contract-diagnostics.md) when a body
exceeds its declared permissions.

## Checks for the prototype

1. Accept the exact literal. Reject a sibling even when the host directory
   contains both files. Deny a valid name when the host refuses the open.
2. Reject a broad directory passed to `openConfig`. Repeat with a distinct
   policy that has exactly the same pattern as ConfigOnly.
3. Accept `readConfigChunk` on a borrowed file from either policy. Reject
   closing the borrow or opening a sibling under its read-only contract.
4. Capture a second ConfigOnly grant in a handler. Reject its open under
   a declaration limited to G even when both grants name the same root.
5. Check a dynamic name once and open it twice. Expect one spelling
   validation and two host decisions. Allow the second open to fail.
6. Verify that narrowing a redundant effect preserves the parameter
   types. A literal in the body alone must produce no parameter edit.
