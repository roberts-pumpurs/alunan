# Search stdin or files with a regex

Build from this directory on a [native host](../../docs/adr/0120-managed-directories.md).
Use Alunan on PATH, stable Rust, `nightly-2026-11-25` and the cached
[locked crates](alunan.lock).

```sh
export CARGO_NET_OFFLINE=true
mkdir -p target
alunan build --locked -o target/search-regex
export ALUNAN_DIR_READ_SearchRoot="managed:$PWD/src"
printf 'skip\nitem 42' | target/search-regex '^item [0-9]+$'
target/search-regex 'compile\(' main.alu
```

The first search prints `<stdin>:2:item 42`. The second searches the
command's own source. The launcher requires a read grant even for stdin.
Use an empty directory if you only need stdin.

```text
search-regex [--json | --color] [--] PATTERN [FILE ...]
```

Pass basenames under the granted directory in the order you want to
search them. With no files, the command reads stdin. It follows the
[literal command's file and output rules](../search/README.md#explicit-files-and-stdin).
Only LF ends a line. Each matching line appears once, including a final
line without LF. An empty regex matches every line. A regex cannot
match across lines. Use `--json` to preserve arbitrary bytes as hex.

Exit 0 means at least one match. Exit 1 means no match. Exit 2 means
an argument, pattern, grant, offset, allocation or I/O error. An error
in a later file can leave earlier results on stdout.

## Choose Unicode or raw bytes

The pattern must be UTF-8. Input can contain any bytes. Try both modes
on a two-byte UTF-8 character and an invalid byte.

```sh
printf '\303\251\n\377\n' | target/search-regex --json '^(?u:.)$'
printf '\303\251\n\377\n' | target/search-regex --json '^(?-u:.)$'
```

The first search matches line 1, hex `c3a9`. A dot matches one Unicode
scalar by default. The second matches line 2, hex `ff`. Inside `(?-u:...)`
a dot matches one byte. Use `(?-u:\xFF)` to select that byte explicitly.

The [matcher](../rust-pattern/matcher/Cargo.toml) enables only the
`std` feature of `regex`. Unicode properties, Unicode case folding and
the default `\d`, `\s` and `\w` classes require tables outside that
selection. Use `[0-9]` for ASCII digits.

See [ADR 0361](../../docs/adr/0361-streaming-regex-search.md) for the
Rust grant, line storage and cleanup rules.

## Check the command offline

Run these checks here after the build. They need Python 3, ripgrep,
Git, tar and the [snapshot](../search/README.md#compare-with-ripgrep)
in local Git history.

```sh
alunan check --locked
alunan fmt --check
python3 -B verify_rg.py target/search-regex
python3 -B verify_cleanup.py "$(command -v alunan)"
```

The [comparison](verify_rg.py) runs the locked command and ripgrep on
the same inputs. It compares stdout and exit codes for generated cases
and 1,652 files in `2969554b928b2f01bb2112f06f0926d08a897505`.
`openC[he]+cked` selects 41 lines. `absent-pattern-296955[4]-zz`
selects none. For each directory, the verifier grants that directory
and passes the same ordered basenames to both programs.

The [cleanup check](verify_cleanup.py) builds temporary copies. It
checks the real Rust import restrictions, then substitutes a
[single-byte matcher](tests/matcher.rs) to count calls to `compile`
and `Drop`. The command source stays the same.
