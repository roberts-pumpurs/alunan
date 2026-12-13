# The grep pilot

The [first milestone](adr/0000-first-compiler.md) reads standard input and
prints lines that contain a literal pattern.

For the first tests, use one nonempty byte pattern without a newline. Match
case exactly. Treat a line feed as the separator and every other byte as
data. Print each matching line once and finish it with a line feed.

Use these commands as references for the examples below.

```sh
rg --no-config --color never -a -F ark -
grep -a -F ark
```

The pattern is `ark`. Here `\n` means a line feed, `\r` a carriage return
and `\0` a zero byte. Both commands produced the following results with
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
| `xxxxxxxarkyyyyyyy\n` | `xxxxxxxarkyyyyyyy\n` | 0 |

## The case that forces a memory decision

Give the reader an eight-byte buffer. The last example splits into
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

Repeat the cases with one-byte reads and with the entire input available.
Inject a read failure and a write failure. For either error, propose a
diagnostic on standard error and exit status 2. A failed search must remain
distinguishable from a successful search that found no matches.

Add file traversal and regular expressions separately once the streaming
cases work. Each introduces a different reason to allocate memory.
