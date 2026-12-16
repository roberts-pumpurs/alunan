# 0071. Compose a host environment from the services a program requests

Status: Proposed

## Context

Does selecting macOS give a matcher access to stdout? Can the same
matcher run in a simulator that records output in a fixed buffer?

```sh
rg -n 'effect Output|implements Output|with (Terminal|Capture)|Stdout.line|fn main' examples/{line,capture}.alu
```

Follow the handler installed at each call. The terminal handler reaches
a host write. The capture handler writes into borrowed storage. A search
for `needs Output` alone cannot distinguish them. For the actual output
destination, follow the launcher's grant too.

## Decision

A host environment is the set of concrete bindings and initial grants
for one execution of a program. Determine the possible bindings at
compile time. Establish live authority at launch or acquisition.
Start with [core only](0070-core-by-default.md) even on a hosted
target. A target with a hundred compatible bindings can run a program
that requests none of them.

| Question | Authoritative source |
| --- | --- |
| Which code can run on this machine? | [Compilation target](0069-compilation-targets.md) and its ABI |
| Which requests can a function make? | Its explicit `needs` clause and the contracts of installed handlers |
| What does each request mean? | [Registry](../host/registry.md) and the linked operation contract |
| Who implements it? | The selected provider's binding for that contract and target |
| Which object can this execution use? | A live service grant or [capability](0066-resource-restrictions.md) |

A provider implements one or more reviewed operations. A platform
profile lists candidates. Merely targeting Darwin, Linux or WASI has
no effect on a crate's prelude or its library dependencies.

### Choose the implementation in source

Use [ordinary traits and effects](0006-traits-and-effects.md) for
portable code. Pass a device or file when the caller chooses an object.
Install a handler when the caller chooses how to satisfy a service.
No global provider search runs when a module loads.

```text
// The portable library declares its own service and error.
pub enum EmitError { Full, Failed }

pub effect Emit {
    fn send(bytes: Bytes) -> Result<Unit, EmitError>;
}

pub fn report(bytes: Bytes) -> Result<Unit, EmitError> needs Emit {
    Emit.send(bytes)
}
```

The following expressions belong to different binary roots. Each root
imports the portable declarations. The handler names are illustrative.

```text
// The console root imports std::io::Stdout.
handle report(bytes) with Console

// The simulator lends its own fixed storage.
handle report(bytes) with Capture(&mut out, &mut used)
```

Console writes a line under Stdout and maps a write failure to Failed.
Capture checks capacity, stores the same line and LF, or returns Full
without modifying the buffer. Its [exclusive borrows](0063-stateful-handlers.md)
last through the expression. The first caller declares Stdout. The
second requires no host write. A board root could install a serial
handler and pass it a configured peripheral. That would require a
reviewed serial binding before it could access hardware.

An ordinary handler can replace Emit. It cannot impersonate the trusted
Stdout operation. Tests that need deterministic time should likewise
handle a library clock service. A host clock read remains visible when
the chosen handler uses one.

### Resolve a complete program

1. Check the [selected roots](0068-packages.md) and their dependencies.
   A library can expose abstract service requirements without selecting
   a provider. Check every body against its declaration. Expand effect
   aliases and propagate requirements through callbacks, cleanup and
   installed handlers. Preserve scope and grant identities.
2. At each executable or exported entry, require a source implementation
   for every remaining user service or an explicit interface supplied by
   the embedding. Report an unhandled service at the entry with its
   request site. Never pick an implementation by searching dependencies
   for a matching method name.
3. For each direct host request, resolve the exact registered operation,
   contract revision and target ABI. A scoped receiver fixes its provider
   through the grant that issued it. For a standard singleton service use
   the target's unique compatible standard binding. An embedding with
   its own trusted binding must select it explicitly at composition.
   Reject ambiguity, a missing binding or incompatible versions. Never
   choose by import order or silently fall back to a broader operation.
4. Verify binding availability for all concrete host calls in selected
   program bodies before optimization. A portable library that must
   also check on a target without stdout should keep its concrete
   console adapter in a separate package. Unused compatible bindings
   need no live grant and contribute no code.
