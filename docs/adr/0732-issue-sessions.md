# 0732. Issue two temporary roles for a local tracker

## Question

Does the local caller get `Role.Editor` exactly five minutes after
issuance?

```sh
rg -n 'fn (issue|authorize)|Role\.Editor|issuedAt|300000000000' examples/issue-auth
rg -n 'MonoNow.now|Reversed|b - a' src/library/elapsed*.alu
rg -n 'Entropy_fill|MonoNow_now|CLOCK_MONOTONIC' src/adr_0071_host_environments/{bindings.rs,native.c}
```

Follow the [caller's](../../examples/issue-auth/tests/caller/src/main.alu)
editor field into [authorize](../../examples/issue-auth/src/lib.alu).
Both roles expire at 300,000,000,000 nanoseconds. At that boundary even
an exact match yields `Role.Denied`. The start mark comes from issuance.
A successful check never changes it.

Alunan cannot borrow a nested `Mark` for
[elapsedSince](../../src/library/elapsedSince.alu). Store its ticks and
repeat the [elapsed](../../src/library/elapsed.alu) check in `authorize`.
Reject a clock error or a reading before the start. Otherwise subtract
the start before comparing the duration. Adding five minutes to the
start could overflow near the end of the clock's range.

## Decision

Give the trusted launch thread one `Sessions` value for the two local
test clients. Use one entropy request for 32 bytes. Each half supplies
one role. Reject equal halves so a field can never select both roles.
If either host request fails, issuance returns an error without a session
pair. The [native bindings](../../src/adr_0071_host_environments/bindings.rs)
select the system random source and monotonic clock.

Each field contains `Bearer ` and the 24 bytes that
[base64](../../examples/base64/src/lib.alu) writes for 16 input bytes.
The pair borrows both outputs. The compiler rejects writes to either
buffer while a later check still needs the pair. Compare the complete
value so the request cannot choose a role by name. The caller must reject
repeated fields before it passes a single value to the library.

## Tradeoffs

To find which client can edit, follow the second output of `issue` to
the client that receives it. A search for `Editor` alone misses that
handoff. Anyone holding the value can reuse it while the pair is live.
The [byte comparison](../../src/library/bytes.alu) stops at the first
difference. Keep both values inside the private example.

The caller chooses which pair to check. Replacing the pair discards
both roles together. Issuing another pair cannot revoke a copy that a
caller still uses. A restarted process obtains new random bytes and
does not recover sessions alongside [saved issues](0710-issue-storage.md).
Freshness across launches depends on the host random source.

The [native checks](../../examples/issue-auth/README.md#verify) exercise
the local decision. The service adapter owns the mapping to access
rights and the decision to dispatch a request.
