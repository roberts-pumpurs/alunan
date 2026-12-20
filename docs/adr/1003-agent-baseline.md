# 1003. Keep the first 30 attempts as the Wave 8 baseline

## Question

Why did a scheduler that passed its own tests fail when job `a` failed?

```sh
cd scripts/ergonomics
rg -n 'requireOK|os.Exit' results/baseline/sources/05-go/main.go
rg -n 'def (schedule|refuse_connections|broadcast|submission)|recv\(' private/check.py run.py
rg -n 'fn main|fn greet|thread::scope' results/baseline/sources/08-alunan/src
```

Follow [the Go scheduler](../../scripts/ergonomics/results/baseline/sources/05-go/main.go)
through `requireOK(a)`. It exits with status 2 before reading the reply
to `b`. In [the private peer](../../scripts/ergonomics/private/check.py),
`schedule` sends the success reply to `b` first. After checking for an
unexpected connection and verifying exit and output, it reads each
socket again to detect extra requests.

Closing a socket with an unread reply can cause a reset. The
[recorded failure](../../scripts/ergonomics/results/baseline/05-go-0.json)
identifies a reset during this case but does not locate the failing call.
The [prompt](../../scripts/ergonomics/public/tasks/05/README.md) requires
empty output, exit 2 and no dependent job. It says nothing about orderly
socket shutdown. Keep the failure and review that distinction before
changing the evaluator. The Rust participant saw a broken pipe in local
tests and changed the scheduler to read both replies.

## Decision

Keep all 30 [results and submissions](../../scripts/ergonomics/results/baseline/README.md)
under the [frozen protocol](1000-agent-tasks.md). The runner recorded
28 passes, two failed checks and no timeouts. Go 05 was the only private
failure after a completion report. Alunan 08 reported an unresolved
implementation. Alunan 09 passed after a provider interruption.

Each cell gives milliseconds to the submitted edit and compiler
invocations. Only the two marked cells failed. Their times measure effort
before failure. The [session records](../../scripts/ergonomics/results/baseline/provenance.tsv)
give the order and timestamps.

| Task | Alunan | Rust | Go |
| --- | ---: | ---: | ---: |
| 01 Search a tree | 856158, 1722 | 40984, 2 | 18503, 1 |
| 02 Fold records | 227511, 174 | 12946, 1 | 27605, 2 |
| 03 Decode a stream | 217704, 581 | 17405, 3 | 41770, 4 |
| 04 Transform a document | 388455, 516 | 55164, 3 | 28170, 3 |
| 05 Schedule jobs | 304571, 575 | 43817, 4 | 24885, 2 failed |
| 06 Fetch a document | 442763, 676 | 31569, 2 | 19052, 2 |
| 07 Recover a store | 166037, 238 | 15664, 1 | 20461, 2 |
| 08 Broadcast an update | 1056312, 3722 failed | 21504, 2 | 22879, 3 |
| 09 Edit an issue | 699532, unknown | 19235, 1 | 16462, 1 |
| 10 Repair a resource leak | 25643, 1 | 21707, 2 | 19378, 2 |

## What a successful build leaves out

All 30 first executable builds succeeded. Alunan 02, 04, 05 and 07
built the unchanged starter first. On 08 the first build exercised stdin.
The final [Alunan entry point](../../scripts/ergonomics/results/baseline/sources/08-alunan/src/main.alu)
returns zero before listening. The participant wrote a broadcaster in
Rust but could not call it from Alunan. Follow `submission` in
[run.py](../../scripts/ergonomics/run.py) to see why only the Alunan
source reached the build. The failure tells us nothing about progress
with a slow reader.

The first diagnostic in each of Alunan 01 through 09 concerned an
import. Six attempts started with `import`. In 02 and 07 the compiler
asked for a semicolon after `use`. Adding it left the same error until
the participant changed the path separator to `::`. Task 10 supplied
working imports and needed one Alunan build to repair the release path.

```sh
rg -n 'compiler_iterations|first_diagnostic' results/baseline/0{2,7}-alunan-0.json
rg -n 'parse_count|readUntilBefore' results/baseline/sources/0{2,6}-alunan/src
```

The final code alone hides the cost of those searches. In 02 moving
decimal parsing into `parse_count` cleared a proof budget error. In 06
the participant moved prefix comparisons into a helper but had to keep
the read in the header loop. On 01 the participant reported that an
inaccessible excluded directory could still stop traversal despite a
private pass.

Use these observations to investigate import diagnostics and library
discovery. The counts include name probes and test builds. One sample
per language and task cannot establish a language ranking or the effect
of a proposed change.
