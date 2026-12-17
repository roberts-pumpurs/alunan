# 0193. Check native admission counts against worker reservations

Accepted for [dispatch replay](0182-native-dispatch.md).

## Question

If accept fails after a worker reserves capacity, does the retry
recover that reservation? Can one worker return another worker's slot?

```sh
rg -n 'reserve_admission|admission_slots|accept\(' src/adr_0071_host_environments/network.c
rg -n 'observe_admission|accounting|retryBudget' tests/dispatch.py
rg -n 'update|prefixes|restored' verification/Admission.lean
```

Follow the successful compare-exchange to accept. One fetch-add
handles setup failure. The other follows stream and mapping release.
The same slot number on another worker names a different task.

## Decision

Instrument the generated server in the test only. Record the initial
capacity and the count after the workers join. Record each load in
`reserve_admission`. For each compare-exchange and return, capture
the observed atomic value, worker and local slot. On failure also
record the value the worker tried to replace. Compare the retired slots against the actual frame
bindings. Force ENFILE on the first attempt in the single-worker
[reuse run](0186-slot-reuse.md). Require a rollback before retry.

Pause the first worker after its initial load until both workers have
loaded the same count. Require a failed compare-exchange that updates
the expected count. Track the pending value for each worker and slot.
The next attempt must use the value supplied on failure. A failed
attempt can also report the same value. A zero count ends the attempt
without acquiring a slot.

A worker can pause between the atomic operation and printing its
record. Find an ordering that uses every record, preserves each
worker's order and agrees with all observed old values. Lean checks
that ordering. A reservation consumes one available unit and requires
a fresh worker and slot pair. A return must name a held pair.

For every prefix of a successful replay, prove that no pair occurs
twice and that the free count plus held slots equals the starting
capacity. If the measured final count matches the replay and the
initial capacity and all attempts have ended, prove that no
reservation remains.

The ordering is a witness consistent with the observations. The
[worker trace proof](0203-worker-traces.md) checks the merge against
the observations. It still trusts the instrumentation. This does not establish
the C memory model, prove the order unique or show that a pending
task eventually runs.

## Check

Run `python3 -Bu tests/dispatch.py`. Check two simultaneous workers
and a single worker with one failed accept and three admissions.
Remove the last retirement, omit the rollback and return a different
slot while keeping every counter value unchanged. Also hide the failed
compare-exchange that supplied the next expected count. Lean must
reject all four histories.
