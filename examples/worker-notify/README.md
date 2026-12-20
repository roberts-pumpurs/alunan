# Wake a task on another worker

```alu
let Ok(ticket) = token(1, 31, 1) else { return 5; };
if !notify(move ticket) { return 7; }
```

Inside the same `parallel` group, worker 1 registers slot 31 at generation 1.
The [caller](tests/caller/src/main.alu) retires that registration, checks a
late delivery and reuses the slot at generation 65535.

```alu
let mut old = register(move first);
let word = receive();
if deliver(&old, word, tasks) {
    retire(&mut old, tasks);
}
```

Only the receiving worker touches its wake set. Keep one active registration
per slot on that worker. Retire it before reuse, including on cancellation.
Choose a fresh generation in 1..65535 while old messages can still arrive.
Tokens are copyable addresses, valid by convention within one group.
They confer no authority. The receiver checks the slot and generation.
The sender selects the worker.

Each worker has room for one nonzero word. A successful post can precede
the wait. It does not guarantee consumption. A full inbox refuses even
a duplicate. The caller decides whether to retry. Once delivered, repeated
wakes of a ready slot share one turn. Check local work before waiting.

From the repository root with a native compiler, two or more CPUs and Lean
on PATH, run the [handoff and proof checks](../../tests/worker_notify.py).

```sh
ALUNAN="$PWD/target/debug/alunan" python3 -B tests/worker_notify.py
```

[Lean](../../verification/WorkerNotify.lean) checks the exported Alunan
filter for every pair of 64-bit words. Its separate model assumes serialized
inbox operations and tracks one task's ready bits. The proofs cover message
accounting, cancellation and self-wakes. The native mutex, scheduling fairness
and eventual delivery remain outside the proof.
