# 0415. Index task names and dependencies before preview

## Which dependency closes the cycle?

In the [longer cycle](../../examples/task-index/verify.py), `ready` can
run before `next`. Why does the preview print nothing and report the last
`next` in the input?

```sh
rg -n 'longer cycle|ready.*next' examples/task-index/verify.py
rg -n 'fn (build|lookup)|Edge \{|Problem.Cycle' examples/task-index/src/index.alu
rg -n 'fn (plan|order|cycle|blocker)|edge.at|emit\(' examples/task-index/src/lib.alu
```

Follow `plan` through `build` and `order` before `emit`. Each edge stores
its target declaration and the first byte of the dependency name. The
planner takes the first ready declaration after each completion. When
none is ready, `cycle` starts with the first unfinished declaration and
follows the first unfinished dependency in each row. It visits `next`,
`mid` and `end`. At `end` it skips `ready` and reaches `next` again.
The closing edge supplies the offset. The completed prefix stays private.

## Decision

The [tasks command](../../examples/tasks/src/main.alu) uses the
[indexed planner](../../examples/task-index/README.md). Execution keeps
the existing scheduler. A preview assumes every task succeeds and has
no running, failed or cancelled jobs.

Which caller can still preview a manifest without an allocator?

```sh
rg -n 'use (task_index|tasks)::|fn main|match plan\(' examples/tasks/src/{main,bin/compare}.alu
rg -n 'taskAt|reference|claim' examples/tasks/src/lib.alu
rg -n 'fn edge|reference\(' examples/task-graph/src/graph.alu
rg -n 'task\(data|fn insert|appendGrowing|seen\[' examples/task-index/src/index.alu
```

Follow the imports because both functions are named `plan`.
[`compare`](../../examples/tasks/src/bin/compare.alu) still calls
[`tasks::plan`](0404-task-planning.md) with a fixed state array.
It needs only stdin and can run in the interpreter. The graph calls
`reference` for successive candidate names. Each `taskAt` starts at byte zero.

The `tasks` command lends its allocator to `task_index::plan`. The planner
defers release of its three sequences before building the index.
Allocation failure returns status 2 with `out of memory` on stderr
and empty stdout. A failed write can leave a partial plan.
Run `alunan explain --host --locked --bin tasks` in `examples/tasks`
to check the allocation, release and standard stream requests.

The indexed planner calls `task_config::task` once per declaration.
It keeps name and dependency spans in declaration order.
A separate 256-byte array holds declaration indices in name order.
Binary search finds a duplicate or an insertion point. Insertion can shift
up to 255 bytes. Excess declarations still get checked for configuration
errors before the planner reports the task limit.

After all names are known, `build` reads each dependency list again with
`task_config::item`. It resolves forward references, checks for repeated
targets and self-edges, and appends the edges in source order. The parser
already checked the list syntax inside `task`. No scheduling step parses
the input. Finding a name in the source now requires following a sorted
index to a node. Tracing a prerequisite requires following its row to
an edge. The saved byte offsets point back to the original input.

`order(rows, edges, dest)` also accepts pre-resolved graphs. Give it one
half-open edge range per declaration, valid targets, and one destination
byte per task. It writes declaration indices in plan order. Discard the
destination on error. Use `plan` for manifest validation, including
duplicate names and edges. The repeated ready scan can still examine all
rows and edges per completion. The 256-task limit bounds that work.

## Measurements

Run the [verifier](../../examples/task-index/verify.py) at the repository
root. By default it checks status, stdout and stderr against independent
expectations. Add `--bench` to time the current `tasks` command.
To repeat the comparison, build the original command with the same compiler.

```sh
A=$(command -v alunan)
old=$(mktemp -d)
git archive fee66799c35b7aa7c12339e346f0abf2e12c978e examples | tar -xf - -C "$old"
(cd "$old/examples/tasks" && "$A" build --locked --bin tasks -o "$old/tasks")
python3 -B examples/task-index/verify.py "$A" --bench --original "$old/tasks"
```

The verifier starts a fresh native process for each sample.
Elapsed time includes input and output. Each case gets
one warm-up and five timed runs. With `--original`, the 128-task chain
alternates the indexed and original commands. In the comparison before
adoption, the original took a median of 1,802.722 ms
with a range of 1,524.700 to 2,239.044 ms. The run skips the original
256-task chain.

Both shapes have one fewer edge than tasks. In a chain, each task except
the last depends on its successor. In a wide graph, each depends on the
last. Times below are medians in milliseconds with minimum and maximum.
The shared Apple arm64 host had 18 logical CPUs and a one-minute load
average near 20. Process launch and scheduling noise obscure differences
between most indexed sizes.

| Tasks | Chain, ms | Wide, ms | Peak live sequence bytes, either shape |
| ---: | ---: | ---: | ---: |
| 8 | 5.686, 4.377 to 10.485 | 5.883, 4.196 to 7.198 | 576 |
| 16 | 6.012, 5.304 to 12.193 | 5.829, 4.293 to 12.197 | 1,152 |
| 32 | 7.635, 4.219 to 9.344 | 5.986, 4.708 to 17.714 | 2,304 |
| 64 | 8.003, 4.000 to 28.473 | 12.959, 4.634 to 17.465 | 4,608 |
| 128 | 11.731, 8.320 to 473.751 | 10.409, 5.520 to 29.788 | 9,216 |
| 256 | 8.647, 8.256 to 11.063 | 9.357, 4.967 to 25.306 | 18,432 |

Separate builds counted calls to `task_config::task` in the C output of
`alunan dump-c`. The 5,270-byte chain of 128 tasks took 25,271,101 calls
in the original and 128 in the indexed preview. Both wrote the same 530
bytes. One separate `/usr/bin/time -l` run per binary reported 1,884,160
and 1,867,776 bytes of peak resident memory respectively.

On this target a node costs 32 bytes, a range 16 and an edge 16.
[Sequence growth](0380-typed-sequences.md) doubles capacity and keeps
the old allocation until the new one succeeds. At 256 tasks the final
blocks total 16,384 bytes. Growth temporarily adds a 2,048-byte block.
The table excludes allocator overhead, the input buffer and four local
256-byte arrays for name order, duplicate detection, completion and the
result. A fixed arena needs space for earlier allocations until reset.

A separate probe counted requested and released bytes at `system_allocate`
and `system_release` in the emitted C. Refusing each of the 27 requests in
the 256-task chain returned 2 with empty stdout and zero live blocks.
The verifier compiles the C output of `tasks` with the
[test host](../../tests/native_host.c). It refuses the second allocation
and checks that the command frees the first block before reporting the
error. Refusing the second write leaves only the first name on stdout.
The [external caller](../../examples/task-index/tests/caller/src/main.alu)
exercises allocation and callback failure in the interpreter and native
code. The preview itself uses native output services.
