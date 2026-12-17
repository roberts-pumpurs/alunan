# Acceptance plan

These are requirements for a future implementation. The inventories
are source reviews. They supply no evidence that a running host has
granted access or that a binding works.

## Registry consistency

Apply the [registry checks](registry.md#change-checks) first. Resolve each
target declaration to a registered operation, an explicit closed case
or a stub. Compare the reverse capability table with the forward pairs.
No name may be both private and grantable. A new public selector needs
its own row or an existing contract that agrees in every relevant detail.

## Coverage beyond the first milestone

Use the [native admission tests](native.md#admission-tests-for-every-row)
for every BSD and Linux entry. Add the [Mach cases](mach-contracts.md),
[WASI cases](wasi-contracts.md) and [multi-call cases](protocols.md).
Each binding must pass the applicable cases before the availability
table changes. Run refusal tests even for permanently closed operations.

## Order of implementation

1. **Check the declarations.** Give each trusted operation a unique
   identity independent of its spelling. Resolve its signature, required
   effect, capability and target binding together. Reject duplicate
   definitions, unresolved effects, a user declaration claiming host
   identity and an omitted target disposition. Keep all other functions
   under ordinary body checking. Use the same rules in
   [check, build and run](../adr/0058-tooling-defaults.md).
2. **Prove composition without OS access.** Use user-defined Input and
   Output handlers plus a scripted test provider at the trusted boundary.
   Capture operation, scope, requested length, result and owner lifetime.
   Do not log user data. Check call order, counts and returned values.
3. **Implement Darwin first.** Replace the Rust line helper with the
   counted stdout operation and the Alunan loop. Run streaming grep.
   Add clocks, entropy and borrowed files. Enable owned files and then
   directory grants only when the profile's admission rules hold.
4. **Use the same callers on Linux.** Run each supported architecture
   with the native adapter. Include restricted and unavailable calls.
   A cross-compile alone cannot verify runtime policy.
5. **Link the two WASI profiles separately.** Inspect the final imports
   and adapter calls. Run in an embedding that can delay completion,
   refuse imports and count live resources. Reject unsupported file
   operations at target checking even when native tests pass.

Keep each target disabled for a contract until its positive cases pass.
For conditional support also run the refusal cases. Record target triple,
SDK or WIT tag, kernel or runtime build, filesystem and grant assumptions
with results. Separate an unavailable fixture from a passed test.

## Checker cases

| Change | Required result |
| --- | --- |
| Add stdout to a private pure matcher | Diagnose Stdout at the call even on an unexecuted branch |
| Install a fixed-buffer Output handler | Accept with no host effects |
| Replace it with a borrowed log handler through a callback | Require FsAppend<Logs> at installation |
| Substitute a different nominal scope with the same pattern | Reject and show both scopes |
| Add sync under the LogWriter alias | Require FsSync<Logs> unless the alias explicitly expands to include it |
| Open a sibling using only a borrowed file | Reject the missing directory capability even if the effect is present |
| Close through a borrow, close twice, or lose an owner on early return | Reject each ownership error independently of effects |
| Call an unsupported target binding through a helper | Identify the operation, target and call path before launch |
| Replace a bounded scratch buffer with dynamic growth | Require Alloc and any Free effects on every caller |
| Pass a dot component in a literal log name | Reject at the literal. The dynamic version returns Denied before lookup |

## Provider and library cases

| Fixture | Required observation |
| --- | --- |
| Empty destination, then positive request at EOF | No provider call for the first. One EOF for the second |
| Read 2 bytes into 8, then EOF during readExact | Preserve the first 2 bytes and report UnexpectedEof with count 2 |
| Provider reports 9 into 8 | BindingError before indexing, no successful count |
| Write 5 bytes with responses 2, 1, 2 | Requests of lengths 5, 3, 2 with the exact remaining suffix |
| Positive write reports zero | One call and WriteZero |
| Write 2 bytes then fail with uncertain progress | Confirm 2, mark uncertainty and never replay |
| Fail the LF after a complete payload | Report newline failure, no duplicate payload |
| Open missing append target | Missing, no creation and no user close |
| Reject kind after provisional acquisition | Dispose once and preserve any disposal error |
| Append, sync and close succeed | Observe that order exactly once for recordSynced |
| Append fails and close fails | Skip sync, return FinishError.Both in work then cleanup order |
| Sync fails after append | Close once and report sync failure without retrying the append |
| Successful `file_reader::readFile` then failed close | Return the owned buffer in Cleanup, release it once in the test |
| Refuse growth after one successful buffer allocation | Release the partial buffer and close once |
| Time goes backward on the wall clock | Accept wall readings. Elapsed calculations use only monotonic marks |
| Nanoseconds equal 1000000000 or seconds overflow | Reject before constructing an instant |
| Entropy lengths 0, 256, 257 through fillAll | Observe zero, one and two bounded requests respectively |
| Second entropy chunk fails | Report failure for the whole destination and make no fallback request |

Run [Darwin](darwin.md), [Linux](linux.md) and [WASI](wasi.md) cases
in addition to this table. Run file cases only for admitted grants.
Test an existing file with a known prefix, both internal and external
symlinks, a concurrent parent swap, an embedded NUL, a narrower host
grant and an aliased append descriptor. Assert unchanged outside files.
Refuse unprovable grants before any risky lookup.

## Reviewing an upstream update

Compare source identities and signatures before changing a pin. Use
table name, slot and conditional variant on Darwin, ABI and number on
Linux, package version, interface, resource and operation on WASI.
Review flag meanings, implementation guards and errors even when a
name survives. A changed signature or newly added method requires review.
Keep it excluded until a binding and tests establish its contract.

For each proposed addition record the caller that needs it, the smallest
capability, effects, argument bounds, progress, failure and ownership
rules, then select a disposition on every target. Prefer a composition
when existing calls preserve the same failure and concurrency guarantees.
For example, seeking to the end and then writing loses the append guarantee.
A new binding requires a positive case and a case that a narrower contract
must reject. Compare the final host call sites against the reviewed list.
A passing syscall trace alone cannot verify callbacks, shared memory,
unexecuted branches or user-space clock reads.
