# 0245. Check UTF-8 progress across live WebSocket fragments

Accepted for [consecutive messages](0235-consecutive-fragment-sequences.md).

## Question

A peer sends `61`, then `F0 9F`, then a ping. Another peer appends
bytes to a binary message. Where does the server resume validation
when the first peer sends `8C 8D E2`? Which bytes reach each socket?

```sh
rg -n 'append|validated|finish|InvalidText' examples/websocket/src/frames.alu
rg -n 'utf8Prefix|incomplete' src/library/bytes.alu
rg -n 'validated|if split|if reject' tests/dispatch.py
rg -n 'utf8Prefix|validPrefix|matchesStep|rejectsText|textFinish' verification/Dispatch.lean
rg -n 'forget_offset|Split|LostOffset' tests/dispatch_storage.py
```

Follow `MessageState.append` to [utf8Prefix](0161-utf8-prefix.md).
The server holds three bytes for the first peer. Only `61` forms a
complete character. The ping leaves both counts alone. Validation
resumes at byte offset 1. The next fragment completes the four-byte
character and starts another. The server now holds six bytes and has
validated five.

## Decision

Keep the typed server unchanged. The [recorder](../../tests/dispatch.py)
reads the fragment tag, byte count and validated offset on entry to
`readFrame` and on return. [Dispatch](../../verification/Dispatch.lean)
recomputes the offset from the whole message on that admission. This
costs a rescan in the test and lets Lean check the server's saved offset
without using it to choose which bytes to validate.

Lean first checks the entire byte array. If it fails, `utf8Prefix`
tries the last one, two or three bytes as an unfinished character.
A lone lead byte must be in `C2` through `F4`. After the second byte,
`80` can fill each missing position for Lean's UTF-8 check.
`validPrefix` proves that the bytes before the offset form valid UTF-8
and any remaining bytes pass this incomplete-character check.
`textFinish` requires the entire message to be valid. `finish` checks
the opcode, recipient and every byte of the echo.

A rejected frame ends the task without another read. Record it on
`retire` so [storage replay](../../verification/Storage.lean) counts
one read and one release. Follow `receive` after `readFrame` returns
to find the close. A bad nonfinal continuation leaves the old counts
intact. A truncated final character fails after `finish` resets them.
Both paths must send close code 1007 to the offending peer.

## Check

Run these commands with the pinned Lean packages available.

```sh
cargo build --locked
python3 -Bu tests/dispatch.py
python3 -Bu tests/dispatch_storage.py
```

The binary peer receives `a!b` before the text peer supplies `82 AC`
and receives `a🌍€`. On the next messages, the text peer
sends `61 F0` followed by nonfinal `80`. The second byte of a character
that starts with `F0` must be at least `90`. The other peer sends
`62 E2` followed by final `82`. Clearing the final bit in the replay
keeps `E2 82` pending.

The [storage test](../../tests/dispatch_storage.py) compiles a variant
that stores only the newly validated count. It reports offset 0 in
place of 1 and sends identical replies. Lean rejects the run and
accepts it after correcting only the observed offsets.

## Limits

The native run samples one two-peer schedule on one worker. The replay
allows up to four bytes per masked fragment and 125 per message. It checks
frame boundaries and socket replies. It cannot tell how often the
server reads an earlier byte or prove the native validator correct
for every input.
