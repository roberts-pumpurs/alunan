# 0371. Filter one search entry at a time

## Question

Why does the example include `src/sub/test12.alu` and exclude
`src/sub/deep/test12.alu`? Can either decision open a file?

```sh
rg -n 'test12|pending|rules =' examples/search-filters/verify.py
rg -n 'applyIgnore|Decision|fn glob|needs ' examples/search-filters/{src,tests/caller/src}
```

Follow the [tree generator](../../examples/search-filters/verify.py)
and its stack of directories. The root excludes `src/**/test12.alu`.
The rule in `src` restores both files. The rules in `src/sub/.ignore`
exclude both basenames and then restore only `/test12.alu`.
The leading slash anchors that exception to `src/sub`.

## Decision

Pass one root-relative byte path, its directory flag and one ignore
file at a time to [applyIgnore](../../examples/search-filters/src/ignore.alu).
The [caller](../../examples/search-filters/tests/caller/src/main.alu)
starts each entry at `Include` and applies files in ancestor order.
A file outside the entry's ancestry has no effect. A caller must
handle `Unsupported` separately from an ordinary exclusion.

The walker must skip excluded directories before it collects more
rules. A positive [glob](../../examples/search-filters/src/glob.alu)
can select files below a directory whose own name misses the glob.
Test that glob on files only. Neither filter declares a host effect.
The walker still needs authority to list entries, read ignore files
and open selected files.

The matcher keeps one retry position for the latest `*` in a name
and one for the latest `**` in a path. On failure it advances that
wildcard by one byte or one component. It can rescan a suffix, but
it never enumerates all ways to divide a name among earlier stars.
Neither loop needs a recursive call or a table of path offsets.

Passing one ignore file per call makes the rule order visible at the
call site. The walker owns the rule bytes. The filter scans each active
file per entry. To explain a missing path, follow the caller's decisions
on its ancestors and the last matching line for the entry itself.
A decision on a single path cannot recover the history of skipped
directories.

Run the [comparison with ripgrep](../../examples/search-filters/README.md#check-the-subset)
to check the supported subset in both engines.
