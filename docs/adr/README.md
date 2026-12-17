# Decisions by layer

Start with the question you need to answer. For example, why can a
driver acknowledge an event without getting a second owner of SPI0?

| Question | Where to look |
| --- | --- |
| What must hold for every program? | [Language guarantees](#language-guarantees). An exclusive loan prevents a second mutable borrow. |
| What can a caller request? | [Library contracts](#library-contracts). The driver receives a configured endpoint with specific operations. |
| What must be true of this machine? | [Platform requirements](#platform-requirements). The provider identifies aliases and supplies the acknowledgement sequence. |
| How does the toolchain check or implement a rule? | [Compiler and tooling](#compiler-and-tooling). Loan analysis tracks conflicting accesses. |

The [chronological index](../README.md#architecture-decision-records)
lists each record's status. A proposed interface can exercise an accepted
language rule. Acceptance of that rule leaves the interface open.
The [language completeness audit](../language-completeness.md)
tracks implementation evidence, conflicts and release checks.
The [hardware review](reviews/hardware.md) traces the example
interfaces to their language and provider requirements.

The [Rust support series](0090_rust_support/README.md) groups related
records in one folder named after its first decision.

Each record appears below under its main question. Keep numbered files
at stable paths. The [compiler](../../src/main.rs) includes some of them
directly. For a proposal that crosses layers, state its primary scope
after the status, identify the assumptions it makes about other layers
and say who can verify them. Give an unresolved language requirement
a hardware-independent example before adopting it as a general rule.

## Language guarantees

### Names, expressions and matching

* [0002. Definition identity](0002-definition-identity.md)
* [0003. Compile-time evaluation](0003-compile-time-evaluation.md)
* [0010. Unused return values](0010-discard.md)
* [0016. Typed blocks](0016-typed-blocks.md)
* [0017. Union types](0017-union-types.md)
* [0020. Pattern matching](0020-pattern-matching.md)
* [0021. Typed remainders](0021-typed-remainders.md)
* [0067. Modules](0067-modules.md)
* [0117. Signed record results](0117-signed-record-results.md)
* [0131. Borrowed record results](0131-borrowed-record-results.md)
* [0122. Signed command results](0122-signed-status.md)
* [0127. Fieldless enums](0127-fieldless-enums.md)
* [0129. Enum methods](0129-enum-methods.md)
* [0163. Return structs and fieldless enums from trait methods](0163-trait-values.md)
* [0164. Borrow a slice of Copy structs](0164-record-slices.md)
* [0225. Match integers by value and range](0225-numeric-match.md)
* [0228. Shorten same-name fields and allow trailing commas in signatures and calls](0228-syntax-conveniences.md)
* [0300. Specialize records and functions at compile time](0300-ordinary-type-parameters.md)
* [0301. Fold a borrowed slice of Copy records](0301-copy-record-slices.md)

### Ownership and cleanup

* [0011. Memory safety](0011-memory-safety.md)
* [0012. Ownership](0012-ownership.md)
* [0013. Moves and copies](0013-moves-and-copies.md)
* [0014. Explicit cleanup](0014-explicit-cleanup.md)
* [0216. Track two allocator parameters on an owned record](0216-record-allocators.md)
* [0015. Chained cleanup](0015-chained-cleanup.md)
* [0018. Work and cleanup results](0018-finish.md)
* [0019. Ownership after cleanup](0019-cleanup-ownership.md)
* [0022. Receiver fields](0022-receiver-fields.md)
* [0023. Mixed field borrows](0023-mixed-field-borrows.md)
* [0024. Permission aliases and lifetimes](0024-permission-aliases.md)
* [0051. Cleanup on failure](0051-error-cleanup.md)
* [0052. Cleanup on scope exit](0052-defer.md)
* [0287. Defer a record release with two allocators](0287-deferred-record-release.md)
* [0289. Count releases across finite buffer histories](0289-buffer-histories.md)
* [0093. Foreign types and ownership](0090_rust_support/0093-types-and-ownership.md)
* [0132. Rust owners](0132-rust-owners.md)

### Borrowing and proofs

* [0032. Compile-time enforcement](0032-compile-time-enforcement.md)
* [0034. General refinements](0034-general-refinements.md)
* [0041. Indexing and arithmetic](0041-indexing-and-arithmetic.md)
* [0042. Reusable indices](0042-reusable-indices.md)
* [0043. Refinement aliases](0043-refinement-aliases.md)
* [0158. Preserve count bounds across trait calls](0158-trait-result-bounds.md)
* [0053. Conditional borrows](0053-conditional-borrows.md)
* [0054. Borrow conditions](0054-borrow-conditions.md)
* [0055. Disjoint byte borrows](0055-disjoint-borrows.md)
* [0056. Mutable slice results](0056-slice-results.md)
* [0080. Callback lifetimes](0080-callback-lifetimes.md)
* [0088. Bound callbacks](0088-bound-callbacks.md)
* [0155. Borrow a record in a scoped callback](0155-bound-records.md)
* [0097. Foreign callbacks and concurrency](0090_rust_support/0097-callbacks-and-concurrency.md)
* [0134. Rust visitors](0134-rust-visitors.md)
* [0114. Unsigned bits](0114-unsigned-bits.md)
* [0156. Prove a divisor is nonzero before dividing](0156-unsigned-division.md)
* [0166. Prove each unsigned product fits](0166-unsigned-products.md)
* [0414. Convert a bounded usize to Int](0414-checked-int-conversion.md)
* [0115. Mutable slice lengths](0115-mutable-slice-lengths.md)

### Effects and handlers

* [0001. Typed effects](0001-typed-effects.md)
* [0004. Allocation](0004-allocation.md)
* [0005. Suspension](0005-suspension.md)
* [0284. Mark calls that may suspend in Vim](0284-suspension-sites.md)
* [0340. Run named Boolean assertions in Alunan packages](0340-package-tests.md)
* [0350. Format Alunan source without changing tokens](0350-source-formatting.md)
* [0006. Traits and effects](0006-traits-and-effects.md)
* [0007. Explicit effects](0007-explicit-effects.md)
* [0044. Pure functions in types](0044-pure-functions.md)
* [0063. Stateful handlers](0063-stateful-handlers.md)
* [0079. Trait method effects](0079-trait-method-effects.md)
* [0084. Trait effect bounds](0084-trait-effect-bounds.md)
* [0081. Execution restrictions](0081-execution-restrictions.md)
* [0082. Scoped parallelism](0082-scoped-parallelism.md)
* [0090. Foreign interfaces and trusted execution](0090_rust_support/0090-foreign-interfaces.md)
* [0094. Foreign effects](0090_rust_support/0094-foreign-effects.md)

### Authority and resource identity

* [0027. Allocator identity](0027-allocator-identity.md)
* [0028. Resource effects](0028-resource-effects.md)
* [0030. Generic scopes](0030-generic-scopes.md)
* [0031. Grant identity](0031-grant-identity.md)
* [0283. Keep two file grants through an owned record](0283-record-grants.md)
* [0066. Resource restrictions](0066-resource-restrictions.md)

### Results and control flow

* [0009. Recoverable errors](0009-recoverable-errors.md)
* [0160. Use a fieldless enum value as an error cause](0160-enum-causes.md)
* [0159. Preserve a transfer count and its cause in a wrapper](0159-wrapped-transfers.md)
* [0165. Keep a fieldless enum inside a wrapped error](0165-nested-enum-fields.md)
* [0045. Termination](0045-termination.md)
* [0152. Check stream progress through helper calls](0152-stream-helpers.md)
* [0046. No normal return](0046-never.md)
* [0047. Process termination](0047-abort.md)
* [0048. Panic recovery](0048-panic-recovery.md)
* [0049. Typed raises](0049-typed-raise.md)
* [0050. Explicit propagation](0050-explicit-propagation.md)
* [0095. Foreign failure and cleanup](0090_rust_support/0095-failure-and-cleanup.md)
* [0288. Import a Rust function that returns an optional byte](0288-rust-optional-byte.md)
* [0128. Rust error codes](0128-rust-error-codes.md)
* [0224. Iterate by calling a named cursor's next method](0224-iterators.md)
* [0226. Allow `else if` and inspect a borrowed Result or Option with `if let`](0226-conditionals.md)
* [0227. Bind a payload with let-else when failure leaves the block](0227-let-else.md)
* [0255. Inspect a named Option with if let](0255-borrowed-option-conditions.md)

## Library contracts

### Bytes and storage

* [0025. Bytes and text](0025-bytes-and-text.md)
* [0161. Validate UTF-8 across fragments](0161-utf8-prefix.md)
* [0167. Check WebSocket addresses and protocol selection](0167-websocket-upgrades.md)
* [0026. Owned strings](0026-owned-strings.md)

### Scoped access and I/O

* [0029. Scoped file I/O](0029-scoped-io.md)
* [0610. Read a stored value without moving the file cursor](0610-positioned-file-reads.md)
* [0033. Checked paths](0033-checked-paths.md)
* [0286. Prove a path from the bytes written into a caller's array](0286-assembled-paths.md)
* [0035. Library policies](0035-library-policies.md)
* [0064. Streaming input](0064-streaming-input.md)
* [0083. Scoped streams](0083-scoped-streams.md)
* [0089. Connection scheduling](0089-connection-scheduling.md)
* [0116. TCP transfer errors](0116-tcp-transfer-errors.md)
* [0123. Transfer cancellation](0123-transfer-cancellation.md)
* [0126. TCP scope results](0126-tcp-scope-results.md)
* [0145. Keep the visitor's result type across TCP cleanup](0145-typed-tcp-results.md)
* [0147. Open an outbound socket inside a connection task](0147-outbound-task-streams.md)
* [0149. Bind each native TCP grant to one address family](0149-numeric-tcp-grants.md)
* [0150. Grant name lookup separately from TCP access](0150-resolved-tcp.md)
* [0502. Check the requested authority before DNS lookup](0502-tcp-authority.md)
* [0151. Share a read deadline across a TCP exchange](0151-tcp-read-deadlines.md)
* [0172. Stop a TCP read at the first delimiter](0172-delimited-reads.md)
* [0173. Supervise one child until it exits](0173-supervised-child.md)
* [0402. Run a granted tool and capture both streams](0402-granted-tools.md)
* [0406. Run two granted tools on the launch thread](0406-tool-pair.md)
* [0174. List a granted directory in caller storage](0174-directory-listing.md)
* [0175. Report whether file replacement took effect](0175-file-publication.md)
* [0176. Read one file from a WASI 0.2 preopen](0176-wasi-input.md)
* [0178. Consume a buffer in a joined worker scope](0178-worker-buffer.md)
* [0189. Walk two directory levels under explicit grants](0189-directory-walk.md)
* [0320. Visit one path at a time under a directory grant](0320-recursive-directory-walk.md)
* [0330. Search explicit files and stdin for literal bytes](0330-literal-search.md)
* [0331. Search a directory in path order](0331-recursive-search.md)
* [0332. Select recursive search inputs before opening files](0332-recursive-selection.md)
* [0333. Match complete lines on scoped workers](0333-parallel-search.md)
* [0370. Stream search results as JSON Lines or colored text](0370-search-output.md)
* [0371. Filter one search entry at a time](0371-search-filters.md)
* [0205. Transfer one read-only file over a private socket pair](0205-read-only-descriptor-transfer.md)
* [0213. Lend a buffer to one worker until join](0213-mutable-worker-loan.md)
* [0237. Split one buffer loan between two joined workers](0237-split-worker-loan.md)
* [0279. Divide one buffer loan among a chosen number of workers](0279-partition-worker-loan.md)
* [0285. Lend records to workers at caller-chosen offsets](0285-worker-cuts.md)
* [0310. Borrow search fields and render matches into caller storage](0310-search-bytes.md)
* [0380. Grow a sequence of record values](0380-typed-sequences.md)
* [0381. Replace one record in a sequence](0381-sequence-assignment.md)
* [0219. Read a byte from a granted shared segment](0219-read-only-shared-memory.md)
* [0223. Keep the event byte borrowed through DMA cancellation](0223-scoped-event-dma.md)
* [0153. Share a write deadline across a TCP frame](0153-tcp-write-deadlines.md)
* [0157. Share a read deadline across WebSocket fragments](0157-websocket-message-deadlines.md)
* [0168. Leave room for outbound sockets when accepting a connection](0168-tcp-admission.md)
* [0118. Clock domains](0118-clock-domains.md)
* [0119. Stream failures](0119-stream-failures.md)
* [0125. Standard error](0125-standard-error.md)
* [0170. Bind standard streams before opening files or sockets](0170-inherited-streams.md)
* [0171. Let a connection wait for output space](0171-task-output.md)
* [0120. Managed directories](0120-managed-directories.md)
* [0085. Directory launch](0085-directory-launch.md)
* [0121. Directory inputs](0121-directory-inputs.md)

### Program composition

* [0070. Core by default](0070-core-by-default.md)
* [1100. Keep only language primitives in the base](1100-library-inventory.md)
* [0073. Application composition](0073-application-composition.md)
* [0400. Decode task manifests as byte ranges](0400-task-manifests.md)
* [0401. Claim a task only after its prerequisites succeed](0401-task-graph.md)
* [0403. Return a payload enum in Ok](0403-payload-enum-results.md)
* [0404. Validate the whole manifest before printing a plan](0404-task-planning.md)
* [0405. Identify a task by its declared fields and observed inputs](0405-task-keys.md)
* [0407. Prepare a declared command before launch](0407-task-command.md)
* [0409. Observe declared files under separate project and tool grants](0409-task-inputs.md)
* [0410. Invalidate the previous success before running a task](0410-task-cache.md)
* [0411. Run the package build from the validated task graph](0411-task-execution.md)
* [0412. Run two ready tasks together](0412-parallel-tasks.md)
* [0413. Reuse a task after verifying its inputs and outputs](0413-incremental-tasks.md)
* [0415. Index task names and dependencies before preview](0415-task-index.md)
* [0500. Stop at the end of one HTTP/1.1 response](0500-http-response-framing.md)
* [0501. Stream HTTP bytes and validate issues before writing CSV](0501-fetch.md)
* [0503. Follow HTTP redirects only within the requested origin](0503-fetch-redirects.md)
* [0504. Stream one HTTP PUT from stdin](0504-streaming-put.md)
* [0505. Pipeline a bounded batch on one checked connection](0505-batch.md)
* [0510. Decode one issue at a time into caller storage](0510-document-records.md)
* [0511. Return a record or the end of input](0511-record-payloads.md)
* [0520. Keep TCP in Alunan and use Rust for TLS records](0520-rust-tls-client.md)
* [0521. Test an optional native TLS record provider](0521-native-tls-records.md)
* [0522. Keep the static TLS provider outside Alunan](0522-static-tls-provider.md)
* [0523. Verify TLS peers without directory or environment access](0523-tls-client-inputs.md)
* [0600. Commit one batch of store operations per log frame](0600-store-log.md)
* [0620. Check the log before appending one transaction](0620-store-commit.md)
* [0630. Rebuild an ordered index over complete log transactions](0630-store-index.md)
* [0640. Check recovery against the running log reader](0640-store-recovery.md)
* [0650. Publish one checked store generation](0650-store-publication.md)
* [0660. Check live keys and values before replacing the store](0660-store-compaction.md)
* [0670. Read an indexed value from one open store generation](0670-store-query.md)
* [0710. Commit each issue edit and its event together](0710-issue-storage.md)
* [0720. Require a version before dispatching an issue edit](0720-issue-routes.md)
* [0730. Read one issue request per connection](0730-issue-http.md)
* [0731. Use one committed edit for the reply and the event](0731-issue-service.md)
* [0732. Issue two temporary roles for a local tracker](0732-issue-sessions.md)

### Hardware libraries

* [0075. Hardware packages](0075-hardware-packages.md)
* [0076. Portable hardware interfaces](0076-portable-hardware-interfaces.md)
* [0078. Interrupts and concurrency](0078-interrupts-and-concurrency.md)
* [0086. Virtual board](0086-virtual-board.md)
* [0124. Device loans](0124-device-loans.md)

## Platform requirements

### Targets and launch

* [0069. Compilation targets](0069-compilation-targets.md)
* [0071. Host environments](0071-host-environments.md)
* [0087. WASI commands](0087-wasi-commands.md)
* [0209. Await the WASI 0.3 file read result](0209-wasi-file-stream.md)
* [0221. Read a fixed-size reply from one WASI TCP peer](0221-wasi-loopback.md)
* [0238. Exchange a fixed reply over WASI 0.3.3 TCP streams](0238-wasi-loopback-streams.md)
* [0282. Enforce the loopback grant in the WASI host](0282-wasi-loopback-host.md)
* [0072. Program entry points](0072-program-entry-points.md)

### Trusted operations

* [0074. Trusted declarations](0074-trusted-declarations.md)
* [0077. Register access](0077-register-access.md)
* [0098. Rust build execution](0090_rust_support/0098-build-execution.md)
* [0130. Rust system allocator](0130-rust-system-allocator.md)
* [0179. Admit Rust std for a native executable](0179-native-rust-std.md)
* [0232. Grant native entropy to one Rust std crate](0232-rust-native-entropy.md)
* [0251. Grant native entropy to one locked Rust dependency graph](0251-rust-entropy-graph.md)
* [0258. Pin local Rust inputs for native entropy](0258-rust-entropy-sources.md)
* [0360. Compile a caller's byte regex once](0360-rust-byte-patterns.md)
* [0361. Share a compiled regex across streamed inputs](0361-streaming-regex-search.md)
* [0267. Restrict compile-time environment reads in local Rust libraries](0267-rust-entropy-environment.md)

## Compiler and tooling

### Design priorities

* [0000. First compiler](0000-first-compiler.md)
* [0008. Source readability](0008-source-readability.md)
* [0058. Tooling defaults](0058-tooling-defaults.md)

### Compiler architecture

* [0036. Compiler architecture](0036-compiler-architecture.md)
* [0037. Incremental compilation](0037-incremental-compilation.md)
* [0038. Cache lifetime](0038-cache-lifetime.md)
* [0039. Native backend](0039-native-backend.md)
* [0254. Test staged MLIR lowering on checked byte loops](0254-mlir-backend.md)
* [0059. Compiler data](0059-compiler-data.md)
* [0060. Loan analysis](0060-loan-analysis.md)
* [0061. Constraint checking](0061-constraint-checking.md)
* [0177. Bound solver work per function](0177-proof-work.md)
* [0062. Parser architecture](0062-parser-architecture.md)
* [0092. Rust API discovery and generated bindings](0090_rust_support/0092-binding-generation.md)
* [0096. Rust generic calls](0090_rust_support/0096-generic-calls.md)
* [0133. Rust generic imports](0133-rust-generic-imports.md)

### Distribution and packages

* [0040. Compiler distribution](0040-compiler-distribution.md)
* [0068. Packages](0068-packages.md)
* [0217. Pin vendored Alunan source in the package lock](0217-vendored-sources.md)
* [0162. Find the same workspace lock from every member](0162-workspace-membership.md)
* [0154. Verify every selected binary before installation](0154-package-build-outputs.md)
* [0169. Keep executables out of package inputs](0169-build-inputs.md)
* [0091. Rust crate dependencies and Cargo](0090_rust_support/0091-cargo-integration.md)

### Feedback for authors

* [0057. Contract diagnostics](0057-contract-diagnostics.md)
* [0700. Report compiler errors at original source ranges](0700-check-diagnostics.md)
* [0701. Show diagnostics for a saved Alunan file in Vim](0701-saved-diagnostics.md)
* [0800. Measure application builds by phase](0800-application-build-phases.md)
* [0801. Compare WebSocket masking on the same byte ranges](0801-websocket-mask.md)
* [0900. Lower the checked four-byte mask through MLIR](0900-checked-mask-mlir.md)
* [1000. Freeze ten tasks before comparing agent repairs](1000-agent-tasks.md)
* [0065. Contract narrowing](0065-contract-narrowing.md)
* [0229. Run built-in and project lints on checked Alunan source](0229-extensible-lints.md)
* [0231. Warn when a copied operand hides a mistake](0231-default-lints.md)
* [0246. Run reviewed project rules on checked discards](0246-project-lint-rules.md)

### [Formal verification](0100_formal_verification/README.md)

* [0100. Formal verification and trust](0100_formal_verification/0100-verification.md)
* [0101. Executable semantics of checked IR](0100_formal_verification/0101-semantics.md)
* [0102. Lean extraction](0100_formal_verification/0102-lean.md)
* [0135. Export a checked function to Lean](0135-checked-lean-export.md)
* [0136. Trace requests and propagate errors in Lean](0136-lean-requests.md)
* [0137. Matcher totality](0137-matcher-totality.md)
* [0103. Proof obligations and automatic discharge](0100_formal_verification/0103-obligations.md)
* [0180. Prove totality for a checked function](0180-automatic-totality.md)
* [0184. Generate induction proofs for counting loops](0184-counted-loops.md)
* [0188. Compose proofs for nested counting loops](0188-nested-induction.md)
* [0190. Prove consecutive loops from the state at each exit](0190-consecutive-loops.md)
* [0192. Keep suspended callers in loop proofs](0192-loop-callers.md)
* [0195. Prove a sequence of calls to counting loops](0195-repeated-loop-calls.md)
* [0199. Prove conditional calls to counting loops](0199-conditional-loop-calls.md)
* [0200. Prove countdowns and reverse byte searches](0200-descending-loops.md)
* [0201. Prove progress by distance to a target](0201-distance-to-target.md)
* [0208. Prove progress with a sum of counters](0208-counter-sums.md)
* [0210. Prove progress when a counter resets](0210-lexicographic-descent.md)
* [0215. Prove totality for nested byte searches](0215-byte-search-totality.md)
* [0233. Prove early returns before a loop](0233-entry-guards.md)
* [0243. Prove branches in a byte search update](0243-inner-update-branches.md)
* [0252. Prove a break in a nested byte search](0252-nested-search-break.md)
* [0264. Prove a shared decision once in a byte search](0264-shared-search-decisions.md)
* [0269. Prove totality for a mutable word receiver](0269-usize-receiver-totality.md)
* [0271. Prove totality for a bounded cursor scan](0271-finite-cursor-scan.md)
* [0273. Prove a cursor scan by induction on the restored count](0273-cursor-induction.md)
* [0278. Split on the cursor guard during induction](0278-guarded-cursor-induction.md)
* [0281. Check both byte returns during cursor induction](0281-cursor-byte-paths.md)
* [0104. State machine extraction](0100_formal_verification/0104-machines.md)
* [0181. Extract every step of a checked function](0181-machine-paths.md)
* [0185. Account for installed operations across the graph](0185-operation-selectors.md)
* [0191. Record writes to fixed byte arrays in the executing frame](0191-local-byte-arrays.md)
* [0196. Transfer whole arrays through internal Lean calls](0196-mutable-call-loans.md)
* [0197. Preserve neighboring bytes across mutable slice calls](0197-mutable-ranges.md)
* [0408. Check the task state at cancellation and completion](0408-task-machine.md)
* [0416. Check which task can start after failure or cancellation](0416-task-eligibility.md)
* [0198. Check the caller's bytes after a read handler replies](0198-mutable-handler-input.md)
* [0202. Check the read count against the borrowed range](0202-read-count.md)
* [0206. Carry handler state between reads](0206-handler-captures.md)
* [0218. Trace stream buffer growth and cleanup](0218-stream-buffer-growth.md)
* [0234. Trace partial writes in writeAll](0234-partial-writes.md)
* [0240. Trace suspension in writeAllWhenReady](0240-write-all-when-ready.md)
* [0250. Check two suspended writers at different offsets](0250-two-suspended-writers.md)
* [0260. Follow a fallible byte cursor through the Lean machine](0260-fallible-cursor-machine.md)
* [0265. Check that a second pull after EOF skips Input.read](0265-reader-eof.md)
* [0270. Check cleanup and output across a fallible scan](0270-scan-cleanup.md)
* [0272. Check overlapping byte views in a lending cursor](0272-lending-cursor.md)
* [0276. Check both returns from a lending cursor reborrow](0276-lending-cursor-reborrow.md)
* [0280. Check the original lending cursor caller](0280-lending-cursor-caller.md)
* [0105. Abstraction and refinement proofs](0100_formal_verification/0105-refinement.md)
* [0182. Check two suspended WebSocket connections against the fragment model](0182-native-dispatch.md)
* [0186. Check a fresh WebSocket session in a reused slot](0186-slot-reuse.md)
* [0193. Check native admission counts against worker reservations](0193-admission-accounting.md)
* [0203. Check each worker's trace against the proposed admission order](0203-worker-traces.md)
* [0207. Check the compiler's admission counter operations](0207-admission-atomics.md)
* [0212. Prove admission capacity for every finite worker schedule](0212-capacity-conservation.md)
* [0214. Check storage across WebSocket admissions and retirements](0214-live-dispatch-storage.md)
* [0222. Check which dispatcher branches return a reservation](0222-admission-returns.md)
* [0235. Check consecutive fragmented messages on one admission](0235-consecutive-fragment-sequences.md)
* [0245. Check UTF-8 progress across live WebSocket fragments](0245-split-utf8-dispatch.md)
* [0253. Check split UTF-8 across workers and slot reuse](0253-split-utf8-slot-reuse.md)
* [0262. Check both workers under the production listener policy](0262-replacement-listener.md)
* [0266. Allow other peers to act before the replacement's first frame](0266-replacement-first-frame.md)
* [0268. Allow peer progress between retirement and replacement admission](0268-replacement-lifetime.md)
* [0274. Check WebSocket lengths across slot reuse](0274-extended-dispatch-lengths.md)
* [0139. Report refinement](0139-report-refinement.md)
* [0106. Formal models of effects and handlers](0100_formal_verification/0106-effects.md)
* [0107. Veil protocol verification](0100_formal_verification/0107-veil.md)
* [0108. Scheduling, crashes and recovery](0100_formal_verification/0108-concurrency.md)
* [0138. Retry model](0138-retry-model.md)
* [0109. Safety, liveness and fairness](0100_formal_verification/0109-progress.md)
* [0110. Verification packages and invalidation](0100_formal_verification/0110-packages.md)
* [0111. Verification results and trace replay](0100_formal_verification/0111-diagnostics.md)
* [0140. Required Lean proofs](0140-required-lean-proofs.md)
* [0112. Proof and state machine views](0100_formal_verification/0112-views.md)
* [0146. Trace a claim to its proof or model](0146-evidence-graphs.md)
* [0141. Run and replay finite Veil checks](0141-finite-models.md)
* [0142. Replay finite traces against a borrowed TCP stream](0142-stream-replay.md)
* [0143. Require TCP replay and check interrupted transfers](0143-stream-interruptions.md)
* [0148. Replay every reachable TCP model transition](0148-tcp-transition-coverage.md)
* [0144. Check eventual completion and replay starvation](0144-progress.md)
* [0113. Rust dependencies in formal proofs](0100_formal_verification/0113-rust.md)
* [0183. Check the Rust checksum at the Alunan call](0183-rust-checksum-proof.md)
* [0187. Check the checksum loan against one allocation](0187-checksum-loan.md)
* [0194. Check the slice selected by the Alunan checksum caller](0194-checksum-window.md)
* [0204. Check a second checksum after the first loan ends](0204-checksum-reuse.md)
* [0211. Check each checksum answer against its call](0211-checksum-answers.md)
* [0220. Check the stack loan in the compiled checksum caller](0220-native-checksum-caller.md)
* [0236. Check the compiled checksum caller for every byte](0236-checksum-byte-arguments.md)
* [0263. Check how the extracted checksum uses the loan](0263-checksum-pointer-uses.md)
* [0275. Observe both loans to the linked checksum](0275-linked-checksum-loans.md)
