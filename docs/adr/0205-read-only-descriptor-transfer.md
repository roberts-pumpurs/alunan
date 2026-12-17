# 0205. Transfer one read-only file over a private socket pair

Accepted for macOS and Linux.

## Question

Can the receiver append to the file, or read another file the launcher
left open?

```sh
rg -n 'HandleExport|readTransferred' tests/library/descriptor.alu
rg -n 'transfer_grant|accept_read|SCM_RIGHTS|close_received' src/adr_0071_host_environments/transfer.c
target/debug/alunan explain --host tests/library/descriptor.alu
```

Follow [readTransferred](../../src/adr_0071_host_environments/transfer.alu)
to [HandleExport_transfer](../../src/adr_0071_host_environments/transfer.c).
The effect list shows who can request the transfer. Read the launch
environment to identify the file. The program alone cannot tell you
which file the launcher chose or where its offset starts.

## Decision

Bind one inherited regular file. The launcher passes the same `fd:N`
to `ALUNAN_HANDLE_EXPORT`, `ALUNAN_HANDLE_IMPORT`, and `ALUNAN_HANDLE_READ`.
Use a decimal descriptor number above 2. A missing grant, a mismatch,
a closed descriptor, or a mode other than read-only fails launch with
status 2. Reject append mode even on a read-only file.

Each call to `std::fs::transfer::readTransferred` creates a private Unix
datagram pair under `SocketPair`. The sender passes the file in one
`SCM_RIGHTS` record with a one-byte version of 1. Sending requires
`NetSend` and `HandleExport`. Receiving requires `NetReceive` and
`HandleImport`. The pair gives neither endpoint access to other peers.

The receiver checks the payload, control data, mode, device, and inode.
Only one read-only descriptor for the granted file qualifies. Under
`FsRead` the provider reads once into the caller's slice, retrying an
interrupted read. The call needs `Stall`. It returns the byte count,
which can be short. Zero means EOF for a nonempty slice.

The sender retains the original descriptor. Both descriptors share an
offset. The launcher must keep the original open and control aliases.
The private sender establishes which open file description crosses the
socket. Device and inode alone cannot distinguish two opens of one file.
Reject calls from workers that could race on the offset. The receiver
gets no Alunan file owner, raw number, or append operation. This scope
covers one process. It cannot exchange files with an external peer.

## Cleanup

Close both sockets under `HandleClose` and every received descriptor
under `FsClose`. Consume each owner once, even if close fails. Reject
extra or missing rights and payload truncation as `InvalidGrant`.
Report `MSG_CTRUNC` as `Truncated` after closing all delivered rights.
A simultaneous cleanup failure adds the `Close` suffix to the primary
error. After a successful read, `Close(n)` preserves the count because
the shared offset has advanced.

On macOS 27 a short control buffer can leave installed descriptors whose
numbers the receiver never sees. Reserve space for a full rights record
there. On Linux the kernel discards excess rights, and alignment can leave
room for two descriptors even in a buffer sized for one.

## Check

Run `cargo test --locked descriptor_transfer` and `sh tests/linux.sh`.
The [fault fixture](../../tests/library/descriptor-errors.c) substitutes
another file and a writable open of the same file. It attempts a write
through the received descriptor and checks the open descriptor set
before process exit. Linux sends four rights into a short buffer.
On macOS the fixture receives all four and injects `MSG_CTRUNC` so
the test can account for every installed descriptor.
