# Rust support

Can an Alunan program call a Rust crate by its public path without a
handwritten wrapper? Start with [0090. Foreign interfaces and trusted
execution](0090-foreign-interfaces.md). It proposes two ways to import
a function and defines what a caller can rely on in each case.

Keep the records in this folder together. Each decision keeps its own
number in the [chronological index](../../README.md#architecture-decision-records)
and its own place in [decisions by layer](../README.md). The folder
takes its number from the first record. The compiler [resolves declared dependencies](0091-cargo-integration.md#prototype-evidence)
and [rejects build scripts and procedural macros](0098-build-execution.md#prototype-evidence).
The [checksum commands](../../../examples/rust-checksum/README.md)
exercise both import modes on native targets. The [hex decoder](../../../examples/rust-hex/README.md)
lends mutable bytes and [returns an error code](../0128-rust-error-codes.md).
The array tests check [input length](0093-types-and-ownership.md#fixed-size-inputs)
and [destination writes](0093-types-and-ownership.md#fixed-size-results).
The [median command](../../../examples/rust-median/README.md) opts into
[Rust allocation](../0130-rust-system-allocator.md). The [owner example](../../../examples/rust-owner/README.md)
checks [Rust destruction](../0132-rust-owners.md) after moves and
deferred releases. The [generic imports](../0133-rust-generic-imports.md)
select slice loans and constant lengths. The toolchain admits the
shared checksum and two [synchronous visitors](../0134-rust-visitors.md)
in that crate. The [word counter](../../../examples/rust-std/README.md)
exercises [native std](../0179-native-rust-std.md). The
[hash map](../../../examples/rust-hashmap/README.md) needs a separate
[entropy grant](../0232-rust-native-entropy.md) to seed the default hasher.
The [duplicate key check](../../../examples/rust-json-keys/README.md)
uses a [graph grant](../0251-rust-entropy-graph.md) because the Rust
library also depends on a JSON parser. Its [source digest](../0258-rust-entropy-sources.md)
covers the local library inputs. Run `alunan explain --host --locked`
in that example to see each file and its hash.

## Decisions in this series

| Decision | First case to settle |
| --- | --- |
| [Foreign interfaces and trusted execution](0090-foreign-interfaces.md) | Call a checksum with an explicit foreign effect or an admitted contract. |
| [Cargo dependencies](0091-cargo-integration.md) | Resolve two versions of one crate, pin features and account for code that runs during the build. |
| [Rust API discovery and generated bindings](0092-binding-generation.md) | Find a public function, compile the bridge for the selected target and diagnose a stale signature. |
| [Foreign types and ownership](0093-types-and-ownership.md) | Lend bytes without copying. Return a Rust owner and release it exactly once through Rust. |
| [Foreign effects](0094-foreign-effects.md) | Distinguish an unrestricted file operation from one that must use a supplied directory grant. |
| [Foreign failure and cleanup](0095-failure-and-cleanup.md) | Preserve a returned error and account for panic, abort and destructor behavior. |
| [Rust generic calls](0096-generic-calls.md) | Select a concrete Rust specialization and report an unsatisfied trait bound at the Alunan call. |
| [Foreign callbacks and concurrency](0097-callbacks-and-concurrency.md) | Prove when a callback stops using borrowed state and which threads can invoke it. |
| [Rust build execution](0098-build-execution.md) | Reject unauthorized generators and verify the runtime for each target and profile. |

All nine decisions are proposed. Later records should use the next
available ADR numbers. Keep the general rule in the language or
platform layer and use the Rust integration to exercise it.

## Implementation order

1. Start with a local crate, no build scripts and one safe function
   accepting a shared byte slice and returning a u32. Resolve the graph,
   check the build policy, discover the function and compile one
   bridge. Exercise both trust modes and reject a stale review.
2. Add ordinary errors, byte arrays and opaque owners. Test each
   transfer and cleanup path before enabling that shape. Check the
   allocator and panic requirements in both build profiles.
3. Add concrete generic calls and then reviewed synchronous callbacks.
   Keep cross-thread delivery, retained callbacks and futures unavailable
   until their separate ownership and scheduling rules exist.

The checksum is the first acceptance case. The later records specify
extensions. A proposal alone does not enable a binding. The general
[language audit](../../language-completeness.md) predates this series.

## Reference program

Use the [checksum example](../../../examples/rust-checksum/README.md) first. Both
imports should take the same borrowed bytes and produce the same number
for a deterministic fixture. Change the implementation to write a log
without changing its public Rust signature. The ordinary foreign call
must still expose foreign execution. The reviewed call must fail
admission until its contract and implementation agree.
