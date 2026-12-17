# 0731. Use one committed edit for the reply and the event

## Question

Two editors submit different titles for issue 1 at version 1. Which
title can the caller send to subscribers? Can a read-only caller
start the storage adapter with the same request?

```sh
rg -n 'Access\.|handleDecoded|Route\.Edit|editJson|Response\.Edited' examples/issue-service/src
rg -n 'fn (decode|edit|execute)|runTool|StoreError\.Storage' examples/issue-storage/src/lib.alu
rg -n 'BEGIN IMMEDIATE|UPDATE issues|INSERT INTO events|as db, db|stdout|OSError' examples/issue-storage/adapter.py
```

Follow the [handler](../../examples/issue-service/src/lib.alu) through
the [storage call](../../examples/issue-storage/src/lib.alu) to the
[adapter](../../examples/issue-storage/adapter.py). Only an editor
can reach `edit`. SQLite checks the expected version in the update.
The same transaction inserts the winning snapshot into `events`.
The other edit returns `Stale` and supplies no bytes to publish.

## Decision

The caller supplies an access decision for each request. The service
trusts that decision. To see who granted access, follow the caller
that constructs `Access`. The process grants authorize the adapter to
run. They say nothing about who can edit an issue.

`handleRequest` checks for denied access before it calls the
[route decoder](0720-issue-routes.md). It passes the result to
`handleDecoded`. A caller that already decoded the request can enter
there directly. Both paths check access before storage. The route
carries no title, so the caller must supply the original body bytes.

Require room for the [largest edit](0720-issue-routes.md#render-the-committed-values)
before calling storage. Even a small fetch needs a 6,254-byte destination.
This costs memory per request but prevents a short buffer from hiding a
committed write.

After the [transaction](0710-issue-storage.md) succeeds, encode the
returned snapshot once. A second fetch could see a later edit.
`Edited(n)` gives the caller one byte range for both uses. The caller
must send or copy the bytes before reusing the buffer. The service
neither publishes events nor tracks delivery.

## Lost replies

The adapter writes its reply after leaving the transaction. An event
insert that fails and an output write that raises `OSError` can both
return status 5. Only the second case leaves the edit committed.
The service reports `Uncertain` for both writes. A caller that loses
the reply must check saved state before retrying. Reusing the old
version cannot commit the same edit twice. Creation has no such guard.

## Evidence

Run the [package checks](../../examples/issue-service/README.md#verify).
The [native caller](../../examples/issue-service/tests/caller/src/main.alu)
exercises both entry points. The [verifier](../../examples/issue-service/verify.py)
grants a tool that creates a file on launch. Denied calls leave the
directory empty. An allowed read creates the file.

With the real adapter, two callers edit version 1. The verifier checks
the winning bytes against the single event row and fetches the issue
in a new process. A trigger aborts an event insert to test rollback.
A wrapper discards a successful reply and exits with status 5 to test
a lost reply. The verifier reopens SQLite to distinguish the outcomes.
