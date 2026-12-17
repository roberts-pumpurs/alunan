# 0229. Run built-in and project lints on checked Alunan source

Status: Proposed

Primary scope: [Compiler and tooling](README.md#compiler-and-tooling).

## Question

Why can the WebSocket client ignore a failed write to standard error?
Can a team require a reason at that line?

```sh
rg -n 'mod command|fn fail|discard Stderr.line|needs Stderr' examples/websocket/src/bin
rg -n 'zzAluHostStderr|fn line' src/adr_0071_host_environments/services.alu
rg -n 'Statement::Eval|discard::check_statement' src/adr_0036_compiler_architecture/lower.rs
rg -n 'unused|cannot discard' src/adr_0010_discard.rs
```

Follow [the client](../../examples/websocket/src/bin/client.alu) into
[`command::fail`](../../examples/websocket/src/bin/command/mod.alu).
It returns the original failure status even if printing the message fails.
The [operation](../../src/adr_0071_host_environments/services.alu) returns
`Result<Unit, WriteError>`. The function declares [`Stderr`](0007-explicit-effects.md)
and [explicitly discards](0010-discard.md) the result. The compiler can
check both facts. Only the project can say whether losing a diagnostic
here warrants review.

## Decision

Ship `alunan lint` with the compiler. With no policy file, run the
default built-ins. Let a workspace add rules written in WebAssembly
text, or WAT. Keep rule source, levels and exceptions in the checkout.
The [prototype](0231-default-lints.md#prototype) runs four warnings by
default. It accepts version 1 policies with built-in levels, including
the optional `alunan/discarded_result` rule, and checks exact exceptions.
[ADR 0246](0246-project-lint-rules.md) implements inspection and approved
project rules for discards. Its interpreter charges for initializing
locals as well as running instructions. Only `lint` runs project rules.

### What can fail

Keep [the same requirements](0058-tooling-defaults.md) for `check`, `build`
and `run`. None runs lints. A lint cannot grant an effect, admit a
[provider](0074-trusted-declarations.md), discharge a proof or change code
generation. A denied lint fails the lint job alone. Teams that require it
run that job in CI.

Give `lint` the file, workspace, package, binary, target and lock selection
of `check`. In the [command driver](../../src/adr_0058_tooling_defaults.rs),
use the check path through `Graph::resolve`, `check` and `plan.execute`,
including [required proofs](0140-required-lean-proofs.md). Preserve their
diagnostics and failure status. On failure, discard collected facts and
run no rules. Never install or start the program.

Lint only the selected roots in `checked[..selected]`. Report on files
owned by each root's crate, including uncalled functions. Exclude imports
from other crates, compiler sources and roots added solely for proofs.
Selecting a binary does not lint its package's library. A standalone file
uses only built-ins and ignores nearby projects.

### Built-ins and exceptions

[ADR 0231](0231-default-lints.md) proposes default warnings for
copy errors. These rules use compiler facts that the extension
interface does not expose.

Start with `alunan/redundant_discard` at `warn`. In a terminated statement
such as `discard log();` where `log` returns `Unit`, suggest removing
`discard`. Keep the call and every effect. Offer that edit only for a
direct call where deleting the keyword and following horizontal space
leaves a valid statement. Give no edit for a comment between the tokens.
Show the suggestion for review. Version 1 never writes source or accepts
plugin edits. Inserting `?` can change which calls run, as the
[writer example](../../tests/programs/explicit-discard.alu) demonstrates.

Reserve default warnings for narrow checks with a local remedy. Leave
`alunan/discarded_result` off by default. It flags every explicit discard
whose operand still has type `Result`. A project can instead select just
diagnostic writes. Project rules start at `off` until the workspace
selects them. Use exact IDs with levels `off`, `warn` or `deny`.
Reject unknown IDs, duplicate definitions and attempts to name compiler
errors. Reserve `alunan/` for built-ins. No wildcard can turn next
release's new warnings into failures.

For a reviewed exception in the client, write this in `fail`.

```text
// lint-expect team/lost_diagnostic because the exit status already reports failure
discard Stderr.line(message);
```

Recognize a whole-line comment immediately above a statement in the
original file. Require one exact ID and a nonempty reason after `because`.
Consume exactly one finding of that ID on that statement, even at `deny`.
Report malformed, ambiguous or unused expectations as lint policy errors.
Ignore expectations for known disabled rules. In standalone mode ignore
project IDs because no project registry applies. The compiler still treats
the line as a comment. Moving the write cannot silence a whole function.

### Write a rule

Save the following as `lints/team/lost_diagnostic.wat`. The rule selects
a discarded `Result` from the resolved standard error line operation.
It does not match a user effect with the same spelling.

```wat
(module
  (memory (export "memory") 1 1)
  (func (export "lint_v1") (param $count i32)
    (local $p i32)
    (loop $next
      (i32.store8 offset=3 (local.get $p)
        (i32.and
          (i32.eq (i32.load8_u (local.get $p)) (i32.const 2))
          (i32.eq (i32.load8_u offset=1 (local.get $p)) (i32.const 1))))
      (local.set $p (i32.add (local.get $p) (i32.const 4)))
      (br_if $next (i32.lt_u (local.get $p)
        (i32.mul (local.get $count) (i32.const 4)))))))
```

Version 1 passes one array per function that contains discards. Sort
the records by original source position within that function. Each
record represents one explicit discard and occupies four bytes starting
at `4 * index` in the exported memory.

| Byte | Meaning |
| --- | --- |
| 0 | Checked operand type after propagation. Other is 0, `Unit` is 1, `Result` is 2. |
| 1 | Direct operation under an optional trailing `?`. Other is 0, `Stderr.line` is 1, `Stdout.line` is 2. |
| 2 | A trailing `?` is 1. Its absence is 0. |
| 3 | The host writes 0. The rule writes 1 to report this statement. |

Collect these facts at [`Statement::Eval`](../../src/adr_0036_compiler_architecture/lower.rs)
after [`check_statement`](../../src/adr_0010_discard.rs) succeeds. Keep the
resolved operation identity and the original statement span there.
[Lowering and erasure](../../src/adr_0036_compiler_architecture/mod.rs)
can lose the distinction between an implicit use and an explicit discard.
Never reconstruct it from optimized instructions. Built-ins read these
facts directly. Only the host retains names, source text and spans.

Require one fixed 64 KiB memory and `lint_v1(i32) -> ()` with the record
count. On return, reject changed input bytes and marks outside 0 or 1.
Read marks against the host's original array. A rule can compare sites in a function
but cannot follow a helper or identify an arbitrary callee. For example,
wrapping `Stderr.line` in `printError` evades this rule. Use a language
contract for a guarantee. A new fact or changed meaning requires another
ABI version. Keep v1 semantics for v1 modules and reject unsupported
versions before execution. Never map an unknown version to the latest.

### Select and review a rule

Use one optional `lints/policy.toml` at the directory containing the
workspace or standalone package lock. The example pins the exact UTF-8
bytes above with LF endings and a final newline.

```toml
version = 1

[levels]
"alunan/discarded_result" = "off"
"team/lost_diagnostic" = "deny"

[rules."team/lost_diagnostic"]
version = "1.0.0"
abi = 1
sha256 = "ed1f9f11b8b5c0ffbbff8cfeacf36fec334b7bceb9a3372d902dd4fdf3d216ee"
message = "Handle the diagnostic write error or explain why it can be lost."
```

1. As the author, put both files in a copy of `examples/websocket`.
   Copy `examples/base64` beside it so the locked dependency resolves.
   Run `alunan lint inspect`. It lists IDs, levels, versions, paths and
   computed hashes without running code. It reports the computed hash
   even when the pin is stale. After review, update the pin and test
   both cases in step 3. Distribute the text and table together.
2. As the consumer, copy both into a checkout of the WebSocket package.
   Search `rg -n 'lost_diagnostic|lint-expect' lints src`. Follow the ID to
   the WAT file and compare the loads with the byte table. Text search
   finds the policy. Reading the numeric tags requires the ABI table.
3. Review the files and run `alunan lint inspect`. On matching pins it
   prints a trust ID. Set `ALUNAN_LINT_TRUST` to that reviewed ID outside
   the checkout. Run `alunan lint --bin client --locked`. Expect a denial
   at `src/bin/command/mod.alu:93`. Add the expectation above and rerun.
   Commit the policy, rule and exception. Pin the Alunan release and the
   reviewed trust ID in CI. Never pipe inspection output into approval.
4. To upgrade, review the source diff, change the rule version and digest,
   retest the fixtures and approve the new ID. A version string alone
   cannot establish which bytes ran.

### Keep lint inputs separate

The [package resolver](../../src/adr_0068_packages.rs) rejects unknown
fields and maintains a version 1 lock for packages, Rust and verification.
Keep that format. `--locked` still checks the program graph. The policy
itself pins lint sources, so there is no second resolution step. Require
matching pins even without `--locked`. Ignore member and dependency
policies. Never fetch, compile a package, search user directories or run
a [build hook](0090_rust_support/0098-build-execution.md) to find a rule.

Parse a strict versioned table. Each extension ID has two lowercase ASCII
identifiers separated by one slash. Resolve it only as `lints/<id>.wat`.
Apply the [vendored file rules](0217-vendored-sources.md) to policy and
module paths. Reject symlinks, escapes and nonregular inputs. Hash and
interpret the same snapshot. Extend [output protection](0169-build-inputs.md)
to reserve the root `lints` directory and protect existing policy and rule
files against hard-link aliases, even for an unrelated binary build.

Compute the trust ID as lowercase hex SHA-256 over the UTF-8 prefix
`alunan-lint-v1` followed by the exact policy bytes.
The policy already contains every module digest. Require this trust ID
for any enabled extension. If supplied, reject a mismatch or missing
policy even if all rules were removed. The ID travels across checkouts
because rules have no access to the project directory. A pin cannot
establish who wrote the rule or whether its advice is right.

### Bound execution and report failures

Validate each enabled module once per invocation in a toolchain-supplied
interpreter. Accept only integer Wasm 1.0 instructions with the exports
above. Reject imports, start functions, tables, memory growth and data
segments. Reject binary or quoted modules embedded in WAT.
Give each function a fresh instance. No WASI, filesystem, network, clock,
randomness, inherited environment, target grants or compiler callbacks
reach the rule. The interpreter and validator remain trusted host code.
A rule can reveal facts through its marks, so keep literals and unrelated
source out of the input.

Cap policy and module files at 256 KiB each. Limit a policy to 32 modules,
parser nesting and call depth to 64, and the interpreter stack to 1 MiB.
Charge one fuel unit per executed instruction, with 1,024 units per
function plus 128 per record. These proposed limits allow a short
setup and a linear scan. A page fits 16,384 records. Fail on overflow.
Use deterministic [instruction budgets](https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html)
so host load cannot change a finding. Reuse one fact collection across
rules. Skip empty batches. Keep no persistent lint cache. Commands other
than `lint` allocate no lint facts and load no modules.

Use the [diagnostic renderer](../../src/adr_0057_contract_diagnostics.rs)
and [original span mapping](../../src/adr_0007_explicit_effects/sources.rs)
with a separate finding type. The host supplies severity, ID, version,
primary label and the policy's single-line message. Reject control
characters. Sort by workspace-relative file, original half-open byte
range, ID and message. Deduplicate identical findings before expectations.
Render to stderr, for example `deny[team/lost_diagnostic@1.0.0]` at the
discard with the reviewed message. Exit 0 for warnings alone, 1 for any
remaining denial and 2 for invalid policy or incomplete lint execution.

On a bad pin, absent approval, incompatible ABI, trap, exhausted budget
or invalid response, discard the lint batch. Name the rule, file, stage
and cause. Give expected and actual versions or hashes when available.
An empty response after failure must never count as a clean run.

## Alternatives and evidence

* [Clippy](https://doc.rust-lang.org/clippy/lints.html) denies correctness
  lints by default and advises choosing restrictions individually.
  Keep the individual choice. Alunan already rejects missing guarantees
  in `check`. Making them configurable would break that contract.
  Clippy [can apply fixes](https://doc.rust-lang.org/clippy/usage.html).
  [moritzmucha reported](https://github.com/rust-lang/rust-clippy/issues/16706)
  that a suggested range rewrite inverted the answer for NaN. A successful
  recheck alone cannot establish equivalence.
* [Dylint](https://github.com/trailofbits/dylint) lets a workspace select
  libraries. Its [driver contract](https://github.com/trailofbits/dylint/blob/main/docs/how_dylint_works.md)
  links them to `rustc_driver` and requires compatible toolchains.
  [Dylint collaborator smoelius](https://github.com/trailofbits/dylint/issues/19)
  criticized treating a moving toolchain as a permanent cache identity
  and called for reporting driver failure directly. Avoid native loading
  and rebuilds on consumer machines. The cost is less compiler access.
* [ESLint's JavaScript plugins](https://eslint.org/docs/latest/extend/plugins)
  export rules and let configurations assign namespaces. Keep the qualified
  IDs. Reject aliases and executable configuration so the same search
  finds the rule, its level and every exception. Authors must learn the
  restricted ABI instead of importing compiler libraries.

## Rollout and acceptance tests

1. Ship the built-ins and expectation parser first. Check that removing
   redundant `discard` preserves the call. Copy the
   [writer fixture](../../tests/programs/explicit-discard.alu) to a test
   package's `src/main.alu`. Set `alunan/discarded_result` to `warn`
   and require exit 0. Flag only the first send without
   `?`. Remove `discard` there or remove `needs Writer`. Require the
   same compiler error before lint, check, build and run. Repeat with
   a failing [server proof](0140-required-lean-proofs.md) selected through
   the client. No rule may run.
2. Publish the ABI, sample and expected marks together. Test the client
   with the pinned rule, then with the expectation. Require exits 1 and
   0 respectively. A handled result or same-named user operation must
   produce no finding. Remove the write but keep the expectation and
   require exit 2. A dependency's own rule must never run.
3. Enable third-party rules once the runner rejects changed bytes,
   missing trust, unknown ABI, imported I/O, invalid marks, recursion
   past the limit and an infinite loop. Require exit 2, no partial
   findings and no change to ordinary build or run. Reject a build
   destination hard-linked to the module. Compare stderr and status
   after moving the checkout, reversing rule evaluation and clearing
   the proof cache. Count one compilation per checked root and one
   module validation per enabled rule. Compare cold and warm lint times
   with `check` on the same target before adding any cache.
