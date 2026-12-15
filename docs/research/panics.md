# Which cleanup runs after a panic?

Give [grep](../../examples/grep.alu) the bytes `b"ba"` without a newline.
It saves them in `pending`. If the next read fails, can the caller keep
running while grep skips `Buffer.free`?

## A Rust experiment

The [probe](panic_probe.rs) gives the pending buffer two observable
operations. Calling `release(self)` prints `release`. Rust calls the
destructor, which prints `drop`, before it destroys the inner `Vec`.
Only the first operation corresponds to an explicit Alunan release.

A closure gives `?` the same local exit as grep's `attempt`. A panic
hook prints `hook`. The caller wraps the whole search in
[`catch_unwind`](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html).
Moving the catch inside the search would change which values survive.

I ran all six cases on arm64 macOS with rustc 1.96.1. Each cell lists
the messages in order.

| Second read | `-C panic=unwind` | `-C panic=abort` |
| --- | --- | --- |
| Returns `b"rk\n"` | `release drop ok` | `release drop ok` |
| Returns `Err` | `release drop error` | `release drop error` |
| Calls `panic!` | `hook drop caught` | `hook` then SIGABRT |

Unwinding ran the destructor. It skipped the ordinary statement
`pending.release()`. In Alunan, [explicit cleanup](../adr/0014-explicit-cleanup.md)
is the only release. Adding a catch around `search` would let the caller
continue after losing the buffer unless the language also changed how
cleanup works.

Run this in a subshell at the repository root. The final child process
deliberately aborts. The shell can print its own signal message.

```sh
(
  ulimit -c 0
  tmp=$(mktemp -d) || exit 1
  trap 'rm -f "$tmp/unwind" "$tmp/abort"; rmdir "$tmp"' EXIT
  for strategy in unwind abort; do
    rustc --edition 2024 -C panic="$strategy" docs/research/panic_probe.rs \
      -o "$tmp/$strategy" || exit 1
    for mode in ok error panic; do
      echo "$strategy $mode"
      "$tmp/$strategy" "$mode"
    done
  done
)
```

Rust's [direct process abort](https://doc.rust-lang.org/std/process/fn.abort.html)
skips even the panic hook. This matters for Alunan because a hook that
prints a message would need an I/O effect. Zig's
[`@panic`](https://ziglang.org/documentation/0.15.2/#panic) returns
`noreturn` and calls a handler the application can supply. The return
type alone tells a reviewer nothing about what that handler does.

## What can a signature promise?

Rust's [`no-panic` crate](https://docs.rs/no-panic/latest/no_panic/)
can fail the link if the compiler cannot rule out a panic. It requires
unwinding and can depend on inlining. A library author running
`cargo check` gets no such check. Alunan can check the declared effects
of each call before optimization.

[Koka](https://koka-lang.github.io/koka/doc/book.html#sec-effect-types)
tracks exceptions with `exn` and possible nontermination with `div`.
For Alunan, a scan that keeps reading forever and a reader that kills
the process need different signatures. A caller can tolerate one and
forbid the other.

## Can a handler safely catch a failure?

[Austral's file example](https://austral-lang.org/spec/spec.html#linear-types-exceptions-example)
throws before the only call that closes a file. The catch runs after
the file owner has gone out of scope. Austral also provides an
[`abort` function](https://austral-lang.org/spec/spec.html#austral.pervasive-abort)
that writes a diagnostic and terminates the program.

Tang and colleagues show a way to combine handlers with linear resources
in [Soundly Handling Linearity](https://popl24.sigplan.org/details/POPL-2024-popl-research-papers/56/Soundly-Handling-Linearity).
The compiler tracks how often a handler can resume the rest of the
computation. In grep, that work includes the one call to `Buffer.free`.
Discarding the work can lose the release. Replaying it can release the
same buffer twice. An ordinary handler that returns `Err` once preserves
grep's existing cleanup path.

Even an uncatchable abort leaves a question about external effects.
[Move](https://move-book.com/reference/abort-and-assert/) requires the
deployment to roll back the transaction on abort. A grep process cannot
recall a line the next program in the pipeline has already read.

[ADR 0047](../adr/0047-abort.md) allows immediate process abort with
live owners. [ADR 0048](../adr/0048-panic-recovery.md) requires the
compiler to account for every owner on the way to a panic handler.
