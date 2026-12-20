# Broadcast a flag after closing a session

```alu
let work = fetch(stream);
let cleanup = quit(stream);
match finish(move work, move cleanup) {
    Ok(flag) => match flag { Flag.On => Outcome.On, Flag.Off => Outcome.Off, },
    Err(FinishError.Work(_)) => Outcome.FetchFailed,
    Err(FinishError.Cleanup(_, _)) => Outcome.QuitFailed,
    Err(FinishError.Both(_, _)) => Outcome.BothFailed,
}
```

[Worker zero](src/main.alu) sends `GET enabled\n` and expects one byte,
`0` or `1`. It attempts `QUIT\n` even after a failed read and expects
`+`. Each send and read gets a one-second deadline. Only a successful
session and socket close allow publication. Each other worker receives
one [notification](../worker-notify/README.md), schedules slot 0 or 1
and writes disabled or enabled on its own line.

Run the loopback peer from this package on a host with at least two CPUs.
The verifier supplies `ALUNAN_THREADS=all` and grants only its listening
address with `ALUNAN_CONNECT`.

```sh
python3 -B verify.py ../../target/debug/alunan
```

Add `--faults` with a development compiler to inject a close error.
The publisher reports 4 for fetch failure, 5 for QUIT failure and 6 for
both. A failed close changes success to 10 and those failures to 11,
12 and 13 respectively. Setup failure returns 3. Notification refusal
returns 7 and can leave a partial broadcast. Subscribers stop after
100 unsuccessful receives. This protocol has no retry or delivery receipt.
