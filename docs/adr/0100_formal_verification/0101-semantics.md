# 0101. Executable semantics of checked IR

Status: Proposed

The [pure function prototype](../0135-checked-lean-export.md) implements
the first subset. [Calls and propagation](../0136-lean-requests.md)
extend it to the line reporter.

Primary scope: Compiler and tooling. See the [implementation plan](README.md).

## Context

Can verification execute a predicate the program never runs?
Search `rg -n 'before_erasure|erase\(|check_cycles|check_literals|Ok\(program\)' src/adr_0036_compiler_architecture/mod.rs`.
Read [erasure](../../../src/adr_0032_compile_time_enforcement.rs)
for the redundant branch rewrite. Local indices change during compaction.
The earlier graph explains a check but can disagree with both engines.

## Decision

Start at the successful return of the [compiler](../../../src/adr_0036_compiler_architecture/mod.rs),
after cycle and literal checks and conversion of raising signatures.
Capture source provenance before erasure when needed. Carry origins
through compaction and qualify sites by definition and instantiation.
Keep a many-to-many map for removed and expanded instructions. Earlier
facts are diagnostic evidence only. A failed compilation publishes nothing.

Define one typed small-step relation over the [IR](../../../src/adr_0059_compiler_data.rs).
A configuration holds a stack of frames, owned storage and loans for
supported operations, installed handlers and environment state. A frame
records function instance, block, instruction offset, initialized locals
and return destination. Start with parameters bound at entry. One step
consumes one instruction or exit and emits zero or one event. Split
operations with multiple visible stages into explicit pending states.
Use the reflexive transitive closure for finite runs and an infinite
step sequence for divergence. Fuel exhaustion only stops exploration.

* Read operands before assigning the destination. Copy duplicates a
  copyable value. Take invalidates its source. A loan identifies storage,
  range and access. Never copy a mutable referent into independent state.
* Jump selects a block. Branch uses the Boolean value. Propagate binds
  the success payload only on success and follows the failure edge with
  the error intact. Execute lowered cleanup along the actual path.
* Call resolves the selected definition or installed operation and saves
  the continuation. Return restores it or finishes the root. Preserve
  ordinary errors, raised outcomes and abort separately. Abort ends the
  run. A reachable bare Diverge exit after a returning operation signals
  a semantics error. Infinite loops need no artificial return.
* Use the selected target width for usize. CheckedAdd returns Overflow
  above the width maximum. WrappingAdd reduces modulo two to that width.
  GetByte returns BoundsError outside the slice. An invalid unchecked
  index is a stuck state. A claim of safety must exclude stuck states.

Maintain an exhaustive match on Op, Exit, types and call targets. Each
case supplies semantics or a source-located unsupported result. Reject
residual erased instructions as compiler errors. Reject reachable
unsupported operations before proving anything about the root, including
both arms of a branch unless deadness has a checked justification.
Start with immutable bytes, Boolean and unsigned locals, comparisons,
constants, copies, returns and branches. Add loops, errors and calls
before handlers. Defer floating point, aliasing stores and native calls.

## Acceptance

Compare step outcomes with the [interpreter](../../../src/adr_0036_compiler_architecture/interpret.rs)
and [C backend](../../../src/adr_0039_native_backend/mod.rs) on matching
targets. Exercise u32 maximum plus one in both arithmetic modes, final
byte and one past it, both propagation edges and an erased guard. Check
32-bit usize separately with fixed vectors when the host is 64-bit.
A disagreement blocks that operation. Differential tests cannot certify
the translation.
