# The grep pilot

Run [the pilot](../examples/grep.alu) with the
[build instructions](../README.md#run-the-grep-matcher). It accepts a
literal byte pattern and reads standard input in chunks. It borrows
complete lines and [grows a buffer](adr/0004-allocation.md#runnable-prototype)
for unfinished lines. The pilot validates arguments and writes diagnostics in Alunan.
Run `cargo test --locked grep_pilot` for the interpreter cases.

For the first tests, use one nonempty byte pattern without a newline. Match
case exactly. Treat a line feed as the separator and every other byte as
data. Print each matching line once and finish it with a line feed.

Use these commands as references for the examples below.

```sh
rg --no-config --color never -a -F ark -
grep -a -F ark
```

The pattern is `ark`. Here `\n` means a line feed, `\r` a carriage return
and `\0` a zero byte. `\xFF` is a single byte with value 255.
Both commands produced the following results with
empty standard error on the development machine.

| Standard input | Standard output | Exit status |
| --- | --- | --- |
| Empty | Empty | 1 |
| `quiet\n` | Empty | 1 |
| `bark\nark ark\noak\n` | `bark\nark ark\n` | 0 |
| `bark` | `bark\n` | 0 |
| `ark\r\n` | `ark\r\n` | 0 |
| `ark\0\n` | `ark\0\n` | 0 |
| `ark\nark\n` | `ark\nark\n` | 0 |
| `ark\nbark` | `ark\nbark\n` | 0 |
| `xxxxxxxarkyyyyyyy\n` | `xxxxxxxarkyyyyyyy\n` | 0 |
| `ark\n\n\nark\xFF\n` | `ark\nark\xFF\n` | 0 |

## The case that forces a memory decision

Give the reader an eight-byte buffer. The line with seven leading
copies of `x` splits into
`xxxxxxxa`, `rkyyyyyy` and `y\n`. The matcher must recognize a pattern
across a read boundary. The printer must also recover the seven bytes that
precede it.

Now put a million copies of `x` before `ark\n`. Both reference commands
printed all 1,000,004 bytes. Changing the suffix to `oak\n` produced no
output and exit status 1. Until the reader finds a match, it cannot print
the prefix. Standard input may be a pipe that it cannot rewind.
A program that prints complete matching lines
needs somewhere to keep that prefix or a documented limit on line length.
Counting matching lines alone avoids that requirement.

## Reading the full pilot

Search for `SearchPattern` to find the type required by `search`.
Follow `validPattern` to the guard in `main`. Its failure branch
returns before any read. The [refinement rules](adr/0034-general-refinements.md)
let the success path pass `pattern` directly without a second scan.

Search for `n <= into.len()` to find what each input handler promises.
After `Input.read` succeeds, `end < n` puts `chunk[end]` inside the
buffer. The count also limits the scan to the bytes just read.

Search for [`Stall`](adr/0045-termination.md) in `search` and `main`.
The compiler can bound one scan, but stdin can keep supplying chunks.
`main` inherits that possibility by calling `search`. The two loops
in `matches` must finish even when called from a streaming search.

`matches` compares bytes at each possible start position.
It can take time proportional to the line length times the pattern
length. It needs no allocator or I/O. `report` calls it once per line
and writes the whole line on the first match.

Search for `Alloc<A>` in `main` and `search`. The host supplies one
[allocator identity](adr/0027-allocator-identity.md). The explicit
`alloc` argument carries it into `search`, where `pending: Buffer<A>`
requires that same allocator for growth and release. Search for
[`Free<A>`](adr/0028-resource-effects.md) too. Growth can return an
old block before the final `Buffer.free`. Neither function resets an arena.

Search for `appendGrowing` in `search`. A complete line in one read
borrows the stack array directly. If a read ends partway through a line,
the program saves the suffix in `pending`. Subsequent reads append to
that buffer until a line feed or end of input. The program can retain
capacity for the longest split line. Even a short line can require
allocation if a read splits it or the final line lacks a line feed.

## Who frees a split line?

```sh
rg -n 'fn search|defer|move pending|Input.read|appendGrowing|report\(' examples/grep.alu
```

`search` owns one buffer for the whole stream. Two adjacent lines
name the owner and its release.

```text
let mut pending: Buffer<A> = Buffer.empty();
defer Buffer.free(move pending, alloc);
```

[`defer`](adr/0052-defer.md) reserves the final move. The loop can
still grow, borrow and clear the buffer. A zero-byte read breaks out
of the loop. The buffer stays live so `report` can print a final line
without a newline. With input `ark\nbark`, the first match already set
`found` to true. The final call must still run to print `bark`.

If that write fails, the `?` on `Output.line(line)` returns the error
from `report`. The `?` on `report` returns it from `search`. The borrow
ends and the scheduled release runs before `main` prints a diagnostic.
A read or growth failure takes the same exit. Success also runs the
release. The host owns the standard streams and keeps them open.

All five `?` sites in `search` propagate ordinary
[`Result` errors](adr/0049-typed-raise.md) to `main`.
None needs an `attempt` block for local recovery.
An `errdefer` would leave the buffer unconsumed on success.

Run the [cleanup model](complexity-audit.md#where-the-buffer-is-freed)
to check the exits in the draft and see what happens if the release
moves inside the loop.

```sh
uv run --script docs/research/complexity/audit.py
uv run --script docs/research/complexity/defer.py
```

## Provisional host and library contracts

- The host supplies the program name at `argv[0]`, a borrowed byte
  pattern at `argv[1]` and an allocator. Grep accepts exactly one
  argument after the name. It treats a leading hyphen literally.
- The `StandardInput` handler calls `Stdin.read` to fill up to 8,192
  bytes of the stack array. Only zero means end of input. The
  `Terminal` handler sends a match to `Stdout.line`. The `fail` helper
  writes to [Stderr](adr/0125-standard-error.md). Each line operation
  writes the bytes plus a line feed or reports a write failure.
- The library supplies `ReadError`, `WriteError` and `OutOfMemory`.
  The pilot assumes these errors own no resources. All three stream
  operations can wait.
- `Buffer.empty` requests no storage. `appendGrowing` uses the caller's
  allocator for growth and leaves a releasable buffer on failure.
  `bytes()` borrows the initialized region. `clear()` keeps capacity.
  `Buffer.free` consumes the owner and uses the same allocator.
- The pilot uses [byte slices and literals](adr/0025-bytes-and-text.md),
  `usize` lengths, half-open ranges, checked indexing and short-circuit
  boolean operators. The prototype accepts fixed byte arrays, stream
  loops and allocator arguments. Both `b'\n'` and `10u8` denote line feed. [Literal tests](../tests/programs/bytes.alu)
  exercise zero bytes, escapes and compile-time bounds.

## Failure cases

Repeat the byte cases with one-byte reads, eight-byte reads and the
entire input available. On a failure, keep any output already written,
stop searching and return 2. A failure writing the diagnostic leaves
the status at 2.

| Injected condition | Expected behavior |
| --- | --- |
| Missing, extra, empty or multiline pattern | Print a diagnostic before reading input. |
| Pattern `ark\n` | Reject the line feed at the last possible offset before reading input. |
| Read fails after `ark` with no line feed | Report a read failure. Never print a partial line on a read error. |
| Second write fails on three matching lines | Keep the first line and never attempt the third write. |
| Second write fails on `ark\nbark` at EOF | Keep `ark\n`, report the write failure and return 2 despite the earlier match. |
| First growth fails on one-byte reads of `ark\n` | Report an allocation failure and free the buffer once. |
| Allocator rejects all requests, one read of `ark\n` | Print the line, make zero growth requests and return 0. |

Add file traversal and regular expressions separately once the streaming
cases work. Each introduces a different reason to allocate memory.
