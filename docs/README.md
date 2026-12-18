# Designing Alunan

**What can an agent learn by searching and reading the source?** Use
[this question](adr/0008-source-readability.md) first when comparing designs.
Show the same task in each candidate and trace the answer in plain text.
Prefer [compile-time enforcement](adr/0032-compile-time-enforcement.md).
Make necessary runtime checks explicit and reuse their results.
Try [ordinary library code](adr/0035-library-policies.md) first.
Add syntax when a concrete example shows how it improves source
readability or diagnostics.
Design tools so [correctness checks run by default](adr/0058-tooling-defaults.md).
Use the same rules locally and in CI.

The [Rust compiler](adr/0000-first-compiler.md) can check and interpret
[the complete grep pilot](../examples/grep.alu). The [implementation checklist](implementation.md)
links each decision to its Rust module and tracks what works.
The pilot is a [grep written in Alunan](../examples/grep.alu).
What can the compiler promise about a search loop before we run it?
Can the loop print a line? Can it allocate memory? If it can, who
supplies the allocator?

The [language complexity audit](complexity-audit.md) inventories the
syntax, groups the first 36 ADRs by implementation stage and gives runnable
checks for parsing and cleanup.

The [implementation roadmap](roadmap.md) lists the next checks for the
WebSocket pair, compiler, host providers and standard library.
The [application plan](general-purpose.md) starts with repository search
and gives [a fixed comparison](general-purpose.md#literal-search-baseline)
for the first release.

The [language completeness audit](language-completeness.md) compares
the first 82 decisions with compiler behavior and identifies release checks.

The [ownership correctness roadmap](ownership-correctness.md) tracks
which borrow and cleanup rules have independent checks.

The [effect, grant and capability registry](host/registry.md) lists
the proposed permissions and the resources that carry them.
The [host and standard library proposal](host/README.md) inventories
Darwin, Linux and WASI operations. It defines what each target can grant,
how library calls compose and which failures the caller must handle.

## Architecture decision records

[Browse by layer](adr/README.md) to separate language guarantees,
library contracts, platform requirements and compiler design.
The [hardware review](adr/reviews/hardware.md) traces the proposed
driver and interrupt APIs to the rules they depend on.

| Record | Status | Scope |
| --- | --- | --- |
| [0000. First compiler](adr/0000-first-compiler.md) | Accepted | Rust, grep on standard input, typed effects first, explicit allocator arguments and source files in Git |
| [0001. Typed effects](adr/0001-typed-effects.md) | Accepted | User-defined effects and handlers, functions generic over callback effects |
| [0002. Definition identity](adr/0002-definition-identity.md) | Accepted for the prototype | How renames and edits affect the addresses of callers |
| [0003. Compile-time evaluation](adr/0003-compile-time-evaluation.md) | Accepted for the prototype | Which calls a build can evaluate and reuse |
| [0004. Allocation](adr/0004-allocation.md) | Accepted | The compiler checks for allocation through helpers, callbacks and handlers. |
| [0005. Suspension](adr/0005-suspension.md) | Accepted | Signatures show possible suspension. Editors can highlight calls without requiring `await`. |
| [0006. Traits and effects](adr/0006-traits-and-effects.md) | Accepted | Separate traits and effects, including effects with type parameters |
| [0007. Explicit effects](adr/0007-explicit-effects.md) | Accepted | Public and private functions declare their effects. Omitting `needs` means the effect set is empty. |
| [0008. Source readability](adr/0008-source-readability.md) | Accepted | Judge designs first by what an agent can find and understand in source text. |
| [0009. Recoverable errors](adr/0009-recoverable-errors.md) | Accepted | Return `Result<T, E>`. Use `?` to propagate errors unchanged and `mapErr` to convert them. |
| [0010. Unused return values](adr/0010-discard.md) | Accepted | Use every non-`Unit` return value or explicitly ignore it with `discard`. |
| [0011. Memory safety](adr/0011-memory-safety.md) | Accepted | Enforce memory safety at compile time and ship without a garbage collector. |
| [0012. Ownership](adr/0012-ownership.md) | Accepted | Use Rust-style moves and shared or exclusive borrows. ADR 0014 replaces implicit cleanup. |
| [0013. Moves and copies](adr/0013-moves-and-copies.md) | Accepted | Mark transfers with `move` and aggregate copies with `copy`. User-defined types must opt into `Copy` and pass the compiler's field checks. |
| [0014. Explicit cleanup](adr/0014-explicit-cleanup.md) | Accepted | Account for every owner on returns, early exits through `?` and transfers to a catch. |
| [0015. Callback cleanup](adr/0015-chained-cleanup.md) | Accepted | Use `defer` for local cleanup and named callbacks when the caller chooses the release. |
| [0016. Typed blocks](adr/0016-typed-blocks.md) | Accepted | Use `attempt -> Result<T, E> { ... }` for a local error boundary and write `Ok(value)` explicitly. |
| [0017. Union types](adr/0017-union-types.md) | Accepted | Allow explicit unions of any types. At `?`, the destination must accept every possible source error. |
| [0018. Work and cleanup results](adr/0018-finish.md) | Accepted | Use `finish` to preserve both errors when work and cleanup fail. Keep the work value when only cleanup fails. |
| [0019. Ownership after cleanup](adr/0019-cleanup-ownership.md) | Accepted | The error type shows what the caller can still use. Closing an ordinary file consumes it even on failure. |
| [0020. Pattern matching](adr/0020-pattern-matching.md) | Accepted | Check every case at compile time. Share patterns between `let` and `match` and make ownership explicit on the input. |
| [0021. Typed remainders](adr/0021-typed-remainders.md) | Accepted | Derive types with `only` and `without`. Bind the remaining fields to a new owner with `..rest`. |
| [0022. Receiver fields](adr/0022-receiver-fields.md) | Accepted | Methods borrow the fields they declare. Remainders can call methods whose field requirements they meet. |
| [0023. Mixed field borrows](adr/0023-mixed-field-borrows.md) | Accepted | Mark each borrowed field with `&` or `&mut` in methods and free functions. Callers use ordinary call syntax. |
| [0024. Permission aliases and lifetimes](adr/0024-permission-aliases.md) | Accepted | Give each field an independent borrow. Use `from` for direct dependencies and named lifetimes for stored references. |
| [0025. Bytes and text](adr/0025-bytes-and-text.md) | Accepted | Distinguish bytes and UTF-8 text, convert explicitly, check text ranges and prefer borrowed matches. |
| [0026. Owned strings](adr/0026-owned-strings.md) | Accepted | Use one UTF-8 owner, concatenate known parts and append with or without growth. Failed appends leave the string unchanged. |
| [0027. Allocator identity](adr/0027-allocator-identity.md) | Accepted | Match owners to allocator instances and use `Alloc<A>` to restrict requests through helpers and handlers. |
| [0028. Resource effects](adr/0028-resource-effects.md) | Accepted | Track releases with `Free<A>` and arena resets with `Reset`. Keep ownership checks independent. |
| [0029. Scoped file I/O](adr/0029-scoped-io.md) | Accepted | Check path scopes and explicit capabilities. Preserve host effects through handlers and name repeated effect sets. |
| [0030. Generic scopes](adr/0030-generic-scopes.md) | Accepted | Infer scopes from capabilities. Repeated parameters require the same named policy, even when two patterns match. |
| [0031. Grant identity](adr/0031-grant-identity.md) | Accepted | Carry grant identities through handles and effects. Reject unproven matches without a runtime comparison. |
| [0032. Compile-time enforcement](adr/0032-compile-time-enforcement.md) | Accepted | Erase static checks. Make necessary runtime validation explicit and reuse the result while it remains valid. |
| [0033. Checked paths](adr/0033-checked-paths.md) | Accepted | Use the scope as a path predicate and an effect parameter. Keep equal globs distinct while sharing a spelling check. |
| [0034. General refinements](adr/0034-general-refinements.md) | Accepted | Check refinements automatically. Use a narrowed value directly or give it an explicit typed binding. |
| [0035. Library policies](adr/0035-library-policies.md) | Accepted | Define policies in libraries with the same types, traits and effects available to applications. |
| [0036. Compiler architecture](adr/0036-compiler-architecture.md) | Accepted | Start with one Rust crate. Use the same typed control-flow graph for checking and interpretation. |
| [0037. Incremental compilation](adr/0037-incremental-compilation.md) | Accepted | Start with Salsa queries per function. Separate reuse from content addresses and explain decisions in text. |
| [0038. Cache lifetime](adr/0038-cache-lifetime.md) | Accepted | Each command reads the saved checkout, reuses a disposable disk cache and exits. |
| [0039. Native backend](adr/0039-native-backend.md) | Accepted | Emit inspectable C11 and use Clang for the first native grep on arm64 macOS. |
| [0040. Compiler distribution](adr/0040-compiler-distribution.md) | Accepted | Ship the compiler and standard library together. Only native builds require Apple's tools. |
| [0041. Indexing and arithmetic](adr/0041-indexing-and-arithmetic.md) | Accepted | Prove byte indices and unsigned offset arithmetic at compile time. Use explicit fallible calls for runtime checks. |
| [0042. Reusable indices](adr/0042-reusable-indices.md) | Accepted | Return a refined `usize` and reuse it wherever the current length proves the index fits. |
| [0043. Refinement aliases](adr/0043-refinement-aliases.md) | Accepted | Let aliases name bounds that depend on values such as a slice length. |
| [0044. Pure functions in types](adr/0044-pure-functions.md) | Accepted | Use ordinary functions in bounds when the compiler can verify that each call returns a stable value. |
| [0045. Termination](adr/0045-termination.md) | Accepted | `Stall` means a function may run forever. A loop that provably makes no progress is a compile error. |
| [0046. No normal return](adr/0046-never.md) | Accepted | Use `-> Never` for an intentional computation that cannot return to its caller. |
| [0047. Process termination](adr/0047-abort.md) | Accepted | Require `Abort` for calls that can end the process without running cleanup. |
| [0048. Panic recovery](adr/0048-panic-recovery.md) | Accepted | Catch a panic only where the compiler can account for every owner on the failure path. |
| [0049. Typed raises](adr/0049-typed-raise.md) | Accepted | Let libraries use `Raise<E>` to transfer control to a handler for a user-defined error. |
| [0050. Explicit propagation](adr/0050-explicit-propagation.md) | Accepted | Mark forwarded raises and panics with `?`. Catch them explicitly when a call can also return `Err`. |
| [0051. Cleanup on failure](adr/0051-error-cleanup.md) | Accepted | Use `errdefer` for an infallible release on error. Keep ownership on success. |
| [0052. Cleanup on scope exit](adr/0052-defer.md) | Accepted | Use `defer` in any lexical scope. Reserve the binding's final move and allow temporary borrows. |
| [0053. Conditional borrows](adr/0053-conditional-borrows.md) | Accepted | Infer local borrow sources across branches. Reuse an immutable Boolean to rule out a conflicting source. |
| [0054. Borrow conditions](adr/0054-borrow-conditions.md) | Accepted | Use established scalar comparisons to rule out conflicts. Reject a write if the checker cannot exclude a live borrow. |
| [0055. Disjoint byte borrows](adr/0055-disjoint-borrows.md) | Accepted | Allow simultaneous borrows of separate bytes or ranges. Prove separation whenever either view is mutable. |
| [0056. Mutable slice results](adr/0056-slice-results.md) | Accepted | Use ordinary mutable results for separation. Add length refinements when callers need them. Postpone exact ranges in `from`. |
| [0057. Contract diagnostics](adr/0057-contract-diagnostics.md) | Accepted | Run `alunan check` on the saved program. Check every body and caller against current declarations. Never suggest weakening a contract to fix a body. |
| [0058. Tooling defaults](adr/0058-tooling-defaults.md) | Accepted | Run required checks by default. Keep the rules consistent across checking, building and running. Justify each new setting with a concrete task. |
| [0059. Compiler data](adr/0059-compiler-data.md) | Accepted | Use `la-arena`, Rust enums, separate analysis tables and `codespan-reporting`. Keep Salsa queries per function. Evaluate Polonius and the Z3 bindings before adoption. |
| [0060. Loan analysis](adr/0060-loan-analysis.md) | Accepted | Track loans on the shared graph. Check owner consumption separately. Use Polonius as a reference and measure both implementations before choosing one. |
| [0061. Constraint checking](adr/0061-constraint-checking.md) | Accepted | Check the graph and immutable Boolean choices first. Use Z3 for unresolved arithmetic. Revisit solver performance when real programs show a bottleneck. |
| [0062. Parser architecture](adr/0062-parser-architecture.md) | Accepted | Generate a parser with LALRPOP, terminate simple statements with semicolons and reject files with recovered errors. |
| [0063. Stateful handlers](adr/0063-stateful-handlers.md) | Accepted for the prototype | Borrow counters and byte arrays for one handled expression. Check exclusive access at compile time. |
| [0064. Streaming input](adr/0064-streaming-input.md) | Accepted for the prototype | Let Alunan read chunks, prove the returned count fits the destination and preserve split lines. |
| [0065. Contract narrowing](adr/0065-contract-narrowing.md) | Proposed | Suggest a smaller effect declaration after checking the body and affected callers. |
| [0066. Resource restrictions](adr/0066-resource-restrictions.md) | Proposed | Carry resource policies in capability types and reference their scope and grant in effects. |
| [0067. Modules](adr/0067-modules.md) | Proposed | Give each crate an explicit module tree with private items, imports and public re-exports. |
| [0068. Packages](adr/0068-packages.md) | Proposed | Select library and binary roots, resolve local dependencies and share a workspace lockfile. |
| [0069. Compilation targets](adr/0069-compilation-targets.md) | Proposed | Select machine layout and ABI independently of package roots, board wiring and host grants. |
| [0070. Core by default](adr/0070-core-by-default.md) | Proposed | Start every crate with core. Add alloc and individual std facilities through explicit paths. |
| [0071. Host environments](adr/0071-host-environments.md) | Proposed | Resolve providers for checked requests and supply live grants at launch or acquisition. |
| [0072. Program entry points](adr/0072-program-entry-points.md) | Proposed | Call one root main per launch with typed inputs, explicit ownership and host-specific completion. |
| [0073. Application composition](adr/0073-application-composition.md) | Proposed | Wire resources and handlers in ordinary executable code and reuse one portable application across firmware and simulation. |
| [0074. Trusted declarations](adr/0074-trusted-declarations.md) | Proposed | Bind host operations, resource origins and hardware facts to reviewed provider declarations. |
| [0075. Hardware packages](adr/0075-hardware-packages.md) | Proposed | Assemble chip resources into board roles and lend portable drivers only their device endpoints. |
| [0076. Portable hardware interfaces](adr/0076-portable-hardware-interfaces.md) | Proposed | Bind drivers to configured endpoints and propagate each operation’s effects. |
| [0077. Register access](adr/0077-register-access.md) | Proposed | Bind volatile accesses to device operations and specify when writes complete. |
| [0078. Interrupts and concurrency](adr/0078-interrupts-and-concurrency.md) | Proposed | Bind a hardware vector for a checked lifetime and share state through a line-specific mask. |
| [0079. Trait method effects](adr/0079-trait-method-effects.md) | Proposed | Select a trait implementation by type and propagate the declared effects of each method through generic calls. |
| [0080. Callback lifetimes](adr/0080-callback-lifetimes.md) | Proposed | Lend a fresh view on each callback invocation and check which references can survive the call. |
| [0081. Execution restrictions](adr/0081-execution-restrictions.md) | Proposed | Exclude waiting, suspension and unbounded work through calls, handlers and cleanup. |
| [0082. Scoped parallelism](adr/0082-scoped-parallelism.md) | Accepted for the prototype | Join a named worker per online CPU and reject shared handler state. |
| [0083. Scoped streams](adr/0083-scoped-streams.md) | Accepted for the prototype | Limit TCP operations to a granted endpoint and an explicit stream loan. |
| [0084. Trait effect bounds](adr/0084-trait-effect-bounds.md) | Accepted for the prototype | Keep each method's declared upper bound when a selected body needs fewer services. |
| [0085. Directory launch](adr/0085-directory-launch.md) | Accepted for the prototype | Open the granted root before entry and separate append, sync and consuming close. |
| [0086. Virtual board](adr/0086-virtual-board.md) | Accepted for the prototype | Check a linked Thumb image against a scripted register interface. |
| [0087. WASI commands](adr/0087-wasi-commands.md) | Accepted for the prototype | Link only the required services and settle pending stream operations on return. |
| [0088. Bound callbacks](adr/0088-bound-callbacks.md) | Accepted for the prototype | Supply immutable parameters to a named function for one enclosing call. |
| [0089. Connection scheduling](adr/0089-connection-scheduling.md) | Accepted for the prototype | Run other connections when a network operation suspends. |
| [0090. Foreign interfaces and trusted execution](adr/0090_rust_support/0090-foreign-interfaces.md) | Proposed | Require an explicit foreign effect or a reviewed contract for each imported operation. |
| [0091. Rust crate dependencies and Cargo](adr/0090_rust_support/0091-cargo-integration.md) | Proposed | Resolve Rust dependencies per program, lock versions and check target runtime requirements after feature unification. |
| [0092. Rust API discovery and generated bindings](adr/0090_rust_support/0092-binding-generation.md) | Proposed | Validate public paths and generated calls with rustc before native linking. |
| [0093. Foreign types and ownership](adr/0090_rust_support/0093-types-and-ownership.md) | Proposed | Lend checked slices and return opaque Rust owners with explicit release. |
| [0094. Foreign effects](adr/0090_rust_support/0094-foreign-effects.md) | Proposed | Check conversions, grants, callbacks and destruction against the import contract. |
| [0095. Foreign failure and cleanup](adr/0090_rust_support/0095-failure-and-cleanup.md) | Proposed | Preserve ordinary errors and prevent unwinding across the language boundary. |
| [0096. Rust generic calls](adr/0090_rust_support/0096-generic-calls.md) | Proposed | Resolve supported concrete arguments and let rustc check the trait bounds. |
| [0097. Foreign callbacks and concurrency](adr/0090_rust_support/0097-callbacks-and-concurrency.md) | Proposed | Require reviewed same-thread delivery and fresh loans for each invocation. |
| [0098. Rust build execution](adr/0090_rust_support/0098-build-execution.md) | Proposed | Separate build-time authority from evidence for each target runtime. |
| [0100. Formal verification and trust](adr/0100_formal_verification/0100-verification.md) | Proposed | Separate claims about a model, checked IR and deployed code. |
| [0101. Executable semantics of checked IR](adr/0100_formal_verification/0101-semantics.md) | Proposed | Define steps, outcomes and the extraction boundary. |
| [0102. Lean extraction](adr/0100_formal_verification/0102-lean.md) | Proposed | Generate a typed program and bind proofs to its identity. |
| [0103. Proof obligations and automatic discharge](adr/0100_formal_verification/0103-obligations.md) | Proposed | Check exact propositions and audit proof dependencies. |
| [0104. State machine extraction](adr/0100_formal_verification/0104-machines.md) | Proposed | Preserve observations when grouping implementation steps. |
| [0105. Abstraction and refinement proofs](adr/0100_formal_verification/0105-refinement.md) | Proposed | Check each change of abstraction against the same observations. |
| [0106. Formal models of effects and handlers](adr/0100_formal_verification/0106-effects.md) | Proposed | Bind external behavior and assumptions to individual operations. |
| [0107. Veil protocol verification](adr/0100_formal_verification/0107-veil.md) | Proposed | Distinguish finite exploration, induction and kernel evidence. |
| [0108. Scheduling, crashes and recovery](adr/0100_formal_verification/0108-concurrency.md) | Proposed | Expose interleavings at shared and durable state changes. |
| [0109. Safety, liveness and fairness](adr/0100_formal_verification/0109-progress.md) | Proposed | Require progress assumptions and exclude invisible divergence. |
| [0110. Verification packages and invalidation](adr/0100_formal_verification/0110-packages.md) | Proposed | Declare required claims and track all inputs to their evidence. |
| [0111. Verification results and trace replay](adr/0100_formal_verification/0111-diagnostics.md) | Proposed | Explain failures and test whether a model trace can occur. |
| [0112. Proof and state machine views](adr/0100_formal_verification/0112-views.md) | Proposed | Trace a business guarantee back to concrete operations. |
| [0113. Rust dependencies in formal proofs](adr/0100_formal_verification/0113-rust.md) | Proposed | Connect verified Rust definitions through reviewed bridges. |
| [0114. Unsigned bits](adr/0114-unsigned-bits.md) | Accepted for the prototype | Check shift counts against the operand width and make narrowing explicit. |
| [0115. Mutable slice lengths](adr/0115-mutable-slice-lengths.md) | Accepted for the prototype | Prove the destination length at a call while retaining the exclusive loan. |
| [0116. TCP transfer errors](adr/0116-tcp-transfer-errors.md) | Accepted for the prototype | Report the confirmed prefix and cause of a failed TCP transfer. |
| [0117. Signed record results](adr/0117-signed-record-results.md) | Accepted for the prototype | Preserve signed 64-bit comparisons and return records without borrowed fields. |
| [0118. Clock domains](adr/0118-clock-domains.md) | Accepted for the prototype | Separate wall time from monotonic marks and reject unrepresentable readings. |
| [0119. Stream failures](adr/0119-stream-failures.md) | Accepted for the prototype | Preserve confirmed bytes and distinguish payload failures from newline failures. |
| [0120. Managed directories](adr/0120-managed-directories.md) | Accepted for the prototype | Require a qualified tree and preserve an interrupted close. |
| [0121. Directory inputs](adr/0121-directory-inputs.md) | Accepted for the prototype | Choose grants by access mode and policy. Release launch resources in reverse order. |
| [0122. Signed command results](adr/0122-signed-status.md) | Accepted for the prototype | Compare signed values at the target width and reject invalid exit statuses. |
| [0123. Transfer cancellation](adr/0123-transfer-cancellation.md) | Accepted for the prototype | Report cancellation on the operation that stopped and preserve frame boundaries on shutdown. |
| [0124. Device loans](adr/0124-device-loans.md) | Accepted for the prototype | Lend the sensor, lamp, event register and IRQ0 once each at Chip A startup. |
| [0125. Standard error](adr/0125-standard-error.md) | Accepted for the prototype | Grant stderr separately and keep diagnostics available after a stdout failure. |
| [0126. TCP scope results](adr/0126-tcp-scope-results.md) | Accepted for the prototype | Keep setup and close failures together and preserve the callback result. |
| [0127. Fieldless enums](adr/0127-fieldless-enums.md) | Accepted for the prototype | Use distinct enum values in records, callbacks and results. Match every variant. |
| [0128. Rust error codes](adr/0128-rust-error-codes.md) | Accepted for the prototype | Return Rust u32 errors as RustError.Code and keep mutations on either outcome. |
| [0129. Enum methods](adr/0129-enum-methods.md) | Accepted for the prototype | Copy a fieldless enum into a method through `self`. |
| [0130. Rust system allocator](adr/0130-rust-system-allocator.md) | Accepted for the native prototype | Require the root to select Rust's allocator and every incoming dependency edge to permit allocation. |
| [0131. Borrowed record results](adr/0131-borrowed-record-results.md) | Accepted for the prototype | Keep input views live through a successful Result and its extracted fields. |
| [0132. Rust owners](adr/0132-rust-owners.md) | Accepted for the native prototype | Borrow an opaque Rust value across calls and consume or release it once on every ordinary exit. |
| [0133. Rust generic imports](adr/0133-rust-generic-imports.md) | Accepted for the native prototype | Select a concrete slice or array length at import and let rustc check the bound and lifetime. |
| [0134. Rust visitors](adr/0134-rust-visitors.md) | Accepted for the native prototype | Check borrowed callbacks, delivery on the caller's thread and early stop on false or error. |
| [0135. Export a checked function to Lean](adr/0135-checked-lean-export.md) | Accepted for the pure function prototype | Check typed control flow and prove that the WebSocket parser rejects long version fields. |
| [0136. Trace requests and propagate errors in Lean](adr/0136-lean-requests.md) | Accepted for the checked IR prototype | Prove how the line reporter handles a failed write and run installed handlers. |
| [0137. Matcher totality](adr/0137-matcher-totality.md) | Accepted for the checked IR prototype | Prove byte-string occurrence, termination and the exact output trace under two handlers. |
| [0138. Retry model](adr/0138-retry-model.md) | Accepted for the finite protocol fixture | Replay a lost reply and identify two ways to charge twice. |
| [0139. Report refinement](adr/0139-report-refinement.md) | Accepted for the checked IR prototype | Prove request order, reply identity and return values for one report. |
| [0140. Required Lean proofs](adr/0140-required-lean-proofs.md) | Accepted for dependency-free Lean projects on macOS | Check approved package claims before installing or running a binary. |
| [0141. Finite Veil checks](adr/0141-finite-models.md) | Accepted for deterministic finite action tables on macOS | Check fragment handling and replay a lost reply through two charges. |
| [0142. TCP trace replay](adr/0142-stream-replay.md) | Accepted for one connection on macOS | Compare the checked server with a model under three transfer limits. |
| [0143. Interrupted TCP transfers](adr/0143-stream-interruptions.md) | Accepted for one connection on macOS | Require declared TCP replays before package installation or launch. |
| [0144. Eventual completion](adr/0144-progress.md) | Accepted for finite Veil models on macOS | Check pending obligations under named fairness assumptions and replay a repeating wait. |
| [0145. Typed TCP results](adr/0145-typed-tcp-results.md) | Accepted for native outbound TCP | Preserve the visitor's enum, scalar or scalar union across socket cleanup. |
| [0146. Evidence graphs](adr/0146-evidence-graphs.md) | Accepted for locked Lean and Veil jobs on macOS | Trace the theorem and specification separately or inspect the assumptions of a finite model. |
| [0147. Outbound sockets in connection tasks](adr/0147-outbound-task-streams.md) | Accepted for the native TCP provider | Borrow the downstream socket in a handler while the upstream exchange suspends. |
| [0148. TCP transition coverage](adr/0148-tcp-transition-coverage.md) | Accepted for finite TCP safety checks on macOS | Check text and binary replies across all reachable model transitions. |
| [0149. Numeric TCP grants](adr/0149-numeric-tcp-grants.md) | Accepted for macOS and Linux | Bind each listener and outbound destination to one address family. |
| [0150. Name lookup and TCP access](adr/0150-resolved-tcp.md) | Accepted for macOS and Linux | Check each resolved endpoint against a numeric grant and stop retries before the visitor runs. |
| [0151. TCP read deadlines](adr/0151-tcp-read-deadlines.md) | Accepted for macOS and Linux | Use one deadline for every line of the WebSocket upgrade. |
| [0152. Stream helpers](adr/0152-stream-helpers.md) | Accepted for the prototype | Check that every successful path through a frame reader requests input before the loop repeats. |
| [0153. TCP write deadlines](adr/0153-tcp-write-deadlines.md) | Accepted for macOS and Linux | One deadline bounds every write of a WebSocket frame, including short transfers. |
| [0154. Package build outputs](adr/0154-package-build-outputs.md) | Accepted for the prototype | Keep installed binaries until every selected binary passes its link checks. |
| [0155. Borrowed callback records](adr/0155-bound-records.md) | Accepted for the prototype | Keep a message and its payload borrowed across a socket callback. |
| [0156. Unsigned division](adr/0156-unsigned-division.md) | Accepted for the prototype | Prove nonzero divisors and format decimal values into a borrowed slice. |
| [0157. WebSocket message deadlines](adr/0157-websocket-message-deadlines.md) | Accepted for macOS and Linux | Share one read deadline across fragments and pings. Allow idle waits between messages on the server. |
| [0158. Trait result bounds](adr/0158-trait-result-bounds.md) | Accepted for the prototype | Let a serial driver use a checked byte count as a slice bound. |
| [0159. Wrapped transfers](adr/0159-wrapped-transfers.md) | Accepted for the prototype | Preserve a byte count and a cause when a relay wraps a send failure. |
| [0160. Enum causes](adr/0160-enum-causes.md) | Accepted for the prototype | Report the I²C phase that lost arbitration. |
| [0161. UTF-8 prefixes](adr/0161-utf8-prefix.md) | Accepted for the prototype | Reject invalid WebSocket text before the last fragment and keep incomplete characters across reads. |
| [0162. Workspace membership](adr/0162-workspace-membership.md) | Accepted for the prototype | Resolve one lock per workspace member after following symlinks. |
| [0163. Trait return values](adr/0163-trait-values.md) | Accepted for the prototype | Return structs and fieldless enums through a trait bound. |
| [0164. Borrowed struct slices](adr/0164-record-slices.md) | Accepted for the prototype | Copy descriptors and retain the loans of their byte sources. |
| [0165. Nested enum fields](adr/0165-nested-enum-fields.md) | Accepted for the prototype | Recover an enum's declaration from the type of a wrapped field. |
| [0166. Unsigned products](adr/0166-unsigned-products.md) | Accepted for the prototype | Prove every product fits the operand type on the selected target. |
| [0167. WebSocket upgrades](adr/0167-websocket-upgrades.md) | Accepted for the prototype | Check Host and request targets in core and distinguish offers from the selected protocol. |
| [0168. TCP admission](adr/0168-tcp-admission.md) | Accepted for the native TCP provider | Count usable descriptors and allow for outbound calls before accepting a peer. |
| [0169. Build inputs](adr/0169-build-inputs.md) | Accepted for the prototype | Protect source files, Cargo library roots and proofs when installing executables. |
| [0170. Inherited streams](adr/0170-inherited-streams.md) | Accepted for macOS and Linux | Keep closed standard streams separate from new sockets and files. |
| [0171. Task output](adr/0171-task-output.md) | Accepted for macOS and Linux | Suspend a connection while stdout or stderr is full. |
| [0172. Delimited reads](adr/0172-delimited-reads.md) | Accepted for macOS, Linux and TCP replay | Bound each upgrade read and preserve the first frame. |
| [0173. Supervised child](adr/0173-supervised-child.md) | Accepted for macOS and Linux | Run one granted executable and reap it on shutdown. |
| [0174. Directory listing](adr/0174-directory-listing.md) | Accepted for macOS and Linux | Close the directory before visiting complete names. |
| [0175. File publication](adr/0175-file-publication.md) | Accepted for macOS and Linux | Distinguish failed replacement, uncertain rename and failed sync after publication. |
| [0176. WASI input](adr/0176-wasi-input.md) | Accepted for wasm32-wasip2 | Read one component relative to a single granted directory. |
| [0177. Solver work](adr/0177-proof-work.md) | Accepted | Share a Z3 resource limit across borrow and arithmetic queries. |
| [0178. Worker buffer](adr/0178-worker-buffer.md) | Accepted for macOS and Linux | Join one worker before freeing its input on the parent. |
| [0179. Native Rust std](adr/0179-native-rust-std.md) | Accepted for macOS and Linux | Require a std ceiling on each path and explicit root permission for the native runtime. |
| [0180. Prove totality for a checked function](adr/0180-automatic-totality.md) | Accepted for the prototype | Generate a Lean proof and report unresolved obligations. |
| [0181. Extract every step of a checked function](adr/0181-machine-paths.md) | Accepted for the prototype | Keep intermediate machines and ordered events with a checked path to the same endpoint. |
| [0182. Check two suspended WebSocket connections against the fragment model](adr/0182-native-dispatch.md) | Accepted for the prototype | Compare the selected task, storage and echo bytes with the interleaving proof. |
| [0183. Check the Rust checksum at the Alunan call](adr/0183-rust-checksum-proof.md) | Accepted for the prototype | Prove the extracted Rust sum and compose it with the bridge and the checked caller. |
| [0184. Generate induction proofs for counting loops](adr/0184-counted-loops.md) | Accepted for the prototype | Lean checks entry, the word bound, progress and exit. |
| [0185. Account for installed operations across the graph](adr/0185-operation-selectors.md) | Accepted for the prototype | Lean checks every installed call site, including calls absent from a trace. |
| [0186. Check a fresh WebSocket session in a reused slot](adr/0186-slot-reuse.md) | Accepted for the prototype | Lean checks session identity and progress across a native close and readmission. |
| [0187. Check the checksum loan against one allocation](adr/0187-checksum-loan.md) | Accepted for the prototype | Lean derives the foreign call argument from a bounded subrange of one live block. |
| [0188. Compose proofs for nested counting loops](adr/0188-nested-induction.md) | Accepted for the prototype | Lean checks each counter and the transition back to the enclosing loop. |
| [0189. Walk two directory levels under explicit grants](adr/0189-directory-walk.md) | Accepted for the prototype | Report vanished names, refuse symlink traversal and close both cursors before visiting. |
| [0190. Prove consecutive loops from the state at each exit](adr/0190-consecutive-loops.md) | Accepted for the prototype | Lean checks the jump to each new header and progress in each loop. |
| [0191. Record writes to fixed byte arrays in the executing frame](adr/0191-local-byte-arrays.md) | Accepted for the prototype | The machine records each store and immutable slice. |
| [0192. Keep suspended callers in loop proofs](adr/0192-loop-callers.md) | Accepted for the prototype | Both search exits must resume the caller and finish the root. |
| [0193. Check native admission counts against worker reservations](adr/0193-admission-accounting.md) | Accepted for the prototype | Lean checks reservation ownership, rollback and the final count. |
| [0194. Check the slice selected by the Alunan checksum caller](adr/0194-checksum-window.md) | Accepted for the prototype | Check the actual slice and distinguish an empty call from no call. |
| [0195. Prove a sequence of calls to counting loops](adr/0195-repeated-loop-calls.md) | Accepted for the prototype | Lean checks the return from one helper and entry to the next. |
| [0196. Transfer whole arrays through internal Lean calls](adr/0196-mutable-call-loans.md) | Accepted for the prototype | Return each mutable array to its caller slot on success and error. |
| [0197. Preserve neighboring bytes across mutable slice calls](adr/0197-mutable-ranges.md) | Accepted for the prototype | Lean checks disjoint loans and proves that each replacement preserves the prefix and suffix. |
| [0198. Check the caller's bytes after a read handler replies](adr/0198-mutable-handler-input.md) | Accepted for the prototype | Lean tracks the bytes an installed handler changes on success and cancellation. |
| [0199. Prove conditional calls to counting loops](adr/0199-conditional-loop-calls.md) | Accepted for the prototype | Alunan proves both outcomes of a comparison after a call. |
| [0200. Prove countdowns and reverse byte searches](adr/0200-descending-loops.md) | Accepted for the prototype | Alunan proves a positive counter before decrement and the new index below the slice length. |
| [0201. Prove progress by distance to a target](adr/0201-distance-to-target.md) | Accepted for the prototype | Lean checks progress toward a target in both directions. |
| [0202. Check the read count against the borrowed range](adr/0202-read-count.md) | Accepted for the prototype | Lean stops before a read handler can return a count larger than the borrowed slice. |
| [0203. Check each worker's trace against the proposed admission order](adr/0203-worker-traces.md) | Accepted for the prototype | Lean checks the order of every worker's events and proves that a live reservation backs each observed frame. |
| [0204. Check a second checksum after the first loan ends](adr/0204-checksum-reuse.md) | Accepted for the prototype | The extracted checksum bridge sees the updated byte order after a swap. The loan model rejects expired grants. |
| [0205. Transfer one read-only file over a private socket pair](adr/0205-read-only-descriptor-transfer.md) | Accepted for the prototype | Read through one transferred descriptor and close every received right. |
| [0206. Carry handler state between reads](adr/0206-handler-captures.md) | Accepted for the prototype | Let installed handlers retain counters and byte slices between reads. |
| [0207. Check the compiler's admission counter operations](adr/0207-admission-atomics.md) | Accepted for the prototype | Compare the optimized admission operations with the recorded slot history. |
| [0208. Prove progress with a sum of counters](adr/0208-counter-sums.md) | Accepted for the prototype | Prove loop progress when individual counters can increase. |
| [0209. Await the WASI 0.3 file read result](adr/0209-wasi-file-stream.md) | Accepted for the prototype | Read a single preopened file and wait for the filesystem result after the byte stream closes. |
| [0210. Prove progress when a counter resets](adr/0210-lexicographic-descent.md) | Accepted for the prototype | Prove loop progress when a lower counter resets as a higher one decreases. |
| [0211. Check each checksum answer against its call](adr/0211-checksum-answers.md) | Accepted for the prototype | Check two different answers from one Rust entry against the ordered arguments and the extracted checksum. |
| [0212. Prove admission capacity for every finite worker schedule](adr/0212-capacity-conservation.md) | Accepted for the prototype | Derive the free count from worker steps and the order of atomic operations. |
| [0213. Lend a buffer to one worker until join](adr/0213-mutable-worker-loan.md) | Accepted for the prototype | Let one worker modify initialized bytes while the parent holds the allocation and waits. |
| [0214. Check storage across WebSocket admissions and retirements](adr/0214-live-dispatch-storage.md) | Accepted for the prototype | Follow live connections through allocation, frames and retirement, including slot reuse. |
| [0215. Prove totality for nested byte searches](adr/0215-byte-search-totality.md) | Accepted for the prototype | Generate a nested induction proof for a byte search with early returns. |
| [0216. Track two allocator parameters on an owned record](adr/0216-record-allocators.md) | Accepted for the prototype | Keep the allocator for each of two owned fields through helper calls and partial moves. |
| [0217. Pin vendored Alunan source in the package lock](adr/0217-vendored-sources.md) | Accepted for the prototype | Pin a local copy and its Alunan dependencies by content while ordinary paths stay editable. |
| [0218. Trace stream buffer growth and cleanup](adr/0218-stream-buffer-growth.md) | Accepted for the prototype | Compare growth, failed replacement and deferred release in the stream program with its exported machine. |
| [0219. Read a byte from a granted shared segment](adr/0219-read-only-shared-memory.md) | Accepted for the prototype | Read atomic bytes within a granted range of a fixed-size System V segment. |
| [0220. Check the stack loan in the compiled checksum caller](adr/0220-native-checksum-caller.md) | Accepted for the prototype | Check the lifetime and operands at both checksum calls in the optimized caller. |
| [0221. Read a fixed-size reply from one WASI TCP peer](adr/0221-wasi-loopback.md) | Accepted for the prototype | Require an exact loopback grant before opening a WASI 0.2.12 TCP connection. |
| [0222. Check which dispatcher branches return a reservation](adr/0222-admission-returns.md) | Accepted for the prototype | Check the paths that return a reservation after setup failure or retirement in optimized code. |
| [0223. Keep the event byte borrowed through DMA cancellation](adr/0223-scoped-event-dma.md) | Accepted for the prototype | Keep the destination byte on loan until virtual Chip A acknowledges DMA completion or cancellation. |
| [0224. Iterate by calling a named cursor's next method](adr/0224-iterators.md) | Proposed | Finite cursors prove counter progress. Stream cursors use `next()?` and prove a read for each byte. A lending cursor can advance after the last use of its view. |
| [0225. Match integers by value and range](adr/0225-numeric-match.md) | Proposed | The prototype checks literals and bounded ranges for overlap and reports uncovered values for the target width. |
| [0226. Allow `else if` and inspect a borrowed Result or Option with `if let`](adr/0226-conditionals.md) | Proposed | Use direct `else if` or inspect a shared `Result` or `Option` with one pattern and Boolean guards. |
| [0227. Bind a payload with let-else when failure leaves the block](adr/0227-let-else.md) | Proposed | The prototype binds `Ok(name)` and `Some(name)`. The failure path must leave the block and account for every owner. |
| [0228. Shorten same-name fields and allow trailing commas in signatures and calls](adr/0228-syntax-conveniences.md) | Proposed | The prototype accepts same-name fields and trailing commas. A transfer of ownership still requires `move`. |
| [0229. Run built-in and project lints on checked Alunan source](adr/0229-extensible-lints.md) | Proposed | Built-in rules support workspace levels and exact exceptions. Workspaces can add reviewed WebAssembly rules for discards. |
| [0231. Warn when a copied operand hides a mistake](adr/0231-default-lints.md) | Proposed | The prototype warns about self-comparisons, self-assignments, adjacent literal writes to one byte and redundant discard. |
| [0232. Grant native entropy to one Rust std crate](adr/0232-rust-native-entropy.md) | Accepted for the prototype | Grant one Rust std crate the imports for seeding a hash map. Check them in isolation before linking host adapters. |
| [0233. Prove early returns before a loop](adr/0233-entry-guards.md) | Accepted for the prototype | Use each branch fact to check a return or continue to loop induction. |
| [0234. Trace partial writes in writeAll](adr/0234-partial-writes.md) | Accepted for the prototype | Check the bytes offered by the standard library after a short write and the confirmed count on failure. |
| [0235. Check consecutive fragmented messages on one admission](adr/0235-consecutive-fragment-sequences.md) | Accepted for the prototype | Check successive messages on a live WebSocket admission. Preserve the binding and start each message with fresh fragment state. |
| [0236. Check the compiled checksum caller for every byte](adr/0236-checksum-byte-arguments.md) | Accepted for the prototype | Check one compiled checksum caller on arm64 macOS for every byte argument. |
| [0237. Split one buffer loan between two joined workers](adr/0237-split-worker-loan.md) | Accepted for the prototype | Lend disjoint ranges of one initialized buffer to two workers until both join. |
| [0238. Exchange a fixed reply over WASI 0.3.3 TCP streams](adr/0238-wasi-loopback-streams.md) | Accepted for the prototype | Check the destination before a WASI 0.3.3 TCP exchange and await both stream results. |
| [0240. Trace suspension in writeAllWhenReady](adr/0240-write-all-when-ready.md) | Accepted for the prototype | Compare two waits in the extracted library loop with native task switches. Check the suffix after each wake and the count after cancellation. |
| [0243. Prove branches in a byte search update](adr/0243-inner-update-branches.md) | Accepted for the prototype | Generate a proof for each return and each one-byte or two-byte step of a nested search. Lean checks the bounds of both reads. |
| [0245. Check UTF-8 progress across live WebSocket fragments](adr/0245-split-utf8-dispatch.md) | Accepted for the prototype | Track the validated prefix of a fragmented text message while another peer makes progress. Check close code 1007 for invalid and truncated text. |
| [0246. Run reviewed project rules on checked discards](adr/0246-project-lint-rules.md) | Proposed | Inspect pinned WebAssembly rules before approving a policy. Each rule sees four bytes per discard and has a fixed execution budget. |
| [0250. Check two suspended writers at different offsets](adr/0250-two-suspended-writers.md) | Accepted for the prototype | Check that two parked tasks retry the right suffix in either wake order and keep their separate counts on shutdown. |
| [0251. Grant native entropy to one locked Rust dependency graph](adr/0251-rust-entropy-graph.md) | Accepted on native targets | Pin randomness access to the selected Rust libraries, features and dependency edges. A changed graph needs a fresh review. |
| [0252. Prove a break in a nested byte search](adr/0252-nested-search-break.md) | Accepted for the prototype | Use the facts at `break` to prove that the outer loop advances if the full-match test fails. |
| [0253. Check split UTF-8 across workers and slot reuse](adr/0253-split-utf8-slot-reuse.md) | Accepted for the prototype | Keep independent validator offsets on two workers. Start the replacement connection at zero even when it takes the retired slot. |
| [0254. Test staged MLIR lowering on checked byte loops](adr/0254-mlir-backend.md) | Proposed | Compare specialized C, direct LLVM and MLIR on the WebSocket mask and a byte copy. Keep C as the reference throughout the [MLIR migration](post-wave-6.md#wave-11-switch-supported-targets-to-mlir). |
| [0255. Inspect a named Option with if let](adr/0255-borrowed-option-conditions.md) | Proposed | Test `&opt` in more than one branch, then consume the same saved value with `move opt`. |
| [0258. Pin local Rust inputs for native entropy](adr/0258-rust-entropy-sources.md) | Accepted on native targets | Require a new source review when a local manifest, compiled module or included file changes under an entropy graph grant. |
| [0260. Follow a fallible byte cursor through the Lean machine](adr/0260-fallible-cursor-machine.md) | Accepted for the prototype | Check each returned byte, the move of the option and the remaining count on success and failure. |
| [0262. Check both workers under the production listener policy](adr/0262-replacement-listener.md) | Accepted for the prototype | Let either worker accept a replacement while the other rolls back its reservation. Check the bytes and offsets for both peers. |
| [0263. Check how the extracted checksum uses the loan](adr/0263-checksum-pointer-uses.md) | Accepted for the reviewed checksum | Trace the pointer and slice through the bridge, adapter and byte reads. Reject forwarding to an extra helper even if it preserves the checksum. |
| [0264. Prove a shared decision once in a byte search](adr/0264-shared-search-decisions.md) | Accepted for the prototype | Check both incoming index bounds at each join and reuse the proof of the next decision. |
| [0265. Check that a second pull after EOF skips Input.read](adr/0265-reader-eof.md) | Accepted for the prototype | Check the read count and the reader's flag after a direct pull and a call through a generic helper. |
| [0266. Allow other peers to act before the replacement's first frame](adr/0266-replacement-first-frame.md) | Accepted for the prototype | Let another peer complete a UTF-8 character before a replacement reads its first fragment. Check the updated offset after the read. |
| [0267. Restrict compile-time environment reads in local Rust libraries](adr/0267-rust-entropy-environment.md) | Accepted on native targets | Reject a local library under an entropy graph grant if rustc records an environment input outside the reviewed Cargo names and versions. |
| [0268. Allow peer progress between retirement and replacement admission](adr/0268-replacement-lifetime.md) | Accepted for the prototype | Let another connection advance before and after the new admission. Preserve that progress and keep the retired admission unavailable. |
| [0269. Prove totality for a mutable word receiver](adr/0269-usize-receiver-totality.md) | Accepted for the prototype | Check every valid initial count for `Counter.next`. Reject subtraction at zero and the wrong target width. |
| [0270. Check cleanup and output across a fallible scan](adr/0270-scan-cleanup.md) | Accepted for the prototype | Check which buffers survive a cancelled read, which bytes reach the writer and which signed status returns. |
| [0271. Prove totality for a bounded cursor scan](adr/0271-finite-cursor-scan.md) | Accepted for the prototype | Check that every successful byte pull restores a smaller count and the scan returns within 190 steps. |
| [0272. Check overlapping byte views in a lending cursor](adr/0272-lending-cursor.md) | Accepted for the prototype | Check the bytes and offset after each pull, including a changed view that preserves the final answer. |
| [0273. Prove a cursor scan by induction on the restored count](adr/0273-cursor-induction.md) | Accepted for the prototype | Prove termination without an upper guard by checking that the caller gets the predecessor count back after each byte. |
| [0274. Check WebSocket lengths across slot reuse](adr/0274-extended-dispatch-lengths.md) | Accepted for the prototype | Check pending bytes across a ping and verify both peers’ echoes at the 16-bit length boundary. |
| [0275. Observe both loans to the linked checksum](adr/0275-linked-checksum-loans.md) | Accepted for the reviewed checksum | Compare the address, length, bytes, return order and sums for both calls on every byte input. |
| [0276. Check both returns from a lending cursor reborrow](adr/0276-lending-cursor-reborrow.md) | Accepted for the prototype | Check the reply and offset after the inner pull and again after the helper keeps or discards the view. |
| [0278. Split on the cursor guard during induction](adr/0278-guarded-cursor-induction.md) | Accepted for the prototype | Check both byte returns and the error path without enumerating the counts below the guard. |
| [0279. Divide one buffer loan among a chosen number of workers](adr/0279-partition-worker-loan.md) | Accepted for macOS and Linux | Check that every worker changes only its assigned bytes and the parent waits for every join. |
| [0280. Check the original lending cursor caller](adr/0280-lending-cursor-caller.md) | Accepted for the prototype | Keep the argument list and check the borrowed byte before and after the call. |
| [0281. Check both byte returns during cursor induction](adr/0281-cursor-byte-paths.md) | Accepted for the prototype | Check that either return restores a smaller count, even when one path needs another step. |
| [0282. Enforce the loopback grant in the WASI host](adr/0282-wasi-loopback-host.md) | Accepted for the optional Wasmtime host | Restrict TCP connections to one granted port even when a component ignores the guest check. |
| [0283. Keep two file grants through an owned record](adr/0283-record-grants.md) | Accepted for two direct append files | Check which grant authorizes each append and close after a split. |
| [0284. Mark calls that may suspend in Vim](adr/0284-suspension-sites.md) | Accepted for standalone files | Underline a helper call when the callback it receives can suspend. |
| [0285. Lend records to workers at caller-chosen offsets](adr/0285-worker-cuts.md) | Accepted for macOS and Linux | Split a buffer at record boundaries and reject invalid offsets before starting any worker. |
| [0286. Prove a path from the bytes written into a caller's array](adr/0286-assembled-paths.md) | Accepted for counted copies | Check the directory and stem once each before opening the assembled log path. |
| [0287. Defer a record release with two allocators](adr/0287-deferred-record-release.md) | Accepted for two live allocator parameters | Follow a field replacement from the scheduled release to the block freed at exit. |
| [0288. Import a Rust function that returns an optional byte](adr/0288-rust-optional-byte.md) | Accepted for foreign functions | Distinguish an empty slice from one starting with 0 or 255. |
| [0289. Count releases across finite buffer histories](adr/0289-buffer-histories.md) | Accepted for the Lean machine | Check one release per successful allocation after any finite sequence of growth and clear operations. |
| [0300. Specialize records and functions at compile time](adr/0300-ordinary-type-parameters.md) | Implemented for value parameters | Follow an inferred field type through two callers and a renamed import. |
| [0301. Fold a borrowed slice of Copy records](adr/0301-copy-record-slices.md) | Implemented for Copy records | The task index supplies distinct edge and range types to the same loop. |
| [0310. Borrow search fields and render matches into caller storage](adr/0310-search-bytes.md) | Implemented in core | Split adjacent fields and reuse the output buffer after the last read. |
| [0320. Visit one path at a time under a directory grant](adr/0320-recursive-directory-walk.md) | Accepted for macOS and Linux | Cancel a deep walk and close every active directory cursor. |
| [0330. Search explicit files and stdin for literal bytes](adr/0330-literal-search.md) | Implemented for native commands | Check the status when one file matches and the next open fails. |
| [0331. Search a directory in path order](adr/0331-recursive-search.md) | Implemented for native directories | Follow a sorted path from enumeration to a separately authorized read. |
| [0332. Select recursive search inputs before opening files](adr/0332-recursive-selection.md) | Implemented for recursive searches | Trace glob precedence and skip excluded file opens. |
| [0333. Match complete lines on scoped workers](adr/0333-parallel-search.md) | Implemented for native workers | Compare ordered results, join traces and peak memory with serial search. |
| [0340. Run named Boolean assertions in Alunan packages](adr/0340-package-tests.md) | Accepted for packages | Select one assertion and report a failing return at its source location. |
| [0350. Format Alunan source without changing tokens](adr/0350-source-formatting.md) | Implemented for files and packages | Check a workspace for formatting changes without touching the source. |
| [0360. Compile a caller's byte regex once](adr/0360-rust-byte-patterns.md) | Implemented for the native Rust bridge | Compile once and release the matcher after a hit, miss or offset error. |
| [0361. Share a compiled regex across streamed inputs](adr/0361-streaming-regex-search.md) | Implemented for native search | Reuse one compiled pattern across reads. Distinguish an invalid pattern from an empty result. |
| [0370. Stream search results as JSON Lines or colored text](adr/0370-search-output.md) | Implemented for native search | Recover invalid path and line bytes from a JSON record. |
| [0371. Filter one search entry at a time](adr/0371-search-filters.md) | Implemented for byte paths | Trace why a nested rule restores one file. |
| [0380. Grow a sequence of record values](adr/0380-typed-sequences.md) | Implemented for Copy records | Trace a failed append from the match list to the allocator and the deferred release. |
| [0381. Replace one record in a sequence](adr/0381-sequence-assignment.md) | Implemented | Trace a failed insertion and an in-place replacement in a full arena. |
| [0400. Decode task manifests as byte ranges](adr/0400-task-manifests.md) | Implemented for task manifests | Find a dependency name and the byte offset of a malformed field. |
| [0401. Claim a task only after its prerequisites succeed](adr/0401-task-graph.md) | Implemented for task graphs | Check which jobs can start after a failure or cancellation. |
| [0402. Run a granted tool and capture both streams](adr/0402-granted-tools.md) | Implemented on native launch threads | Trace executable, argument and environment grants separately. Check both captured prefixes and truncation flags. |
| [0403. Return a payload enum in Ok](adr/0403-payload-enum-results.md) | Implemented for scalar fields | Check how a successful result distinguishes a job at index zero from a wait. |
| [0404. Validate the whole manifest before printing a plan](adr/0404-task-planning.md) | Implemented for serial planning | Trace the declared dependencies that move the first task to the end of the plan. |
| [0405. Identify a task by its declared fields and observed inputs](adr/0405-task-keys.md) | Implemented for supplied observations | Check which tasks change when a tool, file, dependency or argument changes. |
| [0406. Run two granted tools on the launch thread](adr/0406-tool-pair.md) | Implemented for two direct children | Check both grants, capture limits and cleanup if either launch fails. |
| [0407. Prepare a declared command before launch](adr/0407-task-command.md) | Implemented for native task requests | Follow a task from its byte offset through argument encoding to the captured child output. |
| [0408. Check the task state at cancellation and completion](adr/0408-task-machine.md) | Verified for bounded inputs | Check state changes that a return code alone cannot distinguish. |
| [0409. Observe declared files under separate project and tool grants](adr/0409-task-inputs.md) | Implemented for stable trees | Find the files and executable used to compute a task key. |
| [0410. Invalidate the previous success before running a task](adr/0410-task-cache.md) | Implemented for a local cache | Check why reverting an input after a failed command still requires a rerun. |
| [0411. Run the package build from the validated task graph](adr/0411-task-execution.md) | Implemented for native serial builds | Trace an exit code from a package command through the graph to the caller. |
| [0412. Run two ready tasks together](adr/0412-parallel-tasks.md) | Implemented for two direct children | Trace which task supplies the first failed status when children finish in reverse order. |
| [0413. Reuse a task after verifying its inputs and outputs](adr/0413-incremental-tasks.md) | Implemented for serial builds | Find why a task ran again and which changes invalidate its dependents. |
| [0414. Convert a bounded usize to Int](adr/0414-checked-int-conversion.md) | Implemented for target-sized integers | Find the input bound that justifies converting a child status. |
| [0415. Index task names and dependencies before preview](adr/0415-task-index.md) | Implemented for preview | Compare lookup costs and trace a cycle to the original dependency. |
| [0416. Check which task can start after failure or cancellation](adr/0416-task-eligibility.md) | Verified for bounded inputs | Follow a failed dependency into the decision to skip a pending task. |
| [0500. Stop at the end of one HTTP/1.1 response](adr/0500-http-response-framing.md) | Implemented for streamed response bytes | Locate the first byte of the next response and the end of the current payload. |
| [0501. Stream HTTP bytes and validate issues before writing CSV](adr/0501-fetch.md) | Implemented for native HTTP | Trace a partial chunk to stdout and see when the first CSV row is safe to write. |
| [0502. Check the requested authority before DNS lookup](adr/0502-tcp-authority.md) | Implemented for native TCP | Trace a mismatched request name to a denial before lookup. |
| [0503. Follow HTTP redirects only within the requested origin](adr/0503-fetch-redirects.md) | Implemented for fetch | Trace a relative Location to the next authorized request. |
| [0504. Stream one HTTP PUT from stdin](adr/0504-streaming-put.md) | Implemented over HTTP/1.1 | Find the only path that writes the final zero-length chunk. |
| [0505. Pipeline a bounded batch on one checked connection](adr/0505-batch.md) | Implemented over HTTP/1.1 | Find how the client handles the next reply in the same read. |
| [0510. Decode one issue at a time into caller storage](adr/0510-document-records.md) | Implemented for issue arrays | Trace a malformed record to its byte offset and check whether any output escaped. |
| [0511. Return a record or the end of input](adr/0511-record-payloads.md) | Implemented for Result successes | Follow the row from the JSON decoder to the CSV filter. |
| [0520. Keep TCP in Alunan and use Rust for TLS records](adr/0520-rust-tls-client.md) | Proposed | Find which build inputs block HTTPS and what the client must verify before sending a request. |
| [0521. Test an optional native TLS record provider](adr/0521-native-tls-records.md) | Proposed | Check which handshake failures prevent a request and what still blocks native admission. |
| [0522. Keep the static TLS provider outside Alunan](adr/0522-static-tls-provider.md) | Evaluated outside the host | Compare the provider's final imports with the native entropy grant. |
| [0523. Verify TLS peers without directory or environment access](adr/0523-tls-client-inputs.md) | Standalone prototype | Compare the exact 71 imports with the 81 from the unmodified static build. |
| [0524. Check the arm64 macOS TLS client in isolation](adr/0524-tls-admission.md) | Standalone check | Pin the memory build and reject unreviewed inputs and imports. |
| [0600. Commit one batch of store operations per log frame](adr/0600-store-log.md) | Implemented for byte buffers | Find the last complete transaction and distinguish an interrupted append from a corrupt frame. |
| [0610. Read a stored value without moving the file cursor](adr/0610-positioned-file-reads.md) | Implemented for native files | Find the offset check and trace the next sequential read. |
| [0620. Check the log before appending one transaction](adr/0620-store-commit.md) | Implemented for a managed file | Find when the writer can acknowledge a transaction and when a caller must reopen the log. |
| [0630. Rebuild an ordered index over complete log transactions](adr/0630-store-index.md) | Implemented in store-index | Check whether a rejected transaction can hide an earlier value. |
| [0640. Check recovery against the running log reader](adr/0640-store-recovery.md) | Proved for accepted traces | Compare the decoded operations with the acknowledged prefix after a cut. |
| [0650. Publish one checked store generation](adr/0650-store-publication.md) | Implemented for a managed file | Distinguish a failed rename from a visible replacement awaiting directory sync. |
| [0660. Check live keys and values before replacing the store](adr/0660-store-compaction.md) | Implemented for one writer | Old readers retain the prior generation. Reopen after replacement and verify the next commit. |
| [0670. Read an indexed value from one open store generation](adr/0670-store-query.md) | Implemented for native queries | Replace the log between reads and check the value and offset seen by each reader. |
| [0700. Report compiler errors at original source ranges](adr/0700-check-diagnostics.md) | Implemented for check | Find the source bytes for a compiler error after a module rewrite. |
| [0701. Show diagnostics for a saved Alunan file in Vim](adr/0701-saved-diagnostics.md) | Implemented for Vim | Check a Unicode prefix, CRLF line endings, a delayed response and a repaired save. |
| [0702. Follow imported functions and complete public names in Vim](adr/0702-saved-navigation.md) | Verified with Vim | Follow a re-export and insert a public import without suggesting private names. |
| [0703. Refresh Vim diagnostics when a saved dependency changes](adr/0703-saved-dependencies.md) | Verified with Vim | Replace an imported file, observe the call error and repair it without editing the caller. |
| [0704. Read public declarations with the installed compiler](adr/0704-api-docs.md) | Verified on macOS | Find a traversal callback’s effects and inspect a re-export in the issue tracker. |
| [0705. Catch a discarded write in a tracker reply](adr/0705-issue-lint.md) | Verified in a package copy | Show the lost write at its source and require fresh approval after a rule change. |
| [0710. Commit each issue edit and its event together](adr/0710-issue-storage.md) | Implemented for native tools | One of two edits with the same prior version succeeds. A failed event insert rolls back the edit. |
| [0720. Require a version before dispatching an issue edit](adr/0720-issue-routes.md) | Implemented for request fields | Decode a quoted version and format an edit for both the writer and live readers. |
| [0730. Read one issue request per connection](adr/0730-issue-http.md) | Implemented for loopback tests | Split the request, stall another peer and cancel a pending read. |
| [0731. Use one committed edit for the reply and the event](adr/0731-issue-service.md) | Implemented for native callers | Verify that a forbidden edit never starts the adapter and two racing edits commit one event. |
| [0732. Issue two temporary roles for a local tracker](adr/0732-issue-sessions.md) | Implemented for local sessions | How does the tracker reject an expired editor role? |
| [0733. Serve issue edits from one launch thread](adr/0733-issue-tracker.md) | Implemented on loopback | Does a stale HTTP edit add a notification? |
| [0734. Deliver committed edits to authorized WebSocket subscribers](adr/0734-issue-live.md) | Verified on loopback | Compare the winning response, saved event and WebSocket message. |
| [0735. Count confirmed edits and live sends separately](adr/0735-issue-telemetry.md) | Verified on loopback | Configure HTTP limits and compare one saved edit with two completed sends. |
| [0800. Measure application builds by phase](adr/0800-application-build-phases.md) | Measured on arm64 macOS | Compare clean builds, unchanged sources and one edit. Check the program and replay failures after cache removal. |
| [0801. Compare WebSocket masking on the same byte ranges](adr/0801-websocket-mask.md) | Measured on arm64 macOS | Compare checked C, scalar C and a four-byte specialization with the same keys, payloads and tail bytes. |
| [0900. Lower the checked four-byte mask through MLIR](adr/0900-checked-mask-mlir.md) | Implemented for one checked call | Can the last vector read extend past a 16,385-byte payload? |
| [0901. Reuse an unchanged Darwin executable](adr/0901-unchanged-native-builds.md) | Implemented for arm64 macOS | When does rebuilding an unchanged WebSocket server skip Clang and ld? |
| [0902. Measure repeated arithmetic checks in the WebSocket server](adr/0902-websocket-checking.md) | Measured on arm64 macOS | Compare proof costs and replay a guarded grep edit that the faster path rejected. |
| [0903. Reduce proof work in the IPv6 parser](adr/0903-uri-cost.md) | Measured on arm64 macOS | Compare proof costs and accepted IPv6 hosts with the earlier parser. |
| [1000. Freeze ten tasks before comparing agent repairs](adr/1000-agent-tasks.md) | Implemented for the evaluation kit | How does the runner detect a leaked lease after a second request fails? |
| [1001. Share the comma rule for enum variants and match arms](adr/1001-language-audit.md) | Verified in both engines | Preserve the order of the issue tracker’s response headers with and without a final comma. |
| [1002. Show the owner of a live loan](adr/1002-loan-origins.md) | Implemented | Follow a saved scheduler slice back to the parameter in `claim`. |
| [1100. Keep only language primitives in the base](adr/1100-library-inventory.md) | Proposed | Which names require a compiler rule, and which can callers import from a package? |
| [1101. Ship Base64 as a core-only package](adr/1101-base64-package.md) | Implemented | Which bytes remain after the caller runs out of space? |
| [1102. Separate ordered byte ranges from store replay](adr/1102-ordered-bytes.md) | Verified with store replay | Move sorted lookup, insertion and deletion into a package. Only insertion requires an allocator. |
| [1103. Read a whole file through a locked package](adr/1103-file-reader-package.md) | Verified in both engines | Test short reads, growth refusal and cleanup with an independently installed caller. |
| [1104. Restore reviewed packages from a private directory](adr/1104-local-package-index.md) | Verified on macOS | Restore two Base64 versions and a session library, remove the index and run the relocated caller. |
| [1105. Ship byte field operations as a package](adr/1105-byte-fields.md) | External package | Check raw bytes, empty fields and borrowing across a package boundary. |
| [1106. Measure package bytes and linked code separately](adr/1106-package-footprint.md) | Verified on arm64 macOS | Compare archive bytes and linked code, then upgrade a relocated offline client. |
| [1107. Package the WebSocket handshake digest](adr/1107-handshake-digest.md) | Implemented | Why does the 60-byte challenge need two blocks? |
| [1200. Pair language rules with executable cases](adr/1200-language-reference.md) | Partial reference | Why can a conversion succeed when the runner rejects the same number as a status? |
| [1201. Check ownership at the transfer, the last use and the exit](adr/1201-ownership-conformance.md) | Verified on macOS | Detect reversed releases even when output and exit status stay the same. |
| [1202. Check effect declarations and directory grants separately](adr/1202-effect-conformance.md) | Executable reference | Check when a denied append consumes input and which root a replay reads. |
| [1203. Check imports from a separate package](adr/1203-module-conformance.md) | Executable reference | Move a package, change Base64 padding and verify the bytes in both engines. |
| [1204. Check the bytes the caller sees after join](adr/1204-worker-conformance.md) | Executable reference | Watch the parent after a refused start or failed join. |
| [1205. Check the cause and the work a failed call skips](adr/1205-error-conformance.md) | Checked | Compare the emitted CSV rows and rejected row across both engines. |
| [1206. Check grammar edits and the values operators produce](adr/1206-grammar-conformance.md) | Checked examples | Which calls run after regrouping a condition? |
| [1207. Check inference at the caller](adr/1207-type-conformance.md) | Checked | Test the issue writer and compare ordered bytes on both engines. |
| [1300. Lower checked scalar branches and calls through MLIR](adr/1300-checked-scalar-mlir.md) | Verified for scalar control flow | Compare signed choices and unsigned exit status guards with the interpreter and optimized C. |
| [1301. Lower the process argument count through MLIR](adr/1301-runtime-arguments.md) | Verified on arm64 macOS | Compare a live count with the full guard result to detect an error hidden by exit status 2. |
| [1302. Check the four-byte mask against bytewise XOR](adr/1302-mask-correspondence.md) | Proved for the model | Check all four key phases and catch a changed shuffle lane in compiled output. |
| [1303. Read guarded argument bytes through MLIR](adr/1303-argument-bytes.md) | Partial lowering | Read the first option byte and detect a changed branch before timing. |
| [1304. Lower a checked byte scan through MLIR](adr/1304-indexed-scan.md) | Paired comparison | Check each read against the loop guard and compare the selected offset in three engines. |
| [1305. Pass a borrowed byte range through MLIR calls](adr/1305-borrowed-slices.md) | Experimental | Can the next environment entry change a scan result? |

Earlier design sketches predate [required semicolons](adr/0062-parser-architecture.md).
Use [the matcher](../examples/line.alu) for runnable syntax and the checklist
for current coverage.

## Language research

How can a broken cursor update pass its own check? The
[Clippy and Dylint research](research/clippy-and-dylint.md) reproduces
a faulty check that conceals a bad assignment. It traces how Rust
lints locate both operands.

Can grep reuse the pattern while a match still borrows the input buffer?
The [Rust experiment](research/borrowing.md) tests four edits and measures
the cost of spelling out optional lifetimes. The [comparison of Hylo,
Austral and Cyclone](research/ownership-alternatives.md) traces the same
example under different rules for sharing and releasing storage.

Can the caller still use a file after a failed close? The
[Rust file cleanup research](research/file-close.md) examines why Rust's
library team declined `File::close` and when a caller can recover a resource.

Can grep still call a method after moving one field? The
[partial move research](research/partial-moves.md) compares what a reader
can tell from a destructuring pattern and a method signature.

Which field stays borrowed while grep prints a match? The
[lifetime syntax comparison](research/lifetime-syntax.md) tests a Rust
example and compares named lifetimes with direct field dependencies
in Alunan.

Can grep clear a buffer when only one branch borrows it? The
[conditional borrow experiment](research/conditional-borrows.md)
compares four designs and tests ten cases in Rust with and without
Polonius.

How much of the borrow checker can we reuse? The [Polonius
experiment](research/polonius.md) sends facts directly to the Rust
crate and tests which conflicts Alunan must identify itself.

How often does borrow checking need a general solver? The
[Rust constraint experiment](research/borrow-constraints.md) compares
three ways to check the same loans and grep offsets.

Can two different comparisons prove that a write is safe? The
[refinement experiment](research/refinement-borrows.md) checks
exclusive conditions, a shared boundary and reassigned inputs.

Can two mutable views into the same buffer coexist? The
[disjoint borrow experiment](research/disjoint-borrows.md) checks
individual bytes, adjacent ranges and empty slices.

What can a caller learn from two returned mutable slices? The
[split contract experiment](research/split-contracts.md) tests
separation, lengths and exact positions in the input.

Can a private helper save its callers a bounds check without repeating
its implementation in the signature? The [refinement inference
experiment](research/refinement-inference.md) changes `splitAt` and
checks which reads each policy can prove safe.

Where should a length error appear? The [contract experiment](research/contract-check.md)
checks a function and its callers against the same declaration.

Can grep match a line that contains invalid UTF-8? The
[strings and bytes research](research/strings-and-bytes.md) traces a
split character across reads, compares how Lean and Koka handle string
positions and tests two spellings of `café` in Rust, Swift and ripgrep.

Can grep free a line through the pattern arena? The
[allocator identity experiment](research/allocator-identity.md) tests
two arenas of the same type in Rust and examines Koka's heap effects.

Can a log writer overwrite a file outside its directory? The
[scoped I/O research](research/scoped-io.md) compares path globs,
directory handles and append permissions.

Can two log files share a path policy but come from different grants?
The [grant identity experiment](research/grant-identity.md) checks
which calls Rust rejects and compares optimized machine code.

Can a generic helper reuse a checked filename? The
[checked path experiment](research/checked-paths.md) compares a Rust
wrapper with refinement types and inspects the generated instructions.
The [two-scope model](research/scoped_paths.rs) tests whether identical
globs allow a name to cross policies.
The [topic library](research/policy_library.rs) tests user-defined
policies, aliases and when two guards can share one prefix check.

Can grep miss a match even when every read is safe? The
[refinement experiments](research/general-refinements.md) check the
matcher, its caller and the spelling of a log path in Dafny.

How far can the compiler get without handwritten proofs? The
[automatic refinement experiments](research/automatic-refinements.md)
test grep in Flux, measure rechecks and inspect a validator in Dafny.

Where does a failed write go? The
[compiler architecture research](research/compiler-architecture.md)
traces Mojo's lifetime checks and compares two error paths in Rust MIR.
It also examines how to pass handlers and which edits invalidate a check.

Where does one statement end? The [parser experiment](research/parser-architecture.md)
compares newline and semicolon rules, error recovery and the cost of
generating the parser.

Which Rust crates can store blocks and explain an error in the original
source? The [compiler data experiment](research/compiler-data.md) tests
typed indices, branch facts and diagnostic labels on the grep pilot.

Does editing the matcher require checking its callers again? The
[incremental compilation experiment](research/incremental-compilation.md)
compares Salsa's answers with a clean build after each edit.

Does a second check need a running compiler? The
[session experiment](research/compiler-sessions.md) times fresh commands,
disk snapshots and an open process. It also checks what happens when
that process stops responding.

How much does the backend matter for the byte loop? The
[native backend experiment](research/native-backends.md) compares C,
LLVM IR and Rust with two code generators. It measures compilation,
linking, scan speed and code size separately.

Could the WebSocket client apply a four-byte mask to 16 bytes at once?
The [Mojo and MLIR study](research/mojo-mlir.md) shows what Clang
already does with a specialized C loop. The [experiment](roadmap.md#evaluate-mlir-on-the-websocket-masking-loop)
would compare that loop with direct LLVM and staged MLIR in both peers.

Does a grep user need Clang? The [distribution experiment](research/compiler-distribution.md)
tests which tools are needed to build and run a program on macOS.

Can the compiler prove the last byte read and both increments safe?
The [indexing experiment](research/indexing.md) checks the source of
`matches` and seven edits without adding loop annotations.

Does naming a bound change what grep can read? The [alias experiment](research/refinement-aliases.md)
compares three contracts with their inline forms and tests what happens
when the caller and the alias use the same name.

Can a caller prove that a copy fits without computing a minimum?
The [pure function experiment](research/pure-functions.md) varies the
contract on `min` and inspects the generated code.

Can grep run forever while every byte access stays in bounds?
The [termination experiments](research/termination.md) check both
matcher loops and compare a finite chunk with a stream of reads.

Does catching a panic let grep release its buffer? The [Rust panic
experiment](research/panics.md) traces the explicit release and the
destructor under both panic strategies.

Where can grep recover without losing an unfinished line? The
[panic recovery experiment](research/panic-recovery.md) compares four
paths through the pilot with approaches from research languages.

Can a function return its buffer on success and free it on error?
The [Zig and C11 experiments](research/typed-raise.md) test error-only
cleanup and distinguish pattern errors from panics.

What does `mixed()?` do if the call can raise and return `Err`?
The [propagation experiment](research/complexity/propagation.py)
checks two readings against the same signatures.

Can grep still grow a buffer after scheduling its release? The
[`defer` experiment](research/complexity/defer.py) parses the pilot and
tests branches, loop iterations, early exits and conflicting moves.

## Development plan

For the [smallest path to the pilot](complexity-audit.md#smallest-implementation-sequence),
start with the two functions below. The callback, suspension and trait
experiments can run separately from the work on the full grep pilot.

### 1. Check one line in memory

The compiler parses [`matches` and `report`](../examples/line.alu) and
checks and interprets the [same typed graph](adr/0036-compiler-architecture.md).
The [tests](../src/adr_0036_compiler_architecture/tests.rs) trace
`Output` through a helper and check that [`?` skips the second write](adr/0009-recoverable-errors.md)
when the first fails. The [allocation tests](../src/adr_0004_allocation/tests.rs)
check the effects of generic helpers and stateful handlers.

The [handler tests](../src/adr_0001_typed_effects/tests.rs) run the
matcher with a failure supplied in Alunan. They also verify that nested
handlers preserve the effects their methods need. The [collector](../examples/capture.alu)
borrows a buffer and a counter, then checks every captured byte in Alunan.

Next, try a callback that counts or prints matches. This tests whether one search
loop can preserve the effect guarantees of different callers. Use a callback
that [may suspend](adr/0005-suspension.md) to check that the compiler catches
an unexpected suspension before we build a scheduler. Then check that a
[line number handler](adr/0006-traits-and-effects.md) can work with two
different matcher types.

### 2. Implement a grep command

[Streaming grep](../examples/stream.alu) now controls the read loop.
The [input tests](../src/adr_0064_streaming_input/tests.rs) split matches
across reads and inject I/O errors. The matcher uses an
[explicit allocator](adr/0004-allocation.md#runnable-prototype) for partial
lines. The [cleanup tests](../src/adr_0014_explicit_cleanup.rs) check
early exits and competing moves.

Next, move argument validation and diagnostics into Alunan. Repeat
[the grep cases](grep.md) with the full pilot.
Compare retaining the original storage with copying the match into a
caller-provided buffer. Measure bytes copied and allocation requests separately.

### 3. Test the editing workflow

Before each edit, give the agent only the source and text search. Ask it
to locate the relevant function and predict what the change will affect.
Record which declarations it follows and any behavior it misses. Check
the predictions against the compiler and behavior tests.

Give an agent the same search program and three independent tasks. Change
substring matching to prefix matching, add line numbers and repair an
undeclared output effect while keeping the matcher pure. Use the same model,
examples and attempt budget for each candidate syntax. Record first attempts
that pass the behavior tests, repair attempts and unrelated edits. Review the
diffs for changes that weaken the requested guarantees.

### 4. Check what the compiler can reuse

Renaming the matcher preserves [definition addresses](adr/0002-definition-identity.md).
Changing it to match only prefixes changes five of the six addresses in grep.
The compiler reuses the interpreter for [compile-time calls](adr/0003-compile-time-evaluation.md).
Run `target/debug/alunan check tests/programs/comptime.alu --trace` twice
to see when it reuses the [embedded match](../tests/programs/comptime.alu).
Run `cargo test --locked -- definition_addresses comptime` to compare edits
against fresh builds.

Performance verification remains open. Count the functions rechecked and
reevaluated after each edit. Time both paths. [Rust's compiler guide](https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation-in-detail.html)
explains why hashing can cost more than repeating the work.

### 5. Compile and measure the native pilot

Start on arm64 macOS. [Emit C11 and invoke Clang](adr/0039-native-backend.md).
Check native behavior against the interpreter. Compare equivalent Rust and
Go programs on the same machine and input. Record the toolchain versions,
flags, linking mode and input size. Verify output and exit status before
comparing performance.

| Goal | Measurement |
| --- | --- |
| Rust runtime performance | Compare elapsed time for the command and bytes per second for matching in memory. |
| Go build speed | Compare clean builds, unchanged builds and time until the edited command runs after the prefix edit. Include linking. |
| Predictable allocation | Count allocation requests and peak live bytes on short lines and on a line larger than the read buffer. |
| Small artifacts | Measure stripped executable bytes, required shared libraries and local build cache bytes separately. |

[Blood's search benchmarks](https://blood-lang.org/bgrep) give an example
of checking output before timing. Use ripgrep as a reference for the whole
command. Use the same search algorithm in the Rust and Alunan versions to
isolate the cost of the language implementation. Set numerical targets after
collecting the baselines.
