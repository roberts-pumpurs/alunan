# Language completeness audit

## Current implementation

The [original audit](#original-audit) below records the starting point
at `f0d94d7`. Keep its counts and verdict tied to that revision. This
section records the subsequent compiler and library work. A supported
subset leaves the rest of a proposal open.

| Decisions | Implemented and exercised | Boundary |
| --- | --- | --- |
| 0065, 0066 | [Narrowing](../src/adr_0065_contract_narrowing.rs) checks candidate effect edits in memory. [Directory tests](../tests/packages.rs) cover read and append grants, exact names, wrong modes, symlinks and launch refusal. | Candidates cover the selected program. The checker leaves parameter types alone. |
| 0067, 0068 | [Modules](../src/adr_0067_modules.rs) resolve explicit files, inline modules, [block imports and separate type and value names](adr/0067-modules.md#block-imports-and-namespaces), visibility, aliases, globs and re-exports. The checker enforces [member visibility and public contracts](adr/0067-modules.md#prototype-evidence). An implementation needs a local trait or struct even through an alias. [Packages](../src/adr_0068_packages.rs) resolve workspace members and local dependencies with a versioned lock. [Workspace discovery](adr/0162-workspace-membership.md) checks every member for conflicting membership before selection. | The lock selects paths. Edits to those paths are live. There is no registry fetch. |
| 0069, 0070 | [Target selection](../src/adr_0069_compilation_targets.rs) determines word size, arithmetic proofs and build output. Both standalone and packaged sources [start with core](adr/0070-core-by-default.md#prototype-evidence). | The CLI builds one target per invocation. `alunan targets` checks PATH. Build checks the toolchain. |
| 0071, 0072, 0074 | Standalone and packaged binaries use [one root main](adr/0072-program-entry-points.md#prototype-evidence). Check, build and run validate its signature and target. [Provider admission](../src/adr_0074_trusted_declarations.rs) checks a revision, target and content digest. Use `explain --host` to trace requests. | The compiler ships the admitted providers. A package cannot add a foreign binding. Startup lends board devices. It cannot transfer an owned peripheral. |
| 0063, 0073, 0075, 0076 | [Weather](../examples/weather/README.md) lends [records to handlers](adr/0063-stateful-handlers.md#borrowing-a-record). The [sensor and lamp drivers](../examples/weather/station/src/lib.alu) need no host effects in simulation. On Chip A they require ProbeRead, ProbeWrite and LampWrite. The [GPIO test](adr/0076-portable-hardware-interfaces.md#gpio-evidence) distinguishes the output latch from the sampled level. | Captured records exclude views and owned resources. Chip A has one fixed instance per service and no lamp readback. General peripheral ownership and physical alias analysis remain open. |
| 0077, 0078 | [Virtual board](adr/0086-virtual-board.md) checks linked ARM startup, register accesses, acknowledgement mask, stack budget and a scoped callback on IRQ0. | No physical interrupt, DMA or nested interrupt guarantee. |
| 0079, 0080, 0081 | [Trait effect bounds](adr/0084-trait-effect-bounds.md), [fresh reborrows](../tests/fresh.alu) and [execution restrictions](../src/adr_0081_execution_restrictions.rs) run in the checker. | Independent fixed sets per method and [multiple receivers](../tests/duplex.alu). Callbacks use named functions. No general closure storage. |
| 0082, 0083 | [WebSocket peers](../examples/websocket/README.md) use joined workers, scoped TCP, counted transfers, random masks, control frames and bounded message storage. | Plain TCP over IPv4 or IPv6. Each worker can serve up to 32 simultaneous connections within the process descriptor budget. No general shared-memory task API. |
| 0087 | [WASI commands](adr/0087-wasi-commands.md) run on 0.2.12 and 0.3.3. The compiler checks the linked component's imports and command export before installation. | Both profiles support streams, clocks, entropy, a preopened file and [loopback TCP](adr/0238-wasi-loopback-streams.md). The adapter checks the exact peer. |
| 0088, 0089 | [Bound callbacks](adr/0088-bound-callbacks.md) keep local byte views borrowed through the enclosing call. [Nested outbound calls](adr/0083-scoped-streams.md#nested-outbound-calls) keep separate socket buffers. The compiler reports separate thread and task bounds. | A connection callback cannot start another listener loop. The native scheduler uses ucontext. |
| 0090 to 0095, 0098 | [Cargo resolution](adr/0090_rust_support/0091-cargo-integration.md#prototype-evidence) selects dependencies per root. The [checksum commands](../examples/rust-checksum/README.md) lend bytes to Rust through foreign and reviewed imports. [Build policy](adr/0090_rust_support/0098-build-execution.md#prototype-evidence) checks active build steps, compiler artifacts and the linked executable. | Native targets, optimized Rust and one reviewed core crate. See 0179 for std. |
| 0114, 0115 | [Unsigned operations](adr/0114-unsigned-bits.md) and [mutable slice lengths](adr/0115-mutable-slice-lengths.md) support the WebSocket codecs in core. | The checker tracks unsigned ranges and mask bounds. It cannot prove arbitrary bit identities. |
| 0116 | [TCP failures](adr/0116-tcp-transfer-errors.md) preserve the confirmed prefix and cause. | Counts cover one transfer. They do not confirm delivery to the peer. |
| 0117, 0118 | [Signed record results](adr/0117-signed-record-results.md) distinguish [wall time and monotonic marks](adr/0118-clock-domains.md). | The command has one monotonic origin. Signed integers support comparisons. Signed arithmetic remains open. |
| 0119 | [Stream failures](adr/0119-stream-failures.md) preserve causes and confirmed counts through stdout, stdin and file copy. WASI validates counts and settles pending transfers. | Other write failures require a catchall. The original Stdout.line adapter reports only WriteError. |
| 0120 | [Managed directories](adr/0120-managed-directories.md) require a host guarantee. Native commands check file kind and mode and preserve lookup failures. [Sync errors](adr/0120-managed-directories.md#delayed-write-errors) retain their cause even when close fails. | The host controls mounts and special files. Darwin directory launches require macOS 27 or later. Sync reports a portable cause without the native error number. |
| 0121 | [Directory inputs](adr/0121-directory-inputs.md) use the access mode and declared policy name. Setup and return release acquired resources in reverse order. | Two inputs requesting the same environment key are ambiguous. A process exit code cannot preserve two failure causes. |
| 0122 | [Signed command results](adr/0122-signed-status.md) preserve negative values through comparisons and result matches. The command adapter checks the exit range. | Native commands report 2 for invalid statuses. WASI reports unit failure for any nonzero status. |
| 0123 | [Transfer cancellation](adr/0123-transfer-cancellation.md) distinguishes interrupted reads from partial writes. The WebSocket client exits on signals while blocked on either standard pipe. | Cancellation is cooperative. A failed write can leave a partial frame. |
| 0124 | [Device loans](adr/0124-device-loans.md) preserve controller state across handlers. Startup lends each requested sensor, lamp, event register or interrupt line once. | One virtual route. A binding ends before the foreground reads its flag. General masking windows and physical alias analysis remain open. |
| 0125 | [Standard error](adr/0125-standard-error.md) has its own effect, counted write and line operation on native and WASI targets. Grep installs both user handlers in source. | A launcher can redirect the two streams to the same destination. |
| 0126 | [Outbound TCP](adr/0126-tcp-scope-results.md) preserves setup and close failures separately. The client diagnoses both after the socket scope ends. | Native I/O codes depend on the target. |
| 0127 | [Fieldless enums](adr/0127-fieldless-enums.md) distinguish roles, opcodes and fragment states. The frame parser returns a typed opcode and the sender chooses its wire byte. | Payload variants still use the error representation. |
| 0128 | The [hex decoder](../examples/rust-hex/README.md) writes into an exclusive loan and returns [typed error codes](adr/0128-rust-error-codes.md) through `?`. | The byte input can be a slice or [fixed array](adr/0090_rust_support/0093-types-and-ownership.md#fixed-size-inputs). Byte operations can return a u32 or a [fixed byte array](adr/0090_rust_support/0093-types-and-ownership.md#fixed-size-results). A fallible call can return a u32 error. Operation-specific error types remain open. |
| 0129 | [Enum methods](adr/0129-enum-methods.md) copy a fieldless value into `self`. WebSocket opcodes classify control frames and close codes encode their own payloads. | Receivers can be named values, variants or fields of named records. Bind other expressions first. |
| 0130 | The [median command](../examples/rust-median/README.md) opts into the [Rust system allocator](adr/0130-rust-system-allocator.md). The compiler checks every incoming path after Cargo unifies features. Linked tests count releases and force both recoverable and fatal allocation failures. | The provider manages Rust storage. Alunan arenas have separate identities. |
| 0131 | [MessageState.finish](../examples/websocket/src/frames.alu) returns a [borrowed Message](adr/0131-borrowed-record-results.md) through Result. Both handlers read the same validated payload through a shared loan. | A result record can carry views or own resources. Combining them in one record remains open. |
| 0132 | The [owner example](../examples/rust-owner/README.md) borrows an [opaque Rust checksum](adr/0132-rust-owners.md), consumes it on success or failure and checks explicit and deferred release. | Local bindings only. A function taking an owner cannot return one. Pinned and generic types remain unsupported. |
| 0096, 0133 | [Rust generic imports](adr/0133-rust-generic-imports.md) select a shared slice, an exclusive slice or a constant byte array length. Rust checks the trait bounds and re-export identity. | One input parameter and a concrete result. Each specialization needs its own local name. |
| 0097, 0134 | [Reviewed visitors](adr/0134-rust-visitors.md) call Alunan on the calling thread. The [example](../examples/rust-checksum/src/bin/visitor.alu) borrows a record through a handler and distinguishes a stop from a callback error. | Only synchronous byte scans. No retained callbacks, worker delivery or independent second error. |
| 0101, 0102, 0135 | [Lean export](adr/0135-checked-lean-export.md) covers pure scalar and byte loops. [The version proof](../examples/websocket/verify/Version.lean) excludes every version field longer than three bytes. | The proof covers the checked graph. The caller checks the supported version separately. |
| 0101, 0102, 0106, 0136 | [Lean calls and results](adr/0136-lean-requests.md) follow capture-free handlers. The line reporter propagates every supplied write error. | [Captured state](adr/0206-handler-captures.md) now covers repeated reads. The tests supply host responses. |
| 0100, 0103, 0137 | [Matcher totality](adr/0137-matcher-totality.md) covers all valid byte inputs. The native and wasm32 handler graphs terminate and request the entire line exactly once on a match. | The proof excludes the stdin loop, terminal delivery and code generation. |
| 0106, 0107, 0108, 0138 | The [retry model](adr/0138-retry-model.md) checks 1,832 states with key reuse and replays two duplicate-charge mutations. | The finite model assumes durable provider receipts. No payment implementation. |
| 0104, 0105, 0106, 0139 | [Report refinement](adr/0139-report-refinement.md) preserves every request, reply and return under two installed handlers. Lean detects duplicate requests and hidden errors despite identical final values. | The proof covers one report. [Stream replay](adr/0218-stream-buffer-growth.md) checks selected loop executions. Host delivery remains open. |
| 0110, 0111, 0140 | [Required Lean proofs](adr/0140-required-lean-proofs.md) check the selected packages before installation or launch. The [WebSocket test](../tests/verification.py) checks that a changed parser guard blocks lint warnings, installation and execution even for a client build. Changing proof imports invalidates trust. | Dependency-free Lean projects on macOS. No evidence reuse. |
| 0107, 0110, 0111, 0112, 0141 | [Finite Veil jobs](adr/0141-finite-models.md) check nine WebSocket fragment states and replay two charges after a lost reply. Protocol and trace views preserve repeated actions. | Deterministic action labels on macOS. |
| 0106, 0111, 0142 | [TCP replay](adr/0142-stream-replay.md) runs the checked WebSocket server through upgrade, fragments, ping and close. A changed echo opcode fails at step 4. | One simulated connection with successful transfers. No general refinement proof. |
| 0106, 0110, 0111, 0143 | [Interrupted TCP transfers](adr/0143-stream-interruptions.md) exercise 45 cases on the original text witness. A close after a partial echo blocks check, build and run. | One fault per run at a declared byte offset. The native comparison runs outside the verifier. |
| 0107, 0109, 0111, 0112, 0144 | [Progress checks](adr/0144-progress.md) replay starvation and check fragment delivery and retry settlement under explicit weak fairness. | Model only. Transferring fairness to native runs remains open. |
| 0126, 0127, 0145 | [Typed TCP results](adr/0145-typed-tcp-results.md) preserve a fieldless enum through a failed close. The WebSocket client distinguishes rejected upgrades, truncated frames and broken stdout. | Scoped visitors return scalars, scalar unions or fieldless enums. General callback result polymorphism remains open. |
| 0110, 0111, 0112, 0146 | [Evidence graphs](adr/0146-evidence-graphs.md) trace the request bound through the installed handlers. The version graph separates specification dependencies from proof lemmas. | Locked Lean and Veil jobs on macOS. The fragment model lacks a proof linking it to every server run. |
| 0063, 0083, 0089, 0147 | The [WebSocket relay](../examples/websocket-relay/README.md) borrows a downstream stream in a handler. One worker serves a ninth client during eight pending upstream reads. | [Outbound calls](adr/0147-outbound-task-streams.md) require Suspend. Each launch grants one destination. |
| 0106, 0111, 0148 | [TCP replay](adr/0148-tcp-transition-coverage.md) covers all 14 transitions in six paths. The interpreter and native server agree on 258 runs. An always-text handler fails 54 binary cases. | Transition coverage leaves other paths and concurrent schedules open. |
| 0071, 0083, 0149 | [Numeric TCP grants](adr/0149-numeric-tcp-grants.md) cover IPv4 and IPv6. The relay uses independent families for the two sockets. | Numeric calls select one endpoint and skip resolution. No zone identifiers or IPv4-mapped IPv6 addresses. |
| 0071, 0083, 0150 | The [named client](../examples/websocket/src/bin/named.alu) requires [separate lookup and connect grants](adr/0150-resolved-tcp.md). It can try eight distinct endpoints before the first WebSocket write. | One host per launch. System lookup can block and cannot run in a serve callback. |
| 0089, 0116, 0151 | An [absolute read deadline](adr/0151-tcp-read-deadlines.md) bounds the WebSocket request and response headers. Poll uses the nearest deadline across connection tasks. | Millisecond clock resolution. Completion can run late. An upgraded connection may remain idle. |
| 0045, 0064, 0152 | The compiler follows [checked reads through helpers](adr/0152-stream-helpers.md). The WebSocket client and relay share a [three-second close deadline](adr/0151-tcp-read-deadlines.md#reading-frames) across all remaining frame reads. | A service request can return zero. The close deadline bounds reads. Writes have their own timeout. |
| 0089, 0116, 0153 | A [write deadline](adr/0153-tcp-write-deadlines.md) covers each HTTP request, HTTP response or WebSocket frame. A partial echo ends at the confirmed prefix. | The provider limits new attempts. A send already in progress can finish later. |
| 0068, 0069, 0154 | [Package builds](adr/0154-package-build-outputs.md) verify every selected binary before replacing any executable. | Each rename is atomic. An interruption between renames can leave a partial installation. |
| 0088, 0131, 0155 | [Scoped callbacks](adr/0155-bound-records.md) borrow records with byte views. Both clients and the relay preserve a checked [upgrade request](adr/0155-bound-records.md#websocket-upgrade-requests) and a validated message through the socket call. | Shared records only. The callback cannot capture an owner or return a view into the record. |
| 0041, 0156 | [Unsigned division and remainder](adr/0156-unsigned-division.md) require a positive divisor. The WebSocket client uses [core::fmt::formatInto](../src/library/formatInto.alu) for invalid UTF-8 byte offsets. | Unsigned decimal only. A short buffer returns Full without changing any bytes. |
| 0089, 0151, 0157 | [WebSocket message deadlines](adr/0157-websocket-message-deadlines.md) cover fragmented messages on the server and replies on both clients and the relay. The relay test leaves a second client idle through expiry, then checks its next exchange. | Thirty seconds per message for reads. The server can wait indefinitely between messages. Writes and delivery have separate rules. |
| 0076, 0158 | [Trait results](adr/0158-trait-result-bounds.md) preserve count bounds. The [serial loopback](adr/0076-portable-hardware-interfaces.md#serial-evidence) distinguishes short sends from completed transmission and checks timeouts and overrun. | The proof covers successful counts. The model has a single pending frame and no physical UART. |
| 0009, 0018, 0159 | [Error wrappers](adr/0159-wrapped-transfers.md) retain a count and a cause. The WebSocket client diagnoses control frame write timeouts. The relay stops at a partial downstream write even if upstream cleanup also fails. | A wrapper can use two words. Counts cover one write helper call. |
| 0076, 0127, 0160 | [Named enum causes](adr/0160-enum-causes.md) preserve the I²C phase through arbitration loss. A second handler sees the unavailable port without touching the controller. | The virtual sensor reads one byte. All three loss points precede the reply. |
| 0025, 0061, 0161 | [UTF-8 prefix checking](adr/0161-utf8-prefix.md) preserves the input bound on a validation error. Both WebSocket peers reject invalid text before the last fragment. | The checker tracks direct validations through local bindings. The caller must preserve the validated bytes. |
| 0076, 0163 | [Trait methods](adr/0163-trait-values.md) return plain structs and fieldless enums, directly or in Result. The [control loop](adr/0076-portable-hardware-interfaces.md#adc-pwm-and-delay-evidence) checks a signed ADC format, a virtual delay and PWM updates. | Trait returns exclude owners and borrowed views. The board test simulates all three devices. |
| 0076, 0164 | [Slices of Copy structs](adr/0164-record-slices.md) carry [SPI segments](adr/0076-portable-hardware-interfaces.md#spi-evidence) under one selection. A failed release blocks both simulated devices until recovery. | Shared indexing only. The model lends one endpoint at a time and cannot measure physical bus timing. |
| 0076, 0165 | [I²C reads and writes](adr/0076-portable-hardware-interfaces.md#multi-byte-transfers) preserve [phase and count](adr/0165-nested-enum-fields.md) alongside a failed STOP. The combined operation issues a repeated START. | The simulated controller supplies progress. Chip A still accepts only one command byte and one reply byte. |
| 0041, 0166 | [Unsigned multiplication](adr/0166-unsigned-products.md) checks each intermediate product. The [URI parser](../src/library/uri.alu) uses it to read decimal ports and IPv4 octets. | The checker can reject nonlinear expressions when it runs out of time. |
| 0155, 0167 | [Upgrade checks](adr/0167-websocket-upgrades.md) validate Host and the request target. Both peers check every Connection token. The client accepts one selected protocol. | Syntax checks grant no network access. The echo server leaves routing and TLS to other applications. |
| 0089, 0147, 0168 | [TCP admission](adr/0168-tcp-admission.md) counts available descriptors at launch. With four free descriptors, two [relay clients](../examples/websocket-relay/verify.py) can each open an upstream socket while a third client waits. | New file opens and system-wide pressure can still exhaust descriptors. A failed accept can lose a queued peer. |
| 0068, 0091, 0110, 0169 | [Build outputs](adr/0169-build-inputs.md) cannot replace checked sources, Cargo library roots or required proof inputs. The server build also protects the client's source names. | The compiler does not track arbitrary assets read by Rust or concurrent filesystem changes. |
| 0071, 0125, 0170 | [Native startup](adr/0170-inherited-streams.md) binds standard streams before opening files or sockets. A closed stdout cannot send the WebSocket reply back to the peer. | The binding reflects the descriptors at native entry. Foreign code can still replace them later. |
| 0005, 0089, 0171 | [Task output](adr/0171-task-output.md) lets a third peer finish while stdout and stderr are both full on one worker. The WebSocket client resumes a 1 MiB reply after a short write. | On macOS and Linux, open output streams used by a connection callback must have `O_NONBLOCK`. Regular files can still block. |
| 0151, 0172 | [Delimited reads](adr/0172-delimited-reads.md) preserve buffered bytes after LF. Both WebSocket roles reject a header block that cannot fit its terminator. | The line helper consumes a full destination on overflow. The caller checks CRLF. |
| 0173 | [Supervised child](adr/0173-supervised-child.md) runs one launcher-selected executable with empty environment and private standard streams. | Native launch thread only. No descriptor export, caller arguments, sandbox or control over descendants. |
| 0174 | [Directory listing](adr/0174-directory-listing.md) returns complete names in caller storage. The visitor runs after successful close. | Native, one managed directory per command. No recursion or continuation. |
| 0175 | [File publication](adr/0175-file-publication.md) writes and syncs a fresh sibling, renames once and syncs the directory. | One managed local directory and one destination component. The launcher must control temporary names. |
| 0176 | [WASI file input](adr/0176-wasi-input.md) checks one preopen, handles short reads and drops its descriptors. | The [0.3.3 adapter](adr/0209-wasi-file-stream.md) also checks a terminal future. One UTF-8 component. No checked close, writes or traversal. |
| 0177 | [Proof work](adr/0177-proof-work.md) charges solver units across borrow and arithmetic checks. | No wall clock guarantee. Inconclusive checks still reject the program. |
| 0178 | [Worker buffer](adr/0178-worker-buffer.md) consumes an owner and joins before release, including on cooperative cancellation. | One read-only payload. No shared allocator, detached task or mutable capture. |
| 0179 | [Native Rust std](adr/0179-native-rust-std.md) supports the [word counter](../examples/rust-std/README.md) with a root grant and system allocator. | Ambient foreign execution. Only the pinned target runtimes and listed native imports. |
| 0180 | [Prove totality for a checked function](adr/0180-automatic-totality.md) checks an explicit fuel witness and audits the resulting proof. | Closed functions in the Lean subset. Loop invariants and functional specifications remain separate. |
| 0181 | [Extract every step of a checked function](adr/0181-machine-paths.md) records instructions and exits with their source coordinates. | Single actor within the Lean export subset. No compression. |
| 0182 | [Check two suspended WebSocket connections against the fragment model](adr/0182-native-dispatch.md) checks native storage and replies against the model. | Eight frames on one worker. [Two-worker replay](adr/0253-split-utf8-slot-reuse.md) also checks a selected schedule with slot reuse. |
| 0183 | [Check the Rust checksum at the Alunan call](adr/0183-rust-checksum-proof.md) links a reviewed Rust entry to the assumed event and return value. | One shared byte loan on arm64 macOS. Raw memory and the ABI remain premises. |
| 0184 | [Generate induction proofs for counting loops](adr/0184-counted-loops.md) checks a single increasing word through the exported graph. | Scalar state and an early byte match are supported. See 0188 for nested counters. |
| 0185 | [Account for installed operations across the graph](adr/0185-operation-selectors.md) checks exact coverage by operation and installed definition. | Instance numbers belong to one graph. The native stream comparison covers finite inputs. |
| 0186 | [Check a fresh WebSocket session in a reused slot](adr/0186-slot-reuse.md) tracks three admissions across two live slots. | The test harness observes release and close. Worker identity remains local. |
| 0187 | [Check the checksum loan against one allocation](adr/0187-checksum-loan.md) instantiates the translated raw read on a single immutable allocation. | The native pointer and lifetime must correspond to the model. |
| 0188 | [Compose proofs for nested counting loops](adr/0188-nested-induction.md) proves progress at each nested header with independent induction hypotheses. | See 0190 for consecutive loops. Relations between variables may need an author proof. |
| 0189 | [Walk two directory levels under explicit grants](adr/0189-directory-walk.md) inspects and enumerates children under three matching native grants. | Two levels in caller storage. No file contents or snapshot guarantee. |
| 0190 | [Prove consecutive loops from the state at each exit](adr/0190-consecutive-loops.md) checks a sequence of outer loops, including shared counters. | Calling a helper with a loop can still leave a fuel goal. |
| 0191 | [Record writes to fixed byte arrays in the executing frame](adr/0191-local-byte-arrays.md) covers fixed local storage and byte views. | See 0196 for whole-array loans and [0218](adr/0218-stream-buffer-growth.md) for a growable buffer with allocation failures. |
| 0192 | [Keep suspended callers in loop proofs](adr/0192-loop-callers.md) proves a counting loop through straight-line callers. | See 0195 for a sequence of direct calls. |
| 0193 | [Check native admission counts against worker reservations](adr/0193-admission-accounting.md) proves conservation at each prefix of a replayed admission history. | A compatible ordering does not prove all native memory operations correct. |
| 0194 | [Check the slice selected by the Alunan checksum caller](adr/0194-checksum-window.md) ties the caller’s endpoints and event bytes to the translated Rust entry. | The live allocation and native token correspondence remain premises. |
| 0195 | [Prove a sequence of calls to counting loops](adr/0195-repeated-loop-calls.md) covers repeated calls and passing a result into the next loop. | See 0199 for conditional calls. |
| 0196 | [Transfer whole arrays through internal Lean calls](adr/0196-mutable-call-loans.md) covers nested exclusive loans of fixed arrays with reordered arguments. | See 0197 for mutable subranges. |
| 0197 | [Preserve neighboring bytes across mutable slice calls](adr/0197-mutable-ranges.md) covers adjacent, nested and empty ranges, including error returns. | See 0198 for mutable handler arguments. The [stream model](adr/0218-stream-buffer-growth.md) separately checks buffer replacement. |
| 0198 | [Check the caller's bytes after a read handler replies](adr/0198-mutable-handler-input.md) covers capture-free handlers on fixed arrays. | See 0202 for bounded replies. Host input remains open. |
| 0199 | [Prove conditional calls to counting loops](adr/0199-conditional-loop-calls.md) covers direct calls on either branch after a comparison. | Branches that join before returning still need an invariant or an author proof. |
| 0200 | [Prove countdowns and reverse byte searches](adr/0200-descending-loops.md) covers descending counters and a reverse search with an early return. | See 0201 for bidirectional loops. |
| 0201 | [Prove progress by distance to a target](adr/0201-distance-to-target.md) covers both updates in `seek` on native and wasm32 targets. | Totality leaves the exact return value unspecified. |
| 0202 | [Check the read count against the borrowed range](adr/0202-read-count.md) preserves the result bound on an installed read operation. | One mutable slice and a scalar result. Host reads remain outside the model. |
| 0203 | [Check each worker's trace against the proposed admission order](adr/0203-worker-traces.md) checks the proposed merge against every recorded worker and ties each frame to a live slot. | The probes and parser remain trusted. Other executions and native memory ordering remain open. |
| 0204 | [Check a second checksum after the first loan ends](adr/0204-checksum-reuse.md) checks two calls at the same address against distinct loan identities. | The model assigns identities. The caller must supply a valid native pointer for each call. |
| 0205 | [Transfer one read-only file over a private socket pair](adr/0205-read-only-descriptor-transfer.md) checks access and reports cleanup failures. | One process, shared offset. The launcher controls aliases. |
| 0206 | [Carry handler state between reads](adr/0206-handler-captures.md) checks the line and pending suffix at every cut of a five-byte input, including EOF and cancellation. | Fixed arrays and at most three reads. No heap or host input. |
| 0207 | [Check the compiler's admission counter operations](adr/0207-admission-atomics.md) requires `seq_cst` at six sites and checks the free count at every prefix of each replay. | Trust the IR extractor, probes and compiler. The proof covers one counter and the recorded schedules. |
| 0208 | [Prove progress with a sum of counters](adr/0208-counter-sums.md) checks a decreasing sum and proves word bounds for each update at native and wasm32 widths. | A reset can increase the sum. [ADR 0210](adr/0210-lexicographic-descent.md) covers a decreasing sequence of counters. |
| 0209 | [Await the WASI 0.3 file read result](adr/0209-wasi-file-stream.md) checks the final result even after an empty stream or a full destination. | One preopen. Optional error strings must fit 4,096 bytes. |
| 0210 | [Prove progress when a counter resets](adr/0210-lexicographic-descent.md) orders the counters by their updates and proves strict descent for native and wasm32 inputs. | The generator tries one order. Unsupported loops retain the fuel goal and input hypotheses. |
| 0211 | [Check each checksum answer against its call](adr/0211-checksum-answers.md) proves the results for two calls separated by a byte update, for every starting byte. | The native caller must supply a valid pointer. The replay checks types. The Rust proof establishes the values. |
| 0212 | [Prove admission capacity for every finite worker schedule](adr/0212-capacity-conservation.md) proves that the free count plus held slots equals the limit at every prefix, even during rollback or retirement. | Assume sequentially consistent observations and correct enforcement of the local transitions in C. |
| 0213 | [Lend a buffer to one worker until join](adr/0213-mutable-worker-loan.md) gives one worker exclusive access until join. The parent sees the edits and owns cleanup. | Cancellation is cooperative. A failed join aborts because the worker may still be writing. |
| 0214 | [Check storage across WebSocket admissions and retirements](adr/0214-live-dispatch-storage.md) checks disjoint live mappings, the recipient of each reply and the state of unaffected sessions. | The model covers finite histories. [Consecutive messages](adr/0235-consecutive-fragment-sequences.md) can share one admission. Native runs sample specific schedules. |
| 0215 | [Prove totality for nested byte searches](adr/0215-byte-search-totality.md) proves termination and in-bounds reads for arbitrary valid slices at native and wasm32 widths. | The generator recognizes one loop shape. The matcher proof specifies which Boolean to return. |
| 0216 | [Track two allocator parameters on an owned record](adr/0216-record-allocators.md) keeps each direct buffer or string tied to its declared allocator through construction and splitting. | Two direct owners. Nested owners and positional pairs still share an allocator. |
| 0217 | [Pin vendored Alunan source in the package lock](adr/0217-vendored-sources.md) rejects changes to a pinned manifest or module before check, build or run. | The checkout supplies the files. No registry resolution or remote fetching. |
| 0218 | [Trace stream buffer growth and cleanup](adr/0218-stream-buffer-growth.md) compares Lean, the interpreter and generated C at five read boundaries, two allocation failures, a cancelled read and a broken pipe. | One pattern and two inputs. The tests inject synchronous errors and exclude partial writes and OS delivery. |
| 0219 | [Read a byte from a granted shared segment](adr/0219-read-only-shared-memory.md) checks the range of each read and detaches the read-only segment on exit. | The launcher controls segment identity. A series of reads gives no coherent snapshot. |
| 0220 | [Check the stack loan in the compiled checksum caller](adr/0220-native-checksum-caller.md) relates the native input stores, loan extents and result comparison to the two Rust calls. | One invocation on arm64 macOS. Trust the LLVM decoder, compiler, ABI and synchronous loan discipline. |
| 0221 | [Read a fixed-size reply from one WASI TCP peer](adr/0221-wasi-loopback.md) sends a request and reads a bounded reply from one permitted IPv4 loopback endpoint. | Both 0.2.12 and [0.3.3](adr/0238-wasi-loopback-streams.md) enforce the peer in the adapter. The Wasmtime CLI grants broader network access. No deadline. |
| 0222 | [Check which dispatcher branches return a reservation](adr/0222-admission-returns.md) checks the compiled return paths and relates their increments to the capacity proof. | Trust the IR decoder, slot ownership, completion flag and context switches. Calling unmap cannot establish successful reclamation. |
| 0223 | [Keep the event byte borrowed through DMA cancellation](adr/0223-scoped-event-dma.md) checks reuse after acknowledgement in the linked Thumb image under three cancellation schedules. | One virtual device. Physical timing, cache visibility and nested interrupts need separate evidence. |
| 0224 | [Value cursors](adr/0224-iterators.md#stage-1-value-cursors) yield `Option<u8>`. The compiler checks that the same unsigned field advances in one direction on every `Some` return. A break leaves the next byte unread. | A [prefix adapter](adr/0224-iterators.md#stage-2-composition) owns a concrete cursor. [Fallible steps](adr/0224-iterators.md#stage-3-fallible-steps) can instead prove a successful read for each byte with `Stall`. A [lending cursor](adr/0224-iterators.md#stage-4-lending-byte-pairs) returns `Option<Bytes> from self` through an inherent method. Traits cannot return borrowed views. |
| 0225 | [Integer matches](adr/0225-numeric-match.md#prototype-checks) check nonoverlapping literals, bounded ranges and a final wildcard. Both engines match the existing close-code test on all 65,536 inputs. | Coverage depends on the target width. Named constants, dynamic bounds and floating-point patterns remain outside the prototype. |
| 0226 | [Direct `else if`](adr/0226-conditionals.md#stage-one-prototype) uses the existing branches in statements, initializers and function tails. Each reached predicate runs once. | [Borrowed `if let`](adr/0226-conditionals.md#stage-two-prototype) accepts `Ok` or `Err` on a named `Result` and `Some` on a named `Option`. Guards run only on a match. |
| 0227 | [Let-else](adr/0227-let-else.md#prototype-checks) binds an `Ok` or `Some` payload once. The failure block must exit. Both engines check cleanup after allocation and write failures. | Use a call or an explicit move. Use `match` to inspect the error, recover an owner or borrow the input. |
| 0228 | [Field shorthand and trailing commas](adr/0228-syntax-conveniences.md#prototype) cover local reads in constructors, function parameters, callback types and call arguments. | A single bare field needs a comma. Ownership transfers still require an explicit initializer and `move`. |
| 0229, 0231 | [Advisory linting](adr/0231-default-lints.md#prototype) reports self-comparison, self-assignment, adjacent literal writes to one byte and redundant discard after the selected roots pass required checks. | Four default warnings and one opt-in rule for discarded results. The workspace can deny a rule or explain one exception. Only `lint` runs [project rules](adr/0246-project-lint-rules.md). |
| 0232 | [Grant native entropy to one Rust std crate](adr/0232-rust-native-entropy.md) runs a default `HashMap` on all three supported native targets. A second link keeps host imports from masking missing Rust grants. | Use the [graph grant](adr/0251-rust-entropy-graph.md) for a crate with dependencies. Symbol checks cannot constrain foreign code at runtime. |
| 0233 | [Prove early returns before a loop](adr/0233-entry-guards.md) proves the empty-pattern exit, guarded subtraction and counter steps at native and wasm32 widths. | One arm of each entry guard must return directly. [ADR 0243](adr/0243-inner-update-branches.md) handles branching updates inside the loop. |
| 0234 | [Trace partial writes in writeAll](adr/0234-partial-writes.md) compares the real `writeAll` loop in Lean, the interpreter and generated C after a two-byte write. Replaying a prefix preserves the result but fails the trace check. | One short write. Only Lean and C see the raw oversized count. The interpreter receives the checked error. |
| 0235 | [Check consecutive fragmented messages on one admission](adr/0235-consecutive-fragment-sequences.md) checks binary then text on one admission while a peer continues. Lean rejects stale bytes and the wrong recipient even when every reservation balances. | The original probe used short ASCII fragments and sampled one interleaving. See [ADR 0274](adr/0274-extended-dispatch-lengths.md) for extended lengths. |
| 0236 | [Check the compiled checksum caller for every byte](adr/0236-checksum-byte-arguments.md) relates the compiled probe for all 256 inputs to the Aeneas entry, the two loans and the replayed answers. | Trust the LLVM decoder, ABI, compilation and synchronous loan assumptions. The command keeps its specialized check. |
| 0237 | [Split one buffer loan between two joined workers](adr/0237-split-worker-loan.md) keeps one allocation in the parent and passes a disjoint slice to each of two workers. A failed second start skips both callbacks. | Two workers and one split. Cancellation keeps completed writes. A failed join aborts before the parent can regain access. |
| 0238 | [Exchange a fixed reply over WASI 0.3.3 TCP streams](adr/0238-wasi-loopback-streams.md) checks the same loopback grant on WASI 0.3.3 and 0.2.12. A late receive failure overrides a complete reply. | The CLI grants wider network access. The reviewed adapter checks the peer. No deadline or arbitrary component isolation. |
| 0240 | [Trace suspension in writeAllWhenReady](adr/0240-write-all-when-ready.md) compares the library loop in Lean with native task switches. After two short writes, cancellation and a broken pipe both preserve three confirmed bytes. | One connection, two waits and 128 Lean steps. The probe scripts write results. Eventual readiness remains open. |
| 0243 | [Prove branches in a byte search update](adr/0243-inner-update-branches.md) covers the early return in the inner loop and proves progress along both steps of `matchesPairs` at native and wasm32 widths. | The theorem establishes termination with a Boolean. It leaves the meaning of that Boolean unspecified. See [0252](adr/0252-nested-search-break.md) for a `break` to the outer test. |
| 0245 | [Check UTF-8 progress across live WebSocket fragments](adr/0245-split-utf8-dispatch.md) checks the validator offset across a ping, the exact echoes and both 1007 closes. Lean rejects a lost offset even with identical replies. | One native two-peer schedule on one worker. This fixture uses up to four bytes per fragment. |
| 0246 | [Project lint rules](adr/0246-project-lint-rules.md) inspect resolved discards after approval of the pinned policy. A local effect named `Stderr` does not match the standard error operation. | One fixed 64 KiB memory per instance holds 16,384 records. The rule sees neither source text nor calls inside helpers. Traps and exhausted budgets fail lint with status 2. |
| 0250 | [Check two suspended writers at different offsets](adr/0250-two-suspended-writers.md) compares two Lean traces with native retries of `cdef` and `def`. After either writer finishes, shutdown cancels the other with its own count. A stray write fails the trace check even with identical replies. | Lean checks each writer within 64 steps before and 64 after parking. The native test checks wake order, release and capacity. The probe controls readiness. |
| 0251 | [Grant native entropy to one locked Rust dependency graph](adr/0251-rust-entropy-graph.md) covers both the [JSON key checker](../examples/rust-json-keys/README.md) and [byte log matcher](../examples/rust-regex/README.md) in separate programs. Changing a feature invalidates the grant even when Cargo.lock stays the same. | The grant covers a single root dependency and its selected libraries. See 0258 for local source review. Native symbol checks cannot restrict foreign execution. |
| 0252 | [A break in a nested search](adr/0252-nested-search-break.md) reaches the full-match test with the inner guard still known. Lean checks the outer increment at native and wasm32 widths. | A terminating search can miss an exact match. Shared decisions use [ADR 0264](adr/0264-shared-search-decisions.md). |
| 0253 | [Check split UTF-8 across workers and slot reuse](adr/0253-split-utf8-slot-reuse.md) checks offsets 1 and 2, close code 1007 and both final echoes after a new peer takes the first slot. | The original probe forced reuse. [ADR 0262](adr/0262-replacement-listener.md) checks both placements. |
| 0254 | [MLIR evaluation](adr/0254-mlir-backend.md) is proposed. A standalone C specialization passed 4,176 byte-range checks and produced vector XOR on arm64 macOS. | The compiler still emits C. Lean export needs support for the key refinement and byte XOR. No application speedup has been measured. |
| 0255 | [Borrowed Option guards](adr/0255-borrowed-option-conditions.md) test a saved cursor byte twice before moving it. Byte and text views retain the original loan through their last use. | Bind a call result before inspecting it. A named option requires `&opt` for inspection and `move opt` for consuming let-else. |
| 0258 | [Pin local Rust inputs for native entropy](adr/0258-rust-entropy-sources.md) checks local library manifests and the files rustc lists for each selected local library. A same-size edit with the old timestamp fails even when the lock matches. | The checkout must remain stable during compilation. The digest excludes environment values. [ADR 0267](adr/0267-rust-entropy-environment.md) checks the recorded names separately. The direct grant for a single crate keeps its existing rules. |
| 0260 | [Fallible byte cursor](adr/0260-fallible-cursor-machine.md) checks four starting counts across the interpreter, native code and Lean. The trace distinguishes `Some(0)` from `None` and preserves the count on failure. | The proof allows 128 steps per scan. The counter uses one unrefined `usize` field. [ADR 0265](adr/0265-reader-eof.md) adds a Boolean flag as an alternative. |
| 0262 | [Both workers](adr/0262-replacement-listener.md) reserve capacity under the native listener condition. The live peer keeps its offset and the replacement starts at zero on either worker. | Two selected native schedules. [ADR 0266](adr/0266-replacement-first-frame.md) allows other peers to act before the first frame. |
| 0263 | The [loan check](adr/0263-checksum-pointer-uses.md) reads Charon output before translation. Forwarding, address casts, call redirection and pointer recovery fail even without a new static. | A syntactic check for three pinned bodies. Native provenance, synchronous return and the absence of hidden retention remain assumptions. |
| 0264 | [Shared decisions](adr/0264-shared-search-decisions.md) reuse one proof per join. Three successive joins each have two incoming arms. Lean rejects unsafe reads and stalled counters at both widths. | A loop inside the update still needs its own induction. The open goal includes four guard spans and both inputs’ bounds. |
| 0265 | [Reader exhaustion](adr/0265-reader-eof.md) distinguishes zero, 255, EOF and cancellation. An extra read after EOF fails the trace check even when both answers and the final flag agree. | Four cases with a 192-step bound. The driver calls `Reader.next` and `nextIsZero`. It excludes the buffer cleanup and `Int` result of `scan`. |
| 0266 | [Interleaved replacement](adr/0266-replacement-first-frame.md) preserves the progress of other peers before the first text frame. Both worker placements check offset 5 for the continuing peer and 0 for the new arrival. | Any finite sequence of actions on other admissions may precede the first frame in an accepted replay. [ADR 0268](adr/0268-replacement-lifetime.md) removes the restriction on the earlier interval. |
| 0267 | [Build-time environment inputs](adr/0267-rust-entropy-environment.md) limit local libraries under entropy graph grants to the Cargo names and version fields fixed by the graph. Moving the checkout cannot change an approved match through `env!("CARGO_MANIFEST_DIR")`. | Covers the reads rustc records. Registry packages, direct grants and runtime environment access keep their existing rules. |
| 0268 | [Replacement lifetime](adr/0268-replacement-lifetime.md) covers arbitrary accepted actions between retirement and admission. In both worker placements the continuing peer advances from offset 2 to 5 to 6 while the replacement starts at zero. | The first frame theorem concerns a text start. Replay trusts the probes. [ADR 0274](adr/0274-extended-dispatch-lengths.md) covers longer messages. |
| 0269 | [Mutable receiver proofs](adr/0269-usize-receiver-totality.md) establish that `Counter.next` returns a valid result for any 32-bit or 64-bit count. Lean rejects subtraction at zero and a proof for the wrong width. | The result can be an error. The theorem leaves the updated count unspecified. [ADR 0271](adr/0271-finite-cursor-scan.md) relates the returned byte to progress in `scan`. |
| 0270 | [Fallible scan](adr/0270-scan-cleanup.md) checks reads, release order, line requests and signed status in three engines. Two edits preserve status while changing the trace. | Six scripts, each bounded to 256 steps. The driver replaces `main`. Signed literals and returns work at both widths. Signed binary operations remain unsupported. |
| 0271 | The [finite scan](adr/0271-finite-cursor-scan.md) returns within 190 steps for every valid initial count. Lean checks the restored count decreases after each byte. | The original proof split on a literal bound. [ADR 0273](adr/0273-cursor-induction.md) handles a variant without that guard. The Boolean result has no functional specification here. |
| 0272 | [Overlapping cursor views](adr/0272-lending-cursor.md) preserve `ab` and `bc` across pulls of `abc`. The wrong pair fails the trace check even when every answer and offset agrees. | Five inputs with a 192-step bound. The graph records bytes and offsets. View lifetimes rely on the compiler. |
| 0273 | [Cursor induction](adr/0273-cursor-induction.md) proves the scan with zero tests before and after the decrement terminates for every valid 32-bit and 64-bit count. A stale count, a stalled pull or a reversed exhaustion edge fails. | The generator expects one path to the loop. Guarded induction covers a billion-count limit. |
| 0274 | [Extended WebSocket lengths](adr/0274-extended-dispatch-lengths.md) check a 125-byte ping, a 126-byte fragment and a 127-byte echo. Corrupting the pending byte at index 124 fails replay with unchanged admission counts. | Replay caps data at 1 MiB and pings at 125 bytes. Lean `#eval` checks headers, recipients and payloads for interleaved 65,535- and 65,536-byte echoes. The kernel checks the two length encodings separately. |
| 0275 | [Linked checksum calls](adr/0275-linked-checksum-loans.md) match the observed caller range and event order across 512 calls. Redirecting the second call to a copy preserves all sums and fails every address comparison for that call. | The probe instruments a separate build. It observes entry and return. Native provenance, lifetime and nonretention remain assumptions. |
| 0276 | [Nested cursor loans](adr/0276-lending-cursor-reborrow.md) clear both caller slots during the inner pull. Lean checks the restored bytes and offset on each return. | Three inputs within 96 steps. Reborrows require an exclusive parameter. Pointer identity and view lifetimes remain outside the graph. |
| 0278 | [Guarded cursor induction](adr/0278-guarded-cursor-induction.md) proves termination for both billion-count variants on native and wasm32. Subtracting two with one byte left fails. | The proof checks a valid result and leaves its value unspecified. |
| 0279 | [Balanced worker partitions](adr/0279-partition-worker-loan.md) divide one buffer without copying. For five bytes and three workers the lengths are 2, 2 and 1. A failed third start skips all callbacks. | The count must fit the CPU grant. Cancellation keeps completed writes. A failed join aborts before the parent can reclaim storage. |
| 0280 | [The lending cursor caller](adr/0280-lending-cursor-caller.md) retains its argument list. Changing the slice changes the byte and exit status in all three engines. | The argument values and launcher are separate. The empty `pause` call exercises frame restoration. Native suspension has a separate full-pipe test. |
| 0281 | [Both byte returns](adr/0281-cursor-byte-paths.md) preserve progress across reversed comparisons and a one-step difference in path length. Invalid reads fail on either path. | A loan still outstanding at the segment boundary can leave the proof open. Three byte paths require the finite fallback. |
| 0282 | The [optional Wasmtime host](adr/0282-wasi-loopback-host.md) enforces one IPv4 loopback endpoint for both WASI profiles. Even a component without an environment import cannot connect to a different port. | Select the [host executable](../hosts/wasi-loopback/README.md) separately. It allows repeated connections to that port and imposes no deadline. |
| 0283 | [Two file grants](adr/0283-record-grants.md) survive construction, helper calls, callbacks and splits. The interpreter and native host agree on the order of appends and closes in 19 cases with identical policies and paths. | Two direct append files. Nested owners still share one scope. Native command arguments need distinct policy names to select different directories. |
| 0284 | [Suspension sites](adr/0284-suspension-sites.md) use the checked effects of calls, callbacks and handlers. The Vim command clears stale marks after an edit or a failed check. | Saved standalone files only. Rerun the command after changing an import. A missing mark cannot prove that a call never suspends. |
| 0285 | [Worker cuts](adr/0285-worker-cuts.md) let a caller choose the byte offsets at runtime. Decreasing cuts or offsets past the initialized length start zero workers. Repeated offsets give a worker an empty slice. | A list literal fixes the number of cuts. The group needs one more CPU than the number of cuts. |
| 0286 | The [log writer](adr/0286-assembled-paths.md) checks two components and opens the exact assembled slice without another spelling check. Both engines count the checks, open and close. | The compiler recognizes complete counted copies and consecutive literal stores. Other layouts need an explicit guard. The host still checks the directory grant and confines the open. |
| 0287 | [Deferred record release](adr/0287-deferred-record-release.md) passes both allocator handles to the helper. The interpreter and native code agree on release order after field growth, allocation failure and a failed write. | The helper consumes one record and returns `Unit`. Both fields must have live allocator parameters. The caller still handles success explicitly with `errdefer`. |
| 0288 | A [Rust optional byte](adr/0288-rust-optional-byte.md) preserves all 256 values. The native caller checks the tag before reading the output. | Foreign functions can return `Option<u8>` directly. They still require the crate grant, `Abort` and `Stall`. Other payloads and option arguments remain unsupported. |
| 0289 | [Buffer histories](adr/0289-buffer-histories.md) prove one release per successful allocation after any finite sequence of growth and clear operations on one buffer. The second buffer stays unchanged until cleanup. | Lean assumes distinct slots, the specified instructions and cleanup in one of two orders. Native address reuse still has bounded tests. |
| 0300 | [Generic records and functions](adr/0300-ordinary-type-parameters.md) infer value types from calls and construction. Both engines use concrete fields. | Ordinary parameters exclude borrowed views, resource owners and allocator identities. See 0301 for the `Copy` bound. |
| 0301 | [Generic folds](adr/0301-copy-record-slices.md) apply a named pure callback to each record in a borrowed slice. | Requires `T: Copy` and a record without owners or loans. Capturing and fallible callbacks remain open. |
| 0310 | [Field and match helpers](adr/0310-search-bytes.md) borrow byte slices and write a checked prefix of caller storage. Both engines preserve every byte on `Full`. | Trimming removes ASCII whitespace only. Keeping a sequence of typed matches across growth still needs typed storage. |
| 0320 | [Recursive traversal](adr/0320-recursive-directory-walk.md) lends one relative path per visit. A separate `ReadDir` with pattern `b"**"` permits nested reads and hidden names. | Host order, one open cursor per active directory and a caller-supplied path buffer. Native reads require a path shorter than `PATH_MAX`. |
| 0330 | [Literal search](adr/0330-literal-search.md) streams stdin or named files. Its [verifier](../examples/search/verify.py) compares status and output with ripgrep on 1,652 files under 127 separate directory grants. | Each invocation needs one managed read directory, even for stdin. File arguments must be basenames without a leading dot. |
| 0331 | [Recursive search](adr/0331-recursive-search.md) matches ripgrep in path order across all 1,673 files in the snapshot. | Serial execution retains the paths until the search ends. Relative paths must fit the 4,095-byte limit and the host open limit. |
| 0332 | [Recursive file selection](adr/0332-recursive-selection.md) applies scoped ignore rules before a positive glob. The snapshot matches ten Alunan lines across six files. | Excluded directories are enumerated. The scanner skips their file contents and nested rules. |
| 0333 | [Parallel literal search](adr/0333-parallel-search.md) checks one or two workers, both finish orders, startup failure and cleanup. | The parent retains sorted paths and a partial line. A blocked write can delay shutdown until the pipe drains or closes. |
| 0340 | [Package tests](adr/0340-package-tests.md) discover Boolean functions in direct `tests/*.alu` files. Required proofs run before any test, even when filtered. | Assertions run in the bounded interpreter without host effects or reachable Rust calls. |
| 0350 | [Source formatting](adr/0350-source-formatting.md) preserves token spelling and comments. `fmt --check` reports changed paths without writing files. | A parse error stops the entire selection. An I/O error during publication can leave earlier files formatted. |
| 0360 | [Byte regex](adr/0360-rust-byte-patterns.md) accepts a pattern from the caller. A scoped Rust owner supports repeated searches and distinguishes a miss from offset zero. | Native foreign execution with explicit Rust std, allocation and entropy grants. The offset must fit `u32`. |
| 0361 | [Streaming regex](adr/0361-streaming-regex-search.md) borrows one compiled pattern across stdin or granted files. A later error takes precedence over a hit. | Native only. The selected Rust features omit Unicode property tables. Cleanup counts use an instrumented matcher. |
| 0370 | [Search output](adr/0370-search-output.md) streams plain, JSON Lines or colored records. JSON encodes filenames and matched lines as hex. | Both commands share the renderer. The native filename test needs a filesystem that accepts invalid UTF-8. |
| 0371 | [Search filters](adr/0371-search-filters.md) match byte paths and combine scoped ignore decisions in ancestor order. | The caller reads ignore files and prunes directories. Unsupported rules are explicit. |
| 0380 | [Record sequences](adr/0380-typed-sequences.md) preserve the earlier matches if growth fails. An indexed read copies a value. A live slice prevents the next append. | Elements must be Copy records without owners or borrowed views. Storage still requires an allocator identity. |
| 0381 | [Indexed assignment](adr/0381-sequence-assignment.md) replaces one initialized record without growing the sequence. | Copy records only. Finish using any shared view first. Prove the index again after growth. |
| 0400 | [Task manifest decoder](adr/0400-task-manifests.md) validates named tasks and returns byte ranges into the source. Three manifests agree with Python’s TOML reader. | This subset rejects escapes. The example caller accepts at most 16,384 input bytes. A tool name grants no execution authority. |
| 0401 | [Task graph](adr/0401-task-graph.md) detects cycles and duplicate edges. Both engines match an independent scheduler on 194 cases. | The caller must validate unique names and keep the source stable. Claims run on one coordinator. |
| 0402 | [Granted tools](adr/0402-granted-tools.md) take explicit argument and environment lists and drain stdout and stderr independently. The launch thread reaps the direct child. | The caller trusts the executable and working directory. Descendants can keep pipe writers open. There is no timeout. |
| 0403 | [Payload enums in Ok](adr/0403-payload-enum-results.md) let only the Start arm bind an index. Borrow with `match &next` or transfer with `match move next`. | One scalar or plain record per variant. No owned fields or nested causes. Machine export covers the `Launch` layout in ADR 0416. |
| 0404 | [Task planning](adr/0404-task-planning.md) resolves the original manifest spans and validates every edge before emitting the first task. | The command previews a serial run assuming success. It accepts 16,384 input bytes and 256 tasks. |
| 0405 | [Task keys](adr/0405-task-keys.md) frame each argument and input and include the observed tool digest and prerequisite keys. | The caller must supply stable observations, validate outputs and publish a record only after success. |
| 0406 | [Tool pairs](adr/0406-tool-pair.md) validate both requests before launch and drain four pipes. Results follow argument order. | The scheduler chooses independent jobs. A failed launch can leave effects from the other job. |
| 0407 | [Declared commands](adr/0407-task-command.md) preserve each argument and explicit environment entry. Preparation can reject a later invalid request before the first launch. | The launcher grants each executable and controls the working directory. Scheduling and output reuse belong to the caller. |
| 0408 | [Task state transitions](adr/0408-task-machine.md) preserve running jobs on cancellation and update exactly one running slot on completion. The interpreter, generated C and Lean agree on 237 cases. | One exclusive byte slice and 512 steps per case. ADR 0416 checks dependency lookup separately. Process scheduling remains outside these proofs. |
| 0409 | [Project observations](adr/0409-task-inputs.md) hash declared files in component order and track output contents separately. | The launcher must keep the tree stable and point the tool grant at the executable that was hashed. |
| 0410 | [Success records](adr/0410-task-cache.md) match the task name, key and output digest. Invalidation replaces the old result before launch. | Requires one writer and a private cache directory with matching read and publication grants. |
| 0411 | [Serial execution](adr/0411-task-execution.md) prepares every request before starting jobs. Failed prerequisites block dependents. Independent jobs continue. | Returns the first nonzero child status on ordinary completion. Captures retain the first 16,384 bytes of each stream per task. |
| 0412 | [Parallel builds](adr/0412-parallel-tasks.md) claim up to two eligible tasks, wait for both children and forward results in claim order. | A free slot waits for its sibling. Parallel and serial runs can choose different task orders and report different first failures. |
| 0413 | [Cached builds](adr/0413-incremental-tasks.md) rerun the owner of a missing output. An edited tool also changes dependent keys. Failed or interrupted runs leave no reusable success. | Serial execution. A hit requires declared inputs, matching grants, stable files and a private cache. |
| 0414 | [Checked conversion](adr/0414-checked-int-conversion.md) proves `usize` fits `Int` for the selected target. A single guard preserves every child exit code. | Only `usize` to `Int`. Lean export rejects the conversion. |
| 0415 | [Indexed preview](adr/0415-task-index.md) resolves names once and keeps the original dependency offsets in typed sequences. | Up to 256 tasks. Execution still uses the callback scheduler. |
| 0416 | [Task eligibility](adr/0416-task-eligibility.md) checks the selected job and resulting task markers through the caller's dependency lookup. | Ten calls with up to three tasks and 4,096 steps each. No claim about process scheduling or eventual completion. |
| 0500 | [HTTP response framing](adr/0500-http-response-framing.md) separates headers, payload and unused input. Both engines handle one-byte reads, chunk boundaries and pipelined replies. | GET and HEAD over HTTP/1.1. The caller sets head and line limits, manages transport and decides whether to follow a redirect. |
| 0501 | [Fetch](adr/0501-fetch.md) streams HTTP bytes and waits for a complete validated document before publishing CSV. | Plain HTTP, one request per connection. CSV input and output each have a 16,384-byte limit. |
| 0502 | [Named TCP connections](adr/0502-tcp-authority.md) check the caller’s host and port against the lookup grant before DNS. Numeric endpoints need separate grants. | The caller must send the checked Host value. DNS and TCP alone cannot authenticate a peer. |
| 0503 | [Opt-in redirects](adr/0503-fetch-redirects.md) check the next target before a new lookup. A direct fetch rejects redirects. | Five redirects on the exact HTTP origin. Loops use byte equality. Each visit has fresh deadlines. |
| 0504 | [Streaming uploads](adr/0504-streaming-put.md) send a chunked PUT from stdin. Cancellation leaves the request incomplete. | No replay. The send deadline cannot interrupt blocked stdin. A lost reply leaves the remote outcome unknown. |
| 0505 | [HTTP batches](adr/0505-batch.md) preserve unread bytes between responses and stream GET bodies in request order. | Two to eight GETs or HEADs on a single connection. One response deadline. An error may leave partial output. |
| 0510 | [Issue records](adr/0510-document-records.md) decode JSON strings and write CSV rows for open issues. The caller publishes output only after checking the whole array. | A fixed schema and caller-owned buffers. The caller needs a complete body before decoding. |
| 0511 | [Record payloads](adr/0511-record-payloads.md) let the caller inspect or move an issue only in the matching arm. | One plain record per variant in a Result success. Lean export stops at the unsupported type. |
| 0520 | The [Rust TLS probe](adr/0520-rust-tls-client.md) reproduces the build refusal for both rustls and ring. | No authenticated transport. The selected graphs require build scripts. |
| 0521 | The [native TLS prototype](adr/0521-native-tls-records.md) tests a Go peer with an explicit root, name and verification time. | Standalone C client. The compiler does not admit these libraries. The Alunan CLI supports plain HTTP. |
| 0522 | [Static TLS archives](adr/0522-static-tls-provider.md) reproduce the client link on arm64 macOS and stop setup on initial seed or reseed refusal. | Standalone tests only. Entropy and directory imports remain outside the Alunan host grant. |
| 0523 | The [memory-only TLS client](adr/0523-tls-client-inputs.md) drops directory and environment imports from the isolated arm64 macOS link. | The link still needs separate entropy and clock authority. HTTPS remains unavailable in `fetch`. |
| 0524 | The [standalone TLS check](adr/0524-tls-admission.md) pins the arm64 macOS build inputs and verifies the four retained entry points and 71 direct imports. | The check covers one link. Programs still lack TLS authority. |
| 0600 | The [store log](adr/0600-store-log.md) validates a transaction before exposing its operations. Both engines match the independent history at all 81 byte cuts. | Recovery assumes a prefix of one append. No filesystem guarantees yet. |
| 0610 | [Positional reads](adr/0610-positioned-file-reads.md) return a checked prefix without changing the open file's sequential offset. | Managed regular files under the existing read grant. The caller handles short reads and concurrent file changes. |
| 0620 | [Store commits](adr/0620-store-commit.md) check the existing log before appending, syncing and closing one frame. Replay stops at the first damaged frame. | One writer and a stable, precreated file. A lost acknowledgement requires reconciliation. The filesystem must preserve the synced prefix. |
| 0630 | [Ordered lookup](adr/0630-store-index.md) finds the latest live value in a complete transaction and returns its byte offsets. | Keep the input, index and returned sequence together. Use the queries to exclude retired slots. |
| 0640 | [Recovery traces](adr/0640-store-recovery.md) preserve every acknowledged transaction and stop at the first incomplete or damaged frame. | Lean proves the property of accepted traces. Both engines exercise 82 concrete logs. Storage must preserve the acknowledged prefix. |
| 0650 | [Store publication](adr/0650-store-publication.md) replaces one complete log while open readers keep the old file. | The exclusive writer must establish equivalent live contents. File and directory sync depend on filesystem guarantees. |
| 0660 | [Store compaction](adr/0660-store-compaction.md) rebuilds the proposed log and compares live keys and values before replacement. | The writer needs exclusive access. One frame per key can increase file size. |
| 0670 | [Indexed file reads](adr/0670-store-query.md) keep the same open file for the scan and the final positioned read. | Rebuilds the index per query. Readers require append or replacement without overwriting existing bytes. |
| 0700 | [JSON diagnostics](adr/0700-check-diagnostics.md) report primary and related source ranges in saved UTF-8 bytes. | First failing root and stage. Read the exit status and stderr for proof or operational failures. |
| 0701 | [Vim diagnostics](adr/0701-saved-diagnostics.md) translate saved UTF-8 byte ranges to LSP positions and editor columns. | One selected saved document. Editing clears marks. Dependency changes require another check. |
| 0702 | [Vim navigation](adr/0702-saved-navigation.md) follows imported functions through aliases and completes public names. | Saved package files only. Each query checks the package. |
| 0703 | [Saved dependency changes](adr/0703-saved-dependencies.md) refresh diagnostics for an unchanged caller. | Only named files are polled. Changes with identical metadata may go unnoticed. |
| 0704 | [Offline API help](adr/0704-api-docs.md) lists public paths, effects and borrow clauses. | Builtins without source have labels. Package queries require a locked native check without external tools. |
| 0705 | [A reviewed tracker lint](adr/0705-issue-lint.md) catches a discarded reply write. | The rule also matches other discarded results. The tracker loads no rule by default. |
| 0710 | [SQLite issue storage](adr/0710-issue-storage.md) saves a versioned edit and its event in one transaction. | The granted Python child has OS access. A lost reply can follow a successful commit. |
| 0720 | [Issue routes](adr/0720-issue-routes.md) require an expected version on edits and render the committed version and event ID. | The HTTP caller must handle duplicate fields, authentication and storage errors. |
| 0730 | The [issue HTTP fixture](adr/0730-issue-http.md) frames one request and rejects duplicate fields. | Fixture replies only. A connection callback cannot launch the SQLite adapter. |
| 0731 | The [issue handler](adr/0731-issue-service.md) checks access before storage. Committed edits return the event bytes. | The caller supplies the role. Lost write replies need reconciliation. Live delivery remains separate. |
| 0732 | [Temporary local roles](adr/0732-issue-sessions.md) borrow two caller buffers and expire after five minutes. | The launcher must keep both fields private. The HTTP fixture still uses sample data. |
| 0733 | The [loopback issue tracker](adr/0733-issue-tracker.md) handles authenticated reads and edits with one long-lived Alunan process. | Python owns the listener and private pipes. Only acknowledged edits enter the callback. A lost reply can hide a committed edit. |
| 0734 | [Live edit delivery](adr/0734-issue-live.md) checks the current role on upgrade and before each send. | Loopback only. Slow peers can lose events. There is no replay. |
| 0735 | [Local tracker telemetry](adr/0735-issue-telemetry.md) counts edits and sends separately. | Only the last 64 event names remain in memory. A send does not confirm receipt. |
| 0800 | [Build phase measurements](adr/0800-application-build-phases.md) separate checking, emission and the native driver for four applications. | Two samples per state on a busy arm64 Mac. Clang and linker CPU time overlap the driver wall time. |
| 0801 | The [WebSocket mask benchmark](adr/0801-websocket-mask.md) tests interpreter output, native C and independent objects before timing. | Measures repeated calls on one buffer. No application speedup or MLIR result follows from these C samples. |
| 0900 | The [four-byte mask](adr/0900-checked-mask-mlir.md) lowers one checked call through MLIR and LLVM on arm64 macOS. | The object requires four separate key bytes. Application calls still use the C backend. |
| 0901 | [Unchanged native builds](adr/0901-unchanged-native-builds.md) can restore a verified executable after checking and C emission. | Only eligible arm64 macOS builds with the default Xcode toolchain can reuse an image. Linked imports are always checked. |
| 0902 | [Cold server checks](adr/0902-websocket-checking.md) trace repeated arithmetic proofs and compare cached edits with clean checks. | Skipping two queries broke valid guarded reads. The symbolic checks remain in place. |
| 0903 | [Explicit nonempty group checks](adr/0903-uri-cost.md) reduce the IPv6 parser’s solver work by 22% on the WebSocket server. | The host corpus covers 11,639 cases. The 500 ms cold check target remains open. |
| 1000 | The [agent benchmark](adr/1000-agent-tasks.md) fixes ten tasks and rotates the starting language for each one. | The runner checks observable results. Missing session data stays unknown. |
| 1001 | [One braced list rule](adr/1001-language-audit.md) parses enum variants, match arms and named fields. | Record constructors still require a field. A split can bind a remainder. |
| 1002 | The [live loan diagnostic](adr/1002-loan-origins.md) identifies the conflicting write, last use, borrow and owner declaration. | An anonymous temporary has no declaration to label. |
| 1100 | The [library inventory](adr/1100-library-inventory.md) records 250 declaration paths, 59 implicit names and their callers. | Moving 151 paths into packages is a proposal. Import checks alone cannot show whether a name works as a type. |
| 1101 | The [Base64 package](adr/1101-base64-package.md) encodes into caller storage under an ordinary path dependency. | A short buffer can retain whole output blocks. A path lock identifies the location and version, so local source changes still take effect. |
| 1102 | [Ordered byte ranges](adr/1102-ordered-bytes.md) store the latest value for each byte key. | The caller must keep the original bytes, live count and sequence together. |
| 1103 | [Whole-file reads](adr/1103-file-reader-package.md) return an owned buffer through a locked package. | The caller supplies the allocator and directory grant and handles close failure. |
| 1104 | [A local package index](adr/1104-local-package-index.md) restores reviewed versions and transitive sources for a locked offline build. | The initial tree and receipt must be trusted. The index cannot authenticate a publisher. |
| 1105 | The [byte field package](adr/1105-byte-fields.md) returns bounded offsets and borrowed views. It uses the core byte search. | The caller needs a locked dependency and must retain the input. |
| 1106 | [Measure a minimal client](adr/1106-package-footprint.md) with Base64 absent, locked but unused, and called. | The direct imports and linked sizes describe arm64 macOS. Installation used a private archive on one machine. |
| 1107 | [WebSocket handshake digest](adr/1107-handshake-digest.md) writes exactly 20 bytes in a locked package. | The caller validates the key and assembles the challenge. |
| 1200 | The [language reference](adr/1200-language-reference.md) pairs integer and short-circuit rules with observable cases. | WASI checks types and widths. The execution comparison covers two native-host engines. |
| 1201 | [Ownership cases](adr/1201-ownership-conformance.md) check moves, loan lifetimes and deferred cleanup. | The native probe observes releases. The interpreter exposes program output and status. |
| 1202 | [Effect declarations and grants](adr/1202-effect-conformance.md) separate static requirements from runtime authority. | The store runs natively. Missing and unusable grants can both exit 2. |
| 1203 | [Module conformance](adr/1203-module-conformance.md) covers visibility, aliases, re-exports and locked package names. | Editing a path dependency can change the output without changing its version or lock. |
| 1204 | [Scoped worker cases](adr/1204-worker-conformance.md) check exclusive access, joining and the bytes visible to the parent. | The native host probe controls the worker count. It covers selected schedules. |
| 1205 | [Recoverable errors](adr/1205-error-conformance.md) preserve row identity through conversion and propagation. | The preview stops on the first failure. The caller chooses the exit code. |
| 1206 | [Grammar and precedence](adr/1206-grammar-conformance.md) pin syntax errors and the values printed by two groupings. | The cases cover selected edits to the line reader and two small programs. |
| 1207 | [Type inference](adr/1207-type-conformance.md) uses the expected type at a call and the initializer at an unannotated local. | A later call cannot change the inferred type. Cases cover named callbacks and record constructors. |
| 1300 | [Checked scalar graphs](adr/1300-checked-scalar-mlir.md) lower ordinary calls and branches to MLIR. | Only standalone arm64 Mac cases. Fixed inputs allow constant folding. |
| 1301 | [Runtime argument counts](adr/1301-runtime-arguments.md) exercise the task status guard in the interpreter, C and MLIR. | Only length is available. The program cannot yet read an argument through MLIR. |
| 1302 | [The masking proof](adr/1302-mask-correspondence.md) compares bytewise stores with the vector prefix and scalar tail. | The instruction mapping is trusted. The proof excludes machine arithmetic, memory and LLVM. |
| 1303 | [Guarded argument reads](adr/1303-argument-bytes.md) lower through MLIR after both count and byte bounds hold. | Only constant indices on forward paths in the arm64 macOS comparison. |
| 1304 | [Indexed scans](adr/1304-indexed-scan.md) carry a checked byte bound around a loop and stop at the first delimiter. | Standalone arm64 macOS comparison for a complete process argument. Substrings need an explicit length. |
| 1305 | [Borrowed byte ranges](adr/1305-borrowed-slices.md) pass a pointer and a length through MLIR calls and branches. | Read-only constant endpoints on arm64 macOS. |

### What changed after writing the WebSocket pair

The [earlier stream interface](adr/0083-scoped-streams.md) selected
a socket through worker state. The [server](../examples/websocket/src/bin/server.alu)
now receives a loan and passes it through the protocol to every I/O
operation. An incomplete frame used to hold up other connections.
The [scheduler](adr/0089-connection-scheduling.md) now saves the stack
and array cursor of each suspended connection. The test pauses
fragmented messages after 1,048,575 bytes and finishes them in reverse
order. It also checks progress on a single permitted CPU.

The admission test fills all 32 slots per worker, then releases one
stream. The queued client completed its exchange after the release
with 576 streams on macOS and 256 on both Linux targets. The same
test passed with 32 and 64 streams under restricted Linux CPU affinity.

The [client](../examples/websocket/src/bin/client.alu) uses
[bind](adr/0088-bound-callbacks.md) to carry immutable parameters.
The network provider knows nothing about command arguments or message
formats. The client binds a slice of the input buffer directly.
The [checker](adr/0088-bound-callbacks.md#local-byte-views) rejects
overlapping writes until the socket scope returns. The
[frame parser](../examples/websocket/src/frames.alu) now reports
malformed and truncated lengths as separate errors. The earlier
implementation reserved two integers above the maximum message size.

Checking the worker stop flag after the frame loop could append a
second close or put close bytes inside a partial echo. The server
now matches [cancellation](adr/0123-transfer-cancellation.md) on the
read that stopped. The [test provider](../examples/websocket/shutdown.c)
interrupts an echo after two payload bytes. The peer checks that those
two bytes end the stream. The client also exits on a signal while
waiting for stdin or writing a reply to a full pipe.

The first client and server needed a host effect for local byte
operations. The [frame code](../examples/websocket/src/frames.alu)
now uses [core byte operations](../src/library/bytes.alu). The upgrade
uses [SHA-1](../examples/handshake-digest/src/lib.alu) and [Base64](../examples/base64/src/lib.alu)
in Alunan. The codec fixture imports no host services under either
WASI profile. Entropy still requires a provider.

### Host and library evidence

The [library sources](../src/library) use ordinary module resolution.
The compiler includes a helper only when a program references it.
Search [the export list](../src/adr_0070_core_by_default.rs) for its
path and [the service declarations](../src/adr_0071_host_environments/services.alu)
for its host boundary.

The [binding check](adr/0071-host-environments.md#prototype-evidence)
checks concrete host calls in private helpers and selected dependencies
even when the entry never calls them. `explain --host` follows calls from
the entry to report the grants needed at launch. Each reachable host
operation identifies its declaration and adapter. The
[admission check](adr/0074-trusted-declarations.md#prototype-evidence)
covers the operation table and provider sources before proof lookup.
The [link checks](adr/0071-host-environments.md#linked-imports) reject
unexpected native symbols and WASI interfaces before installing a build.

The POSIX provider implements the operations behind the twelve
[first milestone requests](host/contracts.md#operation-list). Wall
readings retain signed Unix seconds and a nanosecond fraction.
Elapsed time requires two monotonic marks. A caller cannot construct
a mark from a wall reading.
The [provider tests](../tests/library/provider-errors.alu) distinguish
clock failures from entropy failures and check the cause after a partial
fill. The [standard stream helpers](host/library.md#bounded-standard-input-and-output)
and file copy report confirmed progress. [TCP helpers](adr/0116-tcp-transfer-errors.md)
also preserve the read or write error.
The adapters do not expose all portable causes. The [directory launch decision](adr/0085-directory-launch.md)
defines the platform-specific confinement checks. The wider
[registry](host/registry.md) includes proposed and internal operations.

The [Rust imports](adr/0090_rust_support/README.md) and
[formal verification](adr/0100_formal_verification/README.md)
proposals arrived after the original audit. The checks below use
the built-in providers. They establish no Lean or Veil proof.

### Reproduce the checks

Install stable Rust and `nightly-2026-11-25` through rustup for the
[Rust integration tests](../tests/packages/rust.rs).
Run `cargo test --locked` and `cargo test --release --locked`.
Run `cargo build --locked --release` before
`python3 docs/research/pilot/corpus.py`. The [corpus](research/pilot/corpus.py)
compares output, diagnostics and exit status across both engines.
Each standalone fixture in `examples/` and `tests/programs/` needs a
`main` or an [expected rejection](../tests/programs/rejections.txt).
The two workspaces have their own live checks.
Run `sh examples/websocket/verify-all.sh` on arm64 macOS for the
[six WebSocket configurations](../examples/websocket/README.md#repeat-the-checks).
Run `python3 tests/native-imports.py` with Zig on PATH for both Linux
targets. On arm64 macOS it also uses Xcode's command line tools. The
[test](../tests/native-imports.py) substitutes executables that write
to stdout, poll for space, sync a file, resolve a host name, receive
socket data or send it.
It checks that the original file survives. In a two-binary package it
also rejects an unexpected server import after the client passes.
Both installed files must retain their original bytes.

| Target | Evidence |
| --- | --- |
| aarch64-apple-darwin | [WebSocket test](../examples/websocket/verify.py) in a normal build and with AddressSanitizer and UndefinedBehaviorSanitizer. The process started 18 workers. A client completed an exchange during 18 partial upgrades. Then 72 peers exchanged messages, a 32 MiB transfer resumed and 36 live peers received close code 1001. Only the listener remained after abrupt disconnects. The process exited and the port rebound. |
| aarch64-unknown-linux-gnu, x86_64-unknown-linux-gnu | The same client and server suite ran in isolated Linux containers with eight online CPUs, 32 concurrent peers and 16 live peers at shutdown. Docker Desktop translated the x86-64 run on Apple silicon. With Linux arm64 restricted to CPU 0 or CPUs 0 and 2, the server started one and two workers respectively. A [separate fixture](adr/0082-scoped-parallelism.md#checks) simulates a sparse affinity mask and partial thread startup. |
| wasm32-wasip2, wasm32-wasip3 | Wasmtime executed both [station commands](../examples/weather/verify.py). The components export the corresponding versioned run interface and import no services. The [WASI checks](../tests/wasi.py) verify exact imports, clocks, entropy, early input release and a 1,048,577-byte round trip. A [Node.js test](../tests/wasi-clocks.mjs) supplies the high bit of the seconds field to both adapters. The 0.2 adapter returns Range. The 0.3 adapter preserves the negative second. |
| thumbv6m-none-eabi | The [board script](../examples/weather/verify.py) checked 96 traces in Unicorn. They cover 80 combinations of readings, flags and IRQ0 schedules, three arbitration losses, three retries, three lamp faults, two rebindings, four sensor inputs for unsigned arithmetic and one program combining serial loopback, I²C and SPI transactions and a PWM control loop. Four incorrect linked layouts failed before installation. No hardware was flashed. |

## Original audit

**Verdict.** Alunan has a working single-threaded language for the grep
pilot and related programs on arm64 macOS. Its strongest evidence covers
explicit effects, ownership, cleanup and checked byte access. I would
ship a narrowly documented preview after the [release checks](#release-checks).
I would keep the general package, host and concurrency contracts provisional.

This audit covers commit `f0d94d7` plus the working tree's documentation
through ADR 0081. The [index](README.md#architecture-decision-records)
contains 60 accepted decisions, two accepted for the prototype and 20
proposals. Those counts describe decisions. The [coverage table](#coverage-by-decision)
tracks implementation separately. No ADR changes status in this review.

| Coverage of the named behavior | Records |
| --- | ---: |
| Verified in this run | 22 |
| Partial implementation | 46 |
| Design only | 12 |
| Conflicting rules | 1 |
| Reader review | 1 |

The rows have different scope. A passing index check and a complete
memory model would each occupy one row. These counts cannot measure
a percentage of language completion.

## Decisions to make first

### 1. Preserve smaller trait implementations

[ADR 0006](adr/0006-traits-and-effects.md#effects-on-trait-methods)
checks the full trait contract at every call and permits an implementation
to declare fewer effects. [ADR 0079](adr/0079-trait-method-effects.md#checking-declarations)
requires equality after substitution. That would reject the existing
[Silent implementation](../tests/programs/trait-effect.alu), which needs
neither Audit nor Emit despite implementing Reporter.

**Recommendation.** Keep the trait signature as the caller's upper
bound. Select an implementation by type, substitute its declared effect
arguments, then allow its ordinary service requirements to be a subset.
Keep the [control effects](adr/0001-typed-effects.md#which-requests-can-skip-the-next-statement)
that determine exits explicit. Test a silent implementation, a reordered
implementation and an extra request. A concrete call must preserve the
trait promise even when its body does less.

There is a second distinction. In the [callback example](../tests/programs/callback-bound.alu),
`write` needs Stdout and `ignore` needs nothing. Both satisfy the same
callback parameter `E`. ADR 0079 requires equal sets for two trait
bounds sharing `E`. This can be consistent if callback requirements
accumulate into an upper bound while an implementation supplies a fixed
trait argument. Specify the mixed case before allowing one variable to
serve both roles. Test a callback requiring Stdout beside a writer fixed
to the empty set. Reject widening that writer's fixed argument.

### 2. Separate escaping effects from execution restrictions

| Question | Existing evidence | Decision still needed |
| --- | --- | --- |
| What must the caller supply? | [Explicit effects](adr/0007-explicit-effects.md) and [named callbacks](../tests/programs/callback.alu) | Carry method effect parameters through trait selection. |
| Can this callback raise past cleanup? | [NoRaise](adr/0050-explicit-propagation.md) checks declared escaping effects. | State the equivalent condition on open methods returning Result or owners. |
| Can it wait inside a handler or cleanup? | [Suspend](adr/0005-suspension.md) and [Stall](adr/0045-termination.md) permit a blocking host call. | Validate [execution restrictions](adr/0081-execution-restrictions.md) through a locally handled request and a deferred release. |

Keep these questions separate. A locally caught panic satisfies NoRaise
but violates a promise never to panic. Reuse effect identities and
diagnostic paths. Before adopting `forbids`, compare a restricted helper
chain against a callback bound alone. Reject a wait hidden by a handler
and accept the same call with an immediate implementation. Measure how
many helper signatures need edits. A change to the selected provider
must invalidate the proof.

### 3. Finish the ownership model before extending execution

[ADR 0024](adr/0024-permission-aliases.md#callback-lifetimes) already
binds a fresh lifetime at each callback invocation. The
[working example](../tests/programs/callback-lifetimes.alu) keeps the
first shared result while the second call reads different storage.
[ADR 0080](adr/0080-callback-lifetimes.md) adds a harder case. The same
mutable storage must be available again while an independent result
survives. Accept a count and an unrelated outer reference. Reject a view
saved in state, a closure or an error. The Rust comparison in that
proposal does not verify those cases in Alunan.

The [ownership roadmap](ownership-correctness.md) separately checks
field choices, loop views, cleanup, split recovery and nested ranges.
Its next case is failed growth or replacement with different allocators.
Run that case before broadening the owner shapes. Check the original
owner, replacement owner, allocator identity and release count after
each failure. A passing byte-view test cannot establish this property.

### 4. Decide what constitutes an executable

I checked a standalone file containing `fn main() -> Unit {}`, the
minimum program in [ADR 0072](adr/0072-program-entry-points.md).
`check` exited 0. `build` exited 2 with the supported signatures.
`run` exited 2 asking for a pattern. The [current launcher](../src/adr_0000_first_compiler.rs)
still selects command, stream and line modes by signature.

Keep source checking available for libraries. Give a selected binary
one entry validation rule and one diagnostic across commands. Decide
which legacy signatures require adapters. Test absent main, report
alone, duplicate roots, unit and integer results, and grant refusal
before startup. The current difference is observable even without a
manifest or hardware provider.

## Library and platform coverage

The [host specification](host/README.md) describes proposed bindings.
Its 421 [registry entries](host/registry.md#host-names) include dispatch
and private actions. Counting these as callable implementations would
overstate coverage. The [compiler effect enum](../src/adr_0001_typed_effects/mod.rs)
and [file operations](../src/adr_0029_scoped_io/append.rs) establish
a much smaller vocabulary. The following comparison covers all eleven
[first milestone requests](host/contracts.md#operation-list).

| Requests | Evidence in this checkout | Required acceptance test |
| --- | --- | --- |
| Stdin.read, Stdout.write | Stream reads and line output run. A line operation is a different contract from a counted short write. | Exercise zero length, partial progress, EOF and error after progress on the exact byte API. |
| FsOpenAppend, FsAppend, FsClose | AppendDir, file ownership, grants and a host table work. | Open under a real scoped directory, handle partial append and prove consuming close on failure. |
| FsOpenRead, FsRead, FsSync | No matching operations in the file operation enum. | Reject a foreign grant and a path outside the allowed tree. Test read and sync failures independently. |
| WallNow, MonoNow, Entropy | No corresponding built-in services in the effect enum. | Test clock identity, monotonic ordering and bounded random fill with refusal cases. |

The scope-only spelling in [host contracts](host/contracts.md) has a
specific meaning under [ADR 0031](adr/0031-grant-identity.md). It allows
any available grant for that policy. Add grant-specific signatures to
tests that claim only one directory can be used. Likewise, keep a
consuming close distinct from a cleanup operation returning a retry owner.
Reusing one name for both would obscure who owns the handle on failure.

The [target plan](adr/0069-compilation-targets.md) lists six targets.
Only the arm64 macOS native pilot was exercised here. Require independent
[provider verification](host/verification.md) for each enabled profile.
A Linux inventory, a WASI declaration and a chip description each give
a reviewer a contract to check. None supplies executable coverage.
For the [core default](adr/0070-core-by-default.md), build an empty
program and a byte-only matcher, inspect their imports and then add one
allocator and one output provider separately. Record the added symbols
and bytes. The current built-in library cannot establish that guarantee.

## Missing or underspecified contracts

Missing means this review found no general decision for the question.
Underspecified means a decision or prototype covers only part of it.

| Area | Finding | Smallest useful test or decision | When it matters |
| --- | --- | --- | --- |
| Type and expression semantics | Underspecified. The [compiler types](../src/adr_0059_compiler_data.rs) enumerate special cases for views, pairs, errors and owners. | Publish the supported type combinations, evaluation order, integer conversions, float behavior and overflow rules. Check interpreter and C agreement at boundaries. | Preview |
| Generic data and dispatch | Underspecified. Trait, policy, lifetime and allocator parameters have working subsets. | Put two independent policies and owned values in one generic record. Specify inference, coherence, bounds and which layouts require specialization. Defer erased dispatch and associated types until a caller needs them. | Reusable libraries |
| Closures | Missing general capture and invocation rules. Named functions and handler captures work. | Compare borrowing, moving and consuming a captured buffer. Reject a second call after consumption and escape of a borrowed capture. | Before accepting closure syntax |
| Modules and packaging | Proposed. Direct file imports lack the full crate and dependency model. | Build a two-package application and reject private construction through a re-export, dependency cycles and stale resolution. | Package release |
| Aliasing across threads | Missing general transfer, sharing and memory ordering rules. | Define which owners can move between threads, which references can be shared and which operations publish writes. Reject a data race before exposing shared mutation. | Before threads or multicore |
| Suspension and cancellation | Underspecified. The marker is checked. Continuations and a scheduler remain open. | Suspend a borrowed write. Cancel before and after submission. Prove exactly one cleanup and no reuse before terminal completion. | Before asynchronous providers |
| Layout and foreign calls | Missing public representation and foreign-call contracts. [Interop ideas](../IDEAS.md) are exploratory. | Specify layout, alignment, symbol identity, ownership, unwind boundaries and failure translation for one borrowed byte call. | Before public FFI |
| Compile-time execution and reflection | Proposed evaluation, no general reflection contract found. | Define deterministic inputs, resource limits and cache invalidation for one pure call. Defer general code generation. | Optional extension |
| Interrupts and DMA | Interrupt API proposed. General asynchronous transfer ownership remains open. | Attempt cancellation during a transfer. Forbid reuse until the device stops touching memory. Check stack bounds and teardown independently. | Hardware release |

## Release checks

I recommend a first preview scoped to the existing single-threaded
arm64 macOS command workflow. This is a proposed release boundary.
It does not change the language's long-term goals.

1. **Freeze the supported subset.** Publish a small conformance matrix
   for source imports, entry signatures, supported types, exits and
   built-in services. Give every unsupported combination a diagnostic.
   Resolve the entry mismatch or distinguish a source check from an
   executable check in the command contract.
2. **Protect existing programs.** Keep smaller trait implementations
   working and record how shared effect parameters bind. Run the
   callback and owner cases above in both engines where supported.
   Require independent expected verdicts for accepted and rejected
   programs. Keep unverified extensions unavailable.
3. **Verify the shipped artifact.** Repeat the [distribution trial](implementation.md#after-the-pilot)
   on a second clean arm64 Mac. Run the same command corpus under
   interpretation and both native optimization levels. Check diagnostic
   parity after an incremental edit and a clean rebuild.
4. **Gate subsequent claims separately.** Require the core-only import
   check before claiming a default without std. Require provider tests
   before advertising host coverage. Keep packages, public FFI, threads,
   suspension at runtime and hardware APIs outside the preview until
   their respective evidence exists.

## Verification record

I ran `uv run --no-project --with cmake cargo test --locked` on arm64
macOS. Of 837 tests, 834 passed and none failed. The three ignored
tests measure move query, source site and Polonius costs in release
mode. I did not run those benchmarks, the separate corpus scripts,
a second-machine installation or physical device tests.

| Suite | Passed |
| --- | ---: |
| Compiler unit tests | 406 |
| [Command line](../tests/cli.rs) | 75 |
| [Distribution](../tests/distribution.rs) | 1 |
| [Incremental checks](../tests/incremental.rs) | 160 |
| [Native execution](../tests/native_grep.rs) | 192 |

I also used the resulting debug compiler on temporary source files.
To repeat a source probe, save the indicated fragment as the complete
file and run `target/debug/alunan check FILE`. For the entry probe,
also run `target/debug/alunan build FILE -o OUTPUT` and
`target/debug/alunan run FILE` with no program arguments.

| Input | Observation |
| --- | --- |
| [Fixed trait effects](../tests/programs/trait-effect.alu), [shared callback parameter](../tests/programs/callback-bound.alu), [fresh callback inputs](../tests/programs/callback-lifetimes.alu) | All three pass checking. |
| `fn main() -> Unit {}` | Checks successfully. Neither build nor run accepts this command. |
| `trait Writer<E> { fn write(&self) -> Unit needs E; }` | The parser expects the body after the trait name. |
| `fn tryNow() -> Unit forbids Wait {}` | The parser rejects the proposed clause. |
| `mod log;` and `use std::io::Stdout;` in separate files | Both forms fail to parse. |
| `fn read() -> Unit needs FsRead<Logs> {}` and `fn now() -> Unit needs MonoNow {}` | The compiler reports unsupported effects. |
| `target/debug/alunan targets` | Prints usage with file commands. |

A failed syntax probe establishes that the spelling is unavailable.
The [type representation](../src/adr_0059_compiler_data.rs),
[callback resolver](../src/adr_0036_compiler_architecture/resolve/callbacks.rs),
[callback lowering](../src/adr_0036_compiler_architecture/lower/callbacks.rs)
and [effect definitions](../src/adr_0001_typed_effects/mod.rs) identify
which related mechanisms already exist.

## Coverage by decision

The decision column follows each numbered file. Prototype means
accepted for the prototype. **Verified** means the named behavior
has passing executable evidence. **Partial** means
related behavior runs with a material gap. **Review** identifies a
principle evaluated by readers. **Design** means the proposed contract
lacks an end-to-end implementation here. **Conflict** marks incompatible
rules requiring a decision. A test filter is one reproducible starting
point per row. The [implementation checklist](implementation.md#verification-rules)
records additional criteria and module names.

Run `cargo test --locked FILTER` with the last column's value. Each
listed filter matched at least one passing test in this run. Filters
on partial and conflicting rows exercise the existing behavior only.
`None` means no filter was selected for the proposed contract.

### 0000 to 0020

| ADR | Decision | Coverage | Evidence and remaining work | Test filter |
| --- | --- | --- | --- | --- |
| [0000. First compiler](adr/0000-first-compiler.md) | Accepted | Verified | Both engines run grep. Keep command, stream and per-line fixtures until entry migration. | `grep_pilot` |
| [0001. Typed effects](adr/0001-typed-effects.md) | Accepted | Partial | Named callbacks and handlers propagate effects. Capturing closures and generic function values lack a general contract. | `adr_0001` |
| [0002. Definition identity](adr/0002-definition-identity.md) | Proposed | Design | Decide recursive definition identity and address format before promising stable content addresses. | None |
| [0003. Compile-time evaluation](adr/0003-compile-time-evaluation.md) | Proposed | Design | Define which inputs a build may evaluate and how failures surface. Numeric proof evaluation covers a narrower case. | None |
| [0004. Allocation](adr/0004-allocation.md) | Accepted | Partial | Growth, failure and arena reset work. Check replacement failure with distinct allocator identities. | `adr_0004` |
| [0005. Suspension](adr/0005-suspension.md) | Accepted | Partial | Signatures and handlers track Suspend. No scheduler, continuation storage or cancellation model. | `suspension_effects` |
| [0006. Traits and effects](adr/0006-traits-and-effects.md) | Accepted | Verified | Fixed trait contracts permit smaller implementations. Preserve this behavior in 0079. | `trait_effect` |
| [0007. Explicit effects](adr/0007-explicit-effects.md) | Accepted | Verified | Public and private helpers declare effects. Direct imports check the same rule. | `require_effect_at_the_request` |
| [0008. Source readability](adr/0008-source-readability.md) | Accepted | Review | Source tracing has reader trials. Repeat them when replacing direct imports with re-exports. | See review |
| [0009. Recoverable errors](adr/0009-recoverable-errors.md) | Accepted | Partial | Scalar and owned failures propagate. Specify the supported nesting and mapErr conversions. | `propagation_skips` |
| [0010. Unused return values](adr/0010-discard.md) | Accepted | Verified | Explicit discard checks ordinary results and owners. Keep rejection of abandoned obligations. | `explicit_discard` |
| [0011. Memory safety](adr/0011-memory-safety.md) | Accepted | Partial | Bounds and live loans cover the pilot. Establish escape and race rules before adding concurrent execution. | `reject_unsafe_edits` |
| [0012. Ownership](adr/0012-ownership.md) | Accepted | Partial | Last use and returned dependencies work for views. Test every new reference-carrying aggregate. | `shared_arguments` |
| [0013. Moves and copies](adr/0013-moves-and-copies.md) | Accepted | Verified | Explicit moves and copies distinguish owning fields. Keep nested owner rejection. | `a_release_consumes` |
| [0014. Explicit cleanup](adr/0014-explicit-cleanup.md) | Accepted | Partial | Cleanup works across multiple exits. Extend the independent model to failed replacement and transfers. | `adr_0014` |
| [0015. Chained cleanup](adr/0015-chained-cleanup.md) | Proposed | Design | Choose whether chained release adds enough over defer. Recheck callback syntax and NoRaise against 0050. | None |
| [0016. Typed blocks](adr/0016-typed-blocks.md) | Accepted | Partial | Typed attempts select the nearest boundary. Specify combinations of nested results and escaping exits. | `nested_attempts` |
| [0017. Union types](adr/0017-union-types.md) | Accepted | Partial | Scalar and error unions work. Ownership and lifetime rules for arbitrary union members remain open. | `adr_0017` |
| [0018. Work and cleanup results](adr/0018-finish.md) | Accepted | Partial | Combined failures preserve supported payloads. Define the allowed owner and retry combinations. | `work_count` |
| [0019. Ownership after cleanup](adr/0019-cleanup-ownership.md) | Accepted | Partial | A failed close can leave a retry owner under some contracts. Distinguish those from consuming file close. | `failed_close` |
| [0020. Pattern matching](adr/0020-pattern-matching.md) | Accepted | Partial | Exhaustive arms handle selected scalar unions and errors. Define coverage for richer payloads before admitting them. | `adr_0020` |

### 0021 to 0040

| ADR | Decision | Coverage | Evidence and remaining work | Test filter |
| --- | --- | --- | --- | --- |
| [0021. Typed remainders](adr/0021-typed-remainders.md) | Accepted | Partial | Remainders preserve named fields. Test splits containing independently scoped owners. | `typed_remainders` |
| [0022. Receiver fields](adr/0022-receiver-fields.md) | Accepted | Partial | Receiver permissions constrain field access. Verify returned field dependencies through generic methods. | `receiver_fields` |
| [0023. Mixed field borrows](adr/0023-mixed-field-borrows.md) | Accepted | Partial | Mixed field loans support writes and growth. Extend checks to combinations of independent resources. | `mixed_field_borrows` |
| [0024. Permission aliases and lifetimes](adr/0024-permission-aliases.md) | Accepted | Partial | Named callback lifetimes and stored views work. Compare repeated mutable lending with 0080. | `callback_lifetimes` |
| [0025. Bytes and text](adr/0025-bytes-and-text.md) | Accepted | Verified | Borrowed UTF-8 views, byte boundaries and search have executable checks. | `adr_0025` |
| [0026. Owned strings](adr/0026-owned-strings.md) | Accepted | Verified | Owned string growth, views and release have executable checks. | `owned_strings` |
| [0027. Allocator identity](adr/0027-allocator-identity.md) | Accepted | Partial | Identity survives fields and callbacks. Test failed growth and replacement with two allocators. | `adr_0027` |
| [0028. Resource effects](adr/0028-resource-effects.md) | Accepted | Verified | Allocation, release and arena reset remain distinct permissions. | `growth_requires_an_explicit` |
| [0029. Scoped file I/O](adr/0029-scoped-io.md) | Accepted | Partial | Append operations use a host table. Real directory traversal and the wider filesystem contract need provider evidence. | `adr_0029` |
| [0030. Generic scopes](adr/0030-generic-scopes.md) | Accepted | Partial | Policy identity survives forwarding. Specify records with multiple independent file policies. | `adr_0030` |
| [0031. Grant identity](adr/0031-grant-identity.md) | Accepted | Verified | Files and handlers retain distinct grants. Keep the explicit difference between scoped and grant-specific effects. | `grant_identity` |
| [0032. Compile-time enforcement](adr/0032-compile-time-enforcement.md) | Accepted | Verified | Count proofs and grant identity erase in tested output. Inspect new features separately. | `static_erasure` |
| [0033. Checked paths](adr/0033-checked-paths.md) | Accepted | Verified | Direct byte predicates guard opens. Other algorithms can require a checked raw operation. | `checked_paths` |
| [0034. General refinements](adr/0034-general-refinements.md) | Accepted | Partial | Numeric and byte predicates work. Define a supported decidable fragment and failure behavior for extensions. | `adr_0034` |
| [0035. Library policies](adr/0035-library-policies.md) | Accepted | Partial | Nominal policies and byte constants work. General trait constraints and cross-crate privacy need decisions. | `nominal_structs` |
| [0036. Compiler architecture](adr/0036-compiler-architecture.md) | Accepted | Partial | Both engines share a graph. Verify each new operation before relying on equivalent behavior. | `adr_0036` |
| [0037. Incremental compilation](adr/0037-incremental-compilation.md) | Accepted | Partial | Proof reuse works. Parsing and resolution still rerun. Broader reuse is an optimization. | `incremental_edits` |
| [0038. Cache lifetime](adr/0038-cache-lifetime.md) | Accepted | Verified | Disk entries separate versions and budgets. Revisit inputs for packages and providers. | `disk_cache` |
| [0039. Native backend](adr/0039-native-backend.md) | Accepted | Verified | Native C11 output runs on arm64 macOS. Other target rows require independent backends or validation. | `native_grep_matches` |
| [0040. Compiler distribution](adr/0040-compiler-distribution.md) | Accepted | Partial | A copied compiler works locally. Repeat distribution checks on a second clean machine. | `copied_compiler` |

### 0041 to 0064

| ADR | Decision | Coverage | Evidence and remaining work | Test filter |
| --- | --- | --- | --- | --- |
| [0041. Indexing and arithmetic](adr/0041-indexing-and-arithmetic.md) | Accepted | Verified | Index, slice and intermediate unsigned arithmetic checks run on the pilot. | `adr_0041` |
| [0042. Reusable indices](adr/0042-reusable-indices.md) | Accepted | Verified | Successful lookup can return a reusable checked index. | `reusable_indices` |
| [0043. Refinement aliases](adr/0043-refinement-aliases.md) | Accepted | Verified | Numeric aliases and byte policies preserve arguments and reject conflicting substitutions. | `refinement_aliases` |
| [0044. Pure functions in types](adr/0044-pure-functions.md) | Accepted | Verified | Numeric helper contracts support bounds. This does not imply a general compile-time evaluator. | `pure_bounds` |
| [0045. Termination](adr/0045-termination.md) | Accepted | Partial | Loop and tail-call evidence covers specific forms. Preserve conservative failure for unproved progress. | `adr_0045` |
| [0046. No normal return](adr/0046-never.md) | Accepted | Verified | Permanent calls and event loops account for live owners at the handoff. | `adr_0046_never` |
| [0047. Process termination](adr/0047-abort.md) | Accepted | Verified | Abort bypasses cleanup and remains visible through callbacks. | `abort` |
| [0048. Panic recovery](adr/0048-panic-recovery.md) | Accepted | Partial | Selected catches work. Preserve restrictions on mutable state across recovery. | `panic` |
| [0049. Typed raises](adr/0049-typed-raise.md) | Accepted | Partial | Exact typed catches work. Specify deeper result nesting and payload ownership before expanding them. | `typed_raise` |
| [0050. Explicit propagation](adr/0050-explicit-propagation.md) | Accepted | Verified | Named callbacks forward control effects and enforce NoRaise. Align fallible generic methods with this rule. | `callback_bound` |
| [0051. Cleanup on failure](adr/0051-error-cleanup.md) | Accepted | Partial | Error cleanup covers selected owned resources. Verify every new combination of exit and release. | `errdefer` |
| [0052. Cleanup on scope exit](adr/0052-defer.md) | Accepted | Partial | Deferred actions reserve owners. Define support for more general release signatures before accepting them. | `deferred_releases_run_in_reverse_order` |
| [0053. Conditional borrows](adr/0053-conditional-borrows.md) | Accepted | Partial | Guards preserve conditional loans. Extend the model across mutations and loop-carried views. | `adr_0053_conditional_borrows` |
| [0054. Borrow conditions](adr/0054-borrow-conditions.md) | Accepted | Partial | Numeric conditions narrow conflicts. Reject overlap when a fact expires on a loop edge. | `adr_0054_borrow_conditions` |
| [0055. Disjoint byte borrows](adr/0055-disjoint-borrows.md) | Accepted | Partial | Disjoint ranges and byte references work. Check return lifetimes for individual references. | `adr_0055` |
| [0056. Mutable slice results](adr/0056-slice-results.md) | Accepted | Partial | Slice pairs retain disjointness and length facts. Separate object compilation is open. | `slice_results` |
| [0057. Contract diagnostics](adr/0057-contract-diagnostics.md) | Accepted | Partial | Diagnostics identify conflicting uses. Test ambiguity and error paths through package boundaries. | `both_commands_show_the_conflict` |
| [0058. Tooling defaults](adr/0058-tooling-defaults.md) | Accepted | Verified | Required checks run for supported commands. See the executable selection gap in 0072. | `tooling_defaults` |
| [0059. Compiler data](adr/0059-compiler-data.md) | Accepted | Partial | Typed arenas and source sites work. Track any missing locations after specialization. | `adr_0059` |
| [0060. Loan analysis](adr/0060-loan-analysis.md) | Accepted | Partial | Loan checks have independent comparisons on subsets. Expand the model before claiming general soundness. | `adr_0060_loan_analysis` |
| [0061. Constraint checking](adr/0061-constraint-checking.md) | Accepted | Partial | Target bounds and solver checks handle arithmetic. Test timeout and unknown outcomes on every new proof kind. | `adr_0061` |
| [0062. Parser architecture](adr/0062-parser-architecture.md) | Accepted | Partial | The generated parser accepts pilot forms. Verify recovery and rejection when adding module and restriction syntax. | `adr_0062_parser_architecture` |
| [0063. Stateful handlers](adr/0063-stateful-handlers.md) | Prototype | Partial | Handlers borrow disjoint sibling slices under constraints. General captures and suspension remain separate work. | `adr_0063_stateful_handlers` |
| [0064. Streaming input](adr/0064-streaming-input.md) | Prototype | Verified | Both engines preserve split lines and check read counts for supported entries. | `adr_0064_streaming_input` |

### 0065 to 0081

| ADR | Decision | Coverage | Evidence and remaining work | Test filter |
| --- | --- | --- | --- | --- |
| [0065. Contract narrowing](adr/0065-contract-narrowing.md) | Proposed | Design | No general contract edit checks every caller. Test caller rechecking and grant preservation before offering fixes. | None |
| [0066. Resource restrictions](adr/0066-resource-restrictions.md) | Proposed | Partial | Scoped append is a precedent. The proposed read capability and narrowing contracts need executable tests. | `grant_identity` |
| [0067. Modules](adr/0067-modules.md) | Proposed | Partial | Direct file imports work. Module declarations, privacy and re-export coherence need crate-level checks. | `source_import` |
| [0068. Packages](adr/0068-packages.md) | Proposed | Design | Specify and implement manifest discovery, graph resolution and reproducible dependency selection together. | None |
| [0069. Compilation targets](adr/0069-compilation-targets.md) | Proposed | Partial | Native pilot only. Target discovery and explicit target selection remain proposals. | `native_grep_matches` |
| [0070. Core by default](adr/0070-core-by-default.md) | Proposed | Design | Demonstrate a core-only image with no implicit service imports and explicit additive libraries. | See review |
| [0071. Host environments](adr/0071-host-environments.md) | Proposed | Partial | Existing built-ins and host tables supply selected operations. General provider resolution and launch reporting remain open. | `scoped_io` |
| [0072. Program entry points](adr/0072-program-entry-points.md) | Proposed | Partial | Current entry selection uses signatures. Migrate to one explicit root and test launch errors consistently. | `source_import_keeps_entry` |
| [0073. Application composition](adr/0073-application-composition.md) | Proposed | Partial | Handler composition works in the pilot. Firmware and simulation still need distinct package and provider graphs. | `stateful_handlers` |
| [0074. Trusted declarations](adr/0074-trusted-declarations.md) | Proposed | Design | Define the provider record format and check content identity, applicability and stale inputs. | None |
| [0075. Hardware packages](adr/0075-hardware-packages.md) | Proposed | Design | Test physical aliases and startup layout with one admitted chip and board. | None |
| [0076. Portable hardware interfaces](adr/0076-portable-hardware-interfaces.md) | Proposed | Design | Prove one driver works with a script and a hardware endpoint before stabilizing the HAL. | None |
| [0077. Register access](adr/0077-register-access.md) | Proposed | Design | Check volatile access sequences, barriers and completion against a real provider. | None |
| [0078. Interrupts and concurrency](adr/0078-interrupts-and-concurrency.md) | Proposed | Design | Require callback checks, exclusion, teardown and nesting evidence before lending interrupt state. | None |
| [0079. Trait method effects](adr/0079-trait-method-effects.md) | Proposed | Conflict | Reconcile exact method effects with the accepted subset rule and distinguish repeated effect parameters. | `trait_effect` |
| [0080. Callback lifetimes](adr/0080-callback-lifetimes.md) | Proposed | Partial | Fresh binders already work for byte results. Persistent mutable state and closure escapes need Alunan cases. | `callback_lifetimes` |
| [0081. Execution restrictions](adr/0081-execution-restrictions.md) | Proposed | Design | Specify execution promises across abstract service calls and handlers. The grammar rejects forbids today. | See review |