5. Derive the operations required for execution from the reachable
   program under [ADR 0070](0070-core-by-default.md#dependencies-and-final-size).
   Compute this set before optional optimizations. Follow calls from
   entry points through all checked branches and possible callback
   targets. Keep the same grant requirements across optimization levels.
   A declaration gives an upper bound. An effect
   name alone never causes a host call, installation or grant.
6. Build or interpret using that same resolution. Include the provider
   revisions and binding choices in [cache inputs](0038-cache-lifetime.md).
   After linking, compare retained adapters and external imports with
   the resolved operations and required ABI support. Reject unexpected
   host entry points. A system library dependency alone cannot establish
   which operations an adapter performs. Review the adapter as trusted code.

The first implementation uses toolchain-supplied binding descriptions.
Each identifies its contract, compatible targets, implementation entry,
required support code, initialization, cleanup and any additional
effects. Check these against the registry. A private action cannot
become a public grant. A binding that needs additional allocation must
expose it to callers or fail selection. An ordinary dependency cannot
register itself as trusted. Third-party packages can compose existing
bindings using checked Alunan code.

### Supply authority

Before application code runs, the launcher supplies each required
singleton service and each explicitly requested initial resource.
Reject a missing required grant before entering the program. Report the
operation and required scope. Do not open a substitute resource. If
setup fails partway, release acquired owners in reverse acquisition
order and retain cleanup errors. Optional acquisition belongs in a
fallible source operation so its failure is visible.

An allocator parameter requires an actual allocator. The
[command launcher](0072-program-entry-points.md) can supply its system
allocator when requested. A board program can instead create an arena
over caller storage. Neither an `alloc` import nor an `Alloc` effect
selects a global heap.

For a directory grant, validate the host's restriction at acquisition
and enforce current authority again at each open. Carry the fresh
[grant identity](0031-grant-identity.md) through files and effects.
Erase static evidence. Keep only the real resource and the runtime
checks required by its contract. Two grants using one provider can
reach different directories.

Distinguish three failures. An unavailable binding fails check, build
and run. An absent required grant fails launch. A file removed after
launch can still make an authorized open return Missing. None of these
conditions justifies selecting a different provider.

### Explaining a build

A reader can find explicit requests in source. Following re-exports,
generic callbacks and several handler installations by hand costs
additional searches. Expose the checked resolution through
`alunan explain --host` with the same package and target selectors as
check. This proposed command reports the plan without acquiring grants.

```text
entry       console::main
target      aarch64-apple-darwin
request     report -> Emit.send -> Console.send -> Stdout.line
library     std::io -> Stdout.write
provider    Darwin stdout writer
grant       Stdout required at launch
allocator   none
```

Give each step a source location or provider declaration. Separate
explicit imports, reachable definitions, required platform startup and
observed linked sizes. Mark link measurements unavailable before a
build. Do not report a required grant as an observed live resource.

## Checks for the prototype

1. Check the same report library with Console and Capture. Require only
   the console binary to select Stdout. Reject a missing Emit handler.
2. Keep the target fixed and replace Console with a handler that also
   reads time. Require the clock effect at installation. Trace both
   requests in the report.
3. On a target with no Stdout binding reject the console root even
   with a declared Stdout effect. Accept the isolated capture root.
4. Reject two providers for one singleton without an explicit selection.
   Reverse dependency order and expect the same diagnostic. Allow two
   independently granted resources of one scoped type.
5. Deny a required service after one resource was acquired. Observe one
   cleanup and zero application calls. Separately deny an open during
   execution and preserve the ordinary error result.
6. Add a dependency that declares a lookalike Stdout type. Verify that
   it cannot satisfy a trusted request or mint a grant. Change a binding
   revision and require a fresh resolution before the next build.

## Prototype evidence

Does a private helper that writes to stdout affect a program that never
calls it? Search `rg -n 'selected_dependencies_need_compatible_bindings'
tests/packages.rs`. The [module loader](../../src/adr_0067_modules.rs)
records which modules belong to the selected packages. The
[binding check](../../src/adr_0071_host_environments/mod.rs) starts at
every body in those modules and follows calls into bundled code. Thumb
rejects both `trace -> Stdout.line` and `trace -> writeAll -> Stdout.write`.
Importing `WriteFailure` alone leaves the other helpers in its module
outside the check.

On a target with stdout, the same helper passes. `explain --host` starts
at `main`, so it reports no stdout grant for the unused helper. Search
`local_arena_operations` in the same tests for a different case. The
entry resets a local arena, calls `String.concat` and frees the result.
The report shows the storage operations. The arena supplies the bytes
without a host allocator.

For a reachable host operation the report gives one call path, the
declaration, the grant and the adapter entry. The [module loader](../../src/adr_0067_modules.rs)
keeps the original source locations of bundled declarations. A request
inside `parallel` points to the line that calls `Threads.count` in
[parallel.alu](../../src/adr_0071_host_environments/parallel.alu).
Follow the [provider record](0074-trusted-declarations.md#prototype-evidence)
to see which implementation that target uses. The same report for
`serve` shows both the listener grant and the close obligation.
The callback borrows the stream. The provider closes it on return.

### Linked imports

Why would a copy routine import `fsync`? Search
`rg -n 'FsSync|ALU_FILE_SYNC|sync_regular' src/adr_0071_host_environments`.
Taking a function's address in an append-file callback table kept the
function and its imports in some builds. The [emitter](../../src/adr_0071_host_environments/mod.rs)
now fills each read, append, counted append and sync slot only when a
reachable operation uses it. Search the [copy case](../../tests/library/copy-errors.alu)
for `transfers` and follow the call to `copy`. It appends bytes without
requesting a sync.

The [native check](../../src/adr_0071_host_environments/linked.rs) reads the
staged Mach-O or ELF executable. It checks the target layout, dynamic
libraries and imported symbols against the ABI, launch inputs and
reachable requests. For example, a server needs `accept` and the client
needs `connect`. Both need `clock_gettime` for socket deadlines.
The [WASI check](0087-wasi-commands.md) checks versioned interfaces.
An unexpected import fails the build before the new file replaces the
previous executable.

These checks inspect external names. Reviewers still have to follow the
[file adapter](../../src/adr_0071_host_environments/files.c) to see which
operation it passes to Linux `syscall`, or which directory it uses.
A new compiler or SDK can introduce another support symbol. Review that
symbol against the target ABI before extending the list.

## Follow-up decisions

[Program entry points](0072-program-entry-points.md) specify the entry
signature, startup ownership transfer and exit mapping.
[Trusted declarations](0074-trusted-declarations.md) define how the
toolchain admits provider claims. This decision needs no
`host` keyword, ambient service locator or permission list in the
package manifest.
