# 0140. Require a Lean proof before a package can run

Status: Accepted for dependency-free Lean projects on macOS

## Question

If the server admits four-byte version fields, can the client still
build in a package that requires their rejection?

```sh
rg -n 'validVersion|rejectLongVersion' examples/websocket
rg -n 'Plan::new|plan.execute|unit.build' src/adr_0058_tooling_defaults.rs
cargo build --locked
python3 -u tests/verification.py
```

The [test](../../tests/verification.py) copies the WebSocket package
and appends the [declaration](../../examples/websocket/verification.toml)
to its manifest. Follow the [parser](../../examples/websocket/src/handshake.alu)
through the server root. Read the [specification](../../examples/websocket/verify/Specification.lean)
before the [proof](../../examples/websocket/verify/Version.lean).
The theorem says the checked function returns false within ten steps
for every representable byte string of length four or more. It says
nothing about accepting version 13 or delivering a response.

The client build checks the server claim and installs only the client.
Changing the limit to four leaves the proof open. Check, build and run
then fail before the client starts or replaces the old executable.

## Decision

Declare required claims on the package that owns the guarantee.

```toml
[verify.version]
kind = "lean"
root = "server::handshake.alu::validVersion"
project = "verify"
spec = "Specification.rejectLongVersion"
proof = "Version.rejectLongVersion"
```

The first component selects a binary or `lib`. Omit the file suffix
only if the function name is unique in the checked program. The
[plan](../../src/adr_0110_verification/mod.rs) includes every claim of
each selected member. A dependency cannot add a job to its consumer.
A focused command needs one matching claim. Use `-p PACKAGE` when two
members use the same name.

Selecting one binary can require reading another root, which makes the
build depend on more files. Search the package's `[verify.` tables to
find them. This rule keeps the guarantee the same across package
check, build and run. Standalone file commands make no package claim.
Packages without declarations need no proof tools.

## Review and execution

1. Read the manifest, proof sources and imports. Install
   `leanprover/lean4:v4.36.0` with elan. The compiler looks under
   `ELAN_HOME` or `~/.elan`.
2. Run `alunan verify lock`. Review the changes to `alunan.lock`.
   This command resolves inputs without executing Lean. It prints
   the package, claim and trust ID for each selection.
3. Set `ALUNAN_VERIFY_TRUST` to the reviewed IDs separated by spaces.
   Keep the approval outside the package. Run
   `alunan verify explain version --locked` to inspect the claim.
   Run `alunan verify --locked` to check the full selection.

The [project loader](../../src/adr_0110_verification/project.rs)
accepts flat Lean modules, a toolchain file, a Lake TOML file with
name and version, and a dependency-free Lake manifest. It ignores
`.lake`. The lock pins the host, declaration, all project inputs,
compiler-supplied semantics and audit code, Lean and Lake executables
and the Lean library tree. SHA-256 covers file contents. The trust ID
binds the pin to the canonical package directory and claim name.
Moving the project or changing a proof import requires fresh approval.
Changing Alunan code regenerates the subject and reruns the proof.

The [runner](../../src/adr_0110_verification/runner.rs) runs Lean
directly in a fresh directory. It clears the inherited environment,
checks the Lean revision and compiles imported modules from source.
The macOS profile denies network access and forks. It limits writes
to the job directory and /dev/null. Trusted tactics can read local
files. The compiler cannot track every such read, so it never reuses
a result. Other hosts refuse execution.

A fresh Lean process checks that the specification takes a program
and returns a proposition. It checks the named theorem against that
specification applied to the generated program. The
[audit](../../verification/Audit.lean) lists transitive axioms and
admits only `propext`, `Classical.choice` and `Quot.sound`. The compiler
rechecks tool and project contents, package sources, graph and lock
before reporting results. The guarantee depends on the extractor,
Lean and the reviewed proof project. It excludes native code and host
behavior.

## Results

`verify extract NAME` prints the checked Lean subject without running
Lean. `verify prove NAME` checks one claim. `verify explain NAME` also
prints the target, digests, theorem, axioms and source map. The suite,
prove and explain commands accept `--json` for one version 1 record per
job. A source comment changes the map while preserving the subject
digest. The property digest includes every project input, so a change
to a helper can also change that digest.

Use [the evidence graph](0146-evidence-graphs.md) to follow the checked
statement, proof lemmas and transitive axioms.

An established theorem returns zero. An open proof returns one.
A failed tactic alone gives no counterexample. Invalid configuration,
missing approval or unavailable tools return two. The suite returns
the highest job status. Configuration errors can stop the command
before any job runs.

This implements the Lean portion of [package verification](0100_formal_verification/0110-packages.md)
and [evidence reporting](0100_formal_verification/0111-diagnostics.md).
[Finite Veil jobs](0141-finite-models.md) add model replay. Neither
kind of job reuses prior results.
