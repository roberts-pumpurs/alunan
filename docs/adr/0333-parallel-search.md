# 0333. Match complete lines on scoped workers

## Question

If the second worker finishes first, can a match on line 40 print before
one on line 3? Which files stay open if the reader stops draining stdout?

```sh
rg -n 'searchPaths|openRead|readInto|matchBatch|writeBatch|ReadFile.close' examples/search/src/bin/parallel
rg -n 'partitionOnWorkers|splitOnWorkers|lineBreak|appendJob|matches\(' examples/search/src/bin/parallel
rg -n 'fn before|fn matches|fn writeMatch' examples/search/src
rg -n 'run_group|pthread_join|run_job' src/adr_0071_host_environments/native.c
rg -n 'write_prefix|EINTR' src/adr_0039_native_backend/runtime.c
```

Follow [the parent](../../examples/search/src/bin/parallel/main.alu) through
one iteration of `scan`. It waits for the entire batch before
`Report.writeBatch` pairs flags with lines in input order. Only the parent
writes. A blocked write holds the current file open. The parent cannot
start another batch or open another file until that write returns.

## Decision

Use `parallel 1|2 [--json | --color] [--ignore] [-g GLOB] [--] PATTERN` for literal
search on one or two workers. The [path sorter](../../examples/search/src/paths.alu),
literal matcher and [output modes](0370-search-output.md) are shared with
[recursive](0331-recursive-search.md). Both commands include hidden files
and binary data, skip links and preserve raw bytes. Both apply the same
[file selection rules](0332-recursive-selection.md) before opening search inputs. A match returns 0,
no match returns 1 and an error returns 2. Earlier output can remain on
error.

Both worker counts need `ALUNAN_THREADS=all`. The launcher checks the
scoped group grant before the program reads its arguments. The command
rejects counts above `Threads.count()`. The existing `search` and
`recursive` commands still need no worker grant.

```sh
mkdir -p target
(
    cd examples/search &&
    alunan build --locked --bin recursive -o ../../target/recursive &&
    alunan build --locked --bin parallel -o ../../target/parallel
)
root="managed:$PWD/docs"
ALUNAN_DIR_LIST="$root" ALUNAN_DIR_INSPECT="$root" \
    ALUNAN_DIR_DESCEND="$root" ALUNAN_DIR_READ_SearchRoot="$root" \
    ALUNAN_THREADS=all target/parallel 2 openChecked
```

## Worker input and output

The [matcher](../../examples/search/src/bin/parallel/batch.alu) uses
`partitionOnWorkers` with count one or `splitOnWorkers` with a cut between
two complete lines. It looks for a line boundary near the midpoint in
bytes. In two-worker mode, a single line goes to the second worker.
The command starts a new group per batch. Short files can spend
more time starting threads than matching bytes.

The callback can borrow one mutable byte slice. It cannot capture the
pattern or a second buffer. Each job therefore starts with the pattern
and LF, followed by its lines. The argument check excludes LF in a
pattern. The worker calls `search::matches` on each line and writes one
byte, 0 or 1, starting at the separator. Each line consumes at least
its LF, so a flag never overwrites unread input. A final LF terminates
the flags. The parent keeps the unmodified lines for printing.

To trace a result, follow `appendJob` and `worker` together. The byte
slice type does not describe this layout. A worker cannot access the
other worker's range, the file, the allocator or the output stream.
The parent copies the flags in slice order after both joins. A failed
start or worker error discards the batch.

## Storage and cancellation

The [walker](0320-recursive-directory-walk.md) holds a directory cursor
per active level. It closes them all before the parent opens the first
regular file. The path list and merge scratch space grow with the total
bytes in the names. The parent scans one file at a time.

The parent reads up to 65,536 bytes at a time and keeps the suffix
after the last LF. At EOF it adds LF to a nonempty suffix. If the
carried line and all the complete lines in the new chunk would exceed
65,536 bytes, it submits the carried line alone first. Only a single
line can exceed the batch limit. One line can span the whole file.

The job buffer holds a copy of the batch and one copy of the pattern per
worker, each followed by LF. The parent keeps the original batch and
one byte per line for the joined flags. Buffer capacity can stay at its
high water mark until that file closes. No second batch waits for output.

SIGINT and SIGTERM request cooperative cancellation. Sorting, a long
literal comparison or an outstanding write can delay shutdown. The native
writer retries interrupted writes. A reader that leaves a full pipe open
must drain or close it before the parent can finish. At that point all
[scoped workers](0082-scoped-parallelism.md) have already joined.

## Checks

Run the [binary comparisons](../../examples/search/verify_parallel.py)
with the same compiler used for the builds.

```sh
python3 -B examples/search/verify_parallel.py "$(command -v alunan)" target/recursive target/parallel
```

The script compares the original binaries on long lines, binary files,
output options and errors. It then compiles the generated C with a
[test observer](../../examples/search/verify_parallel.c). The observer
holds two threads inside the literal matcher and releases them in either
order. It checks that every started thread joins before the parent
writes stdout, reads again or releases storage. It counts bytes presented
to the matcher between joins. A 65,536-byte line and a 65,537-byte line
each ran separately from the next four-byte line.

The observer also injects a failed second start, a read failure and
SIGINT during matching. The pipe checks pause the reader, then drain,
interrupt and drain, or close the pipe. At exit, the observer checks that
the program freed the tracked allocations and closed the input file.

## Measurements

Keep the serial command as the default. It had the lowest median elapsed
time and peak resident memory on both inputs.

```sh
python3 -B examples/search/measure_parallel.py target/recursive target/parallel
```

The [measurement script](../../examples/search/measure_parallel.py) searches for
`openChecked` on the [1,673-file snapshot](../general-purpose.md#literal-search-baseline)
and on 64 files of 1 MiB each. Every 256th line of the larger input matches.
Every run returned 0 and matched ripgrep byte for byte. The snapshot
produced 41 lines and 3,877 bytes. The larger input produced 1,024 lines
and 272,032 bytes.

These measurements used the unfiltered commands before the shared
selection step was added. The table gives the median and range of five runs after one warmup.
The script reverses the order each round. It times process launch through
exit with stdout redirected to a file and reads peak RSS with `wait4`.
It compares the output after stopping the clock.

| Input | Command | Elapsed ms | Peak RSS KiB |
| --- | --- | ---: | ---: |
| Snapshot | recursive | 246.9, 110.2 to 261.1 | 2448, 2384 to 2464 |
| Snapshot | parallel 1 | 963.1, 769.7 to 1288.0 | 3744, 3616 to 4000 |
| Snapshot | parallel 2 | 2634.8, 1396.1 to 3177.5 | 3936, 3776 to 4032 |
| 64 MiB | recursive | 496.4, 149.4 to 819.9 | 1840, 1840 to 1856 |
| 64 MiB | parallel 1 | 640.8, 561.1 to 957.2 | 2512, 2448 to 2528 |
| 64 MiB | parallel 2 | 921.3, 358.5 to 1533.4 | 2720, 2656 to 2720 |

The arm64 Mac had 18 logical CPUs and a one-minute load average of 53.58
at the start. In a separate `/usr/bin/time -l` run on 64 MiB, the three
commands recorded 3,432, 5,678 and 6,989 involuntary context switches,
respectively. The reader starts a group for each 64 KiB block on this
fixture. The parallel timings include thread startup and scheduling.
The elapsed ranges overlap on 64 MiB, so those runs cannot establish
a speed difference.
