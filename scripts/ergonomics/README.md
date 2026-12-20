# Run the ten Wave 8 tasks

Export only the assigned project to each participant. The [published baseline](results/baseline/README.md) includes solutions and evaluator results. The [ten contracts](../../docs/post-wave-6.md#ten-tasks)
each have one prompt and one set of public examples. Only the starter and
build instructions vary by language. The [decision](../../docs/adr/1000-agent-tasks.md)
describes the checks and their limits.

## Prepare a round

Use a clean checkout of one kit revision. Record its commit with the round.
Run the commands below from this directory. Use Python 3.14.7 and the
following native tools on the same arm64 Mac for the baseline.

| Tool | Pin |
| --- | --- |
| Alunan | Debug compiler built at `190c12071b3458d2682846592020a9ac6922f2f4` |
| C compiler | Apple clang 21.0.0, clang-2100.4.1.1 |
| Rust | rustc 1.99.1, 58cf8f9c3, edition 2021 |
| Go | go1.26.8 darwin/arm64 |

Put the compiler binaries on `PATH`. The private build uses a fresh home
directory. If you use Rustup, first run
`export PATH="$(dirname "$(rustup which rustc)"):$PATH"`.
Record `rustc -Vv`, `go version`, `cc --version` and
`shasum -a 256 "$(command -v alunan)"` once per round.
Keep that compiler fixed for all ten tasks. Use an unprivileged account
so the unreadable file in task 01 denies access.

```sh
python3 -B run.py plan
```

Follow the printed order. Each task rotates the starting language. Give
each pair a fresh Codex session with `gpt-6.3-astra`, high reasoning effort
and 30 minutes of wall time. Run one session at a time on the same host.
Allow the shipped standard library, compiler help and the exported files.
Keep other documentation, repository access, dependencies, other agents
and external network access disabled. Allow loopback and local files.
Use the same host limits and a fresh writable home for every attempt.

## Export one project

```sh
out=$(mktemp -d)
python3 -B run.py export 02 rust "$out/totals"
```

Give the agent only the new `totals` directory in an isolated workspace.
Have it read `README.md` and `BUILD.md` and complete the request.
Keep the kit checkout, other projects, logs and results inaccessible.
A different working directory alone gives no filesystem isolation.
End the session before transferring the submission back to the operator.

## Record the attempt

Keep the session log outside the project. Use the log to supply an optional
JSON object with these fields. Omit unavailable values or use `null`.
Keep the first diagnostic and the patch even if later builds fail.

| Field | Observation |
| --- | --- |
| `elapsed_ms` | Whole milliseconds from prompt delivery to the submitted edit, abandonment or cutoff. Use this as time to a correct solution only if the private checks pass. |
| `tokens` | Total input and output tokens as reported by the provider for the session. Leave unknown if the provider omits the total. |
| `compiler_iterations` | Count agent invocations of the compiler to check, build, run or test. Count failed invocations and retries. Exclude help, version probes and the private rebuild. |
| `first_build_success` | Boolean exit success of the first agent build that requests an executable. Leave unknown if there was none. |
| `first_diagnostic` | Verbatim first compiler error, including the location and source excerpt. |
| `repair_diff` | Unified diff between the failing source and the first edit that clears that error on recheck. |
| `apparent_success` | Boolean indicating whether the agent reported completion. |
| `workarounds` | Text describing observed workarounds. Use an empty string after observing none. |

Run one of these commands on the private side. Each line illustrates a
different attempt. Set `round` to a new results directory, `submission`
to a stopped project's copy and `log` to the observations file.

```sh
python3 -B run.py check 02 rust "$submission" "$round" --observations "$log"
python3 -B run.py timeout 03 go "$round"
python3 -B run.py failed 04 alunan "$round"
```

Use `timeout` for the session cutoff and `failed` for a session that ends
without a submission. Pass `--repeat 1` for the first rerun, then increment
it. A second write to the same task, language and repeat fails.

The runner copies Alunan sources under `src` with the original manifest
and lock, Rust sources rooted at `main.rs`, or Go's `main.go`. It builds
in a fresh temporary directory and runs the new executable against private
cases. Each phase has a 60 second limit. The runner leaves the submission
unchanged. Use a disposable account without secrets for trusted benchmark
submissions. The temporary directory does not confine arbitrary native code.

Read the version 1 JSON result even on nonzero exit. The runner records
`passed`, `build_failed`, `build_timeout`, `check_failed`, `check_timeout`,
`runner_error`, `timeout` or `failed`. Inspect `detail` for the first failure
and `observation_error` for malformed telemetry. The private rebuild and
check take `private_ms` together. They supply no evidence about the first
agent build. Keep all 30 original rows, including failures and timeouts.
Report each task separately. Flag hidden failures after `apparent_success`
and keep infrastructure errors visible. Never replace an original row
with a repeat.

## Verify the kit without agent sessions

```sh
python3 -B private/test_check.py
python3 -B test_run.py
```

The [private suite](private/test_check.py) runs an executable control for
each task, then changes one behavior at a time. Each case has four seconds.
Broadcast cases have 15 seconds. The stalled HTTP peer allows three seconds
for the two-second deadline and process scheduling. The suite uses local
files and IPv4 loopback. Run it as a non-root user for full coverage.

The [integration suite](test_run.py) verifies the 30 exports and rebuilds
real programs in disposable directories. It checks all three broken
starters against the lease broker. It also checks that a timeout after a
completion report stays in the results.
