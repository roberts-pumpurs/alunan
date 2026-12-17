# 0283. Keep two file grants through an owned record

Accepted for [typed remainders](0021-typed-remainders.md),
[scoped I/O](0029-scoped-io.md), [generic scopes](0030-generic-scopes.md)
and [grant identity](0031-grant-identity.md).

## Question

Which grant closes the first file after `deliver` removes the second?
Both opens in [the program](../../tests/programs/record-grants.alu)
use `Logs` and the path `api/hits.log`.

```sh
rg -n 'with grant|openAppend|Pair<|pack\(|move files|move rest|send\(|\.close' tests/programs/record-grants.alu
```

Follow `hits` from `left<A>` to the first argument of `pack`. The
constructor initializes `second` first. The field names put `hits` in
`first` and `copyLog` in `second`. The annotation `Pair<Logs, A, Logs, B>`
checks that order at the call. Reversing the arguments gives
`Pair<Logs, B, Logs, A>` and fails the check.

In `deliver`, the first split gives `second` to `send` under grant `B`.
The remainder still owns `first` under grant `A`. Follow the second
split to the other call to `send`. Each call attempts the append and
then consumes the file in `AppendFile.close`, even if the append failed.

## Decision

A record can declare two policy and grant pairs. Each pair names one
direct append file. The compiler checks the pairs in declaration order.

```text
struct Pair<S, G, T, H> {
    first: AppendFile<S, G>,
    second: AppendFile<T, H>,
}
```

A helper taking `Pair<S, G, S, H>` accepts two grants under one policy.
A helper taking `Pair<S, G, S, G>` requires the same grant twice.
Independent parameters permit the same grant or different grants.
To fix which one goes where, tie the parameters to other inputs or
give the result an explicit type. A generic call alone can infer either
order. Searching for the concrete grants misses the generic effects.
Check both substitutions in the helper's `needs` clause.

Like [record allocators](0216-record-allocators.md), a selection keeps
the slots of the surviving fields. A return type can spell
`Pair<S, G, T, H> without { first }`. Only `T, H` survive. A generic
input cannot supply `S, G` through the removed field. The checker uses
the same slots for callback arguments and results. The runtime record
contains only the source fields. Neither engine compares grant IDs.

This extends the single-scope rule in ADR 0030 for two direct files.
Nested file owners still share one scope. A file record cannot also
declare allocator parameters. The host still checks each open.

## Evidence

```sh
cargo test --locked --bin alunan --test native_grep --test packages -- record_grants grant_identity file_record
```

The [package test](../../tests/packages.rs) builds a command with two
managed directories. [Native launch](0121-directory-inputs.md) selects
them by policy name, so it uses `Logs` and `Audit` with identical
patterns. A missing second file leaves the first unchanged. With both
files present, each keeps its prefix and gains the event bytes.

The interpreter and [embedded native host](../../tests/grant_host.c)
supply two directory handles under the same policy. The
[expected traces](../../tests/support/grants.rs) cover failure of either
open and every combination of append and close failures. If the second
open fails, only the first file closes. Once both opens succeed,
`deliver` attempts both sends and reports the second file's failure
first. A failed close consumes its owner.
