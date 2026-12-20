# System effects and grants

```alu
use std::fs::{PathPolicy, ReadDir, ReadFile, FsOpenRead, FsRead, FsClose, readInto};

struct Config implements PathPolicy {
    const pattern: Bytes = b"enabled"
}

fn enabled(file: &mut ReadFile<Config>) -> Bool needs FsRead<Config> {
    let mut flag = [0u8; 1];
    let Ok(n) = readInto(file, &mut flag) else { return false; };
    n == 1 && flag[0] == b'1'
}
```

[This program](../examples/read-flag.alu) checks the first byte of a file.
The helper borrows an open file. It can read from it. It has no directory
to search and no effect for opening another file.

```alu
fn main(root: &ReadDir<Config>) -> Int
    needs FsOpenRead<Config>, FsRead<Config>, FsClose<Config> {
    let Ok(opened) = root.openRead(b"enabled") else { return 1; };
    let mut file = move opened;
    let on = enabled(&mut file);
    match ReadFile.close(move file) { Ok(_) => {}, Err(_) => { return 1; }, };
    if on { 0 } else { 1 }
}
```

`main` borrows a directory from the launcher. Opening the file gives
`main` an owner. Calling `enabled` lends it the file. Closing the file
consumes the owner. Each operation appears in the signature.

## Run the same binary twice

From the repository root on a supported native host, run the following
commands in a shell that will continue after a nonzero exit.

```sh
work=$(mktemp -d)
mkdir "$work/config"
printf 1 > "$work/config/enabled"
alunan build examples/read-flag.alu -o "$work/flag"

env -u ALUNAN_DIR_READ_Config "$work/flag"
echo "$?"    # 2, the launcher refused to start main

ALUNAN_DIR_READ_Config="managed:$work/config" "$work/flag"
echo "$?"    # 0, the file starts with 1
```

Change the byte to `0` and repeat the last run. Expect status 1. This
example also returns 1 for an empty file or a file operation error.

The launch key combines the access mode `READ` with the policy name
`Config`. The [managed directory](adr/0120-managed-directories.md)
supplies the root. The pattern permits the relative name `enabled`.
Appending would require a separate directory grant and different effects.
See the [store example](reference/effects.md#native-directory-grants).

## Trace a call through std

```sh
alunan explain --host examples/read-flag.alu
```

```text
main → enabled → readInto → FsRead.read
```

The report shows the call path under `request`, the target implementation
under `binding` and the directory input under `launch`. You can inspect
all three without opening the directory.

[readInto](../src/library/readInto.alu) is an Alunan function. Its result
bounds the byte count by the destination length. It passes the actual
read to the file service.

```alu
pub fn readInto<S>(file: &mut ReadFile<S>, dest: &mut [u8])
    -> Result<{ n: usize | n <= dest.len() }, ReadError> needs FsRead<S> {
    file.read(&mut dest)
}
```

Remove `needs FsRead<Config>` from `enabled` in a copy. Run `alunan check`
on it. The compiler reports `readInto requires FsRead<Config>`. Supplying
a directory at launch cannot repair the missing declaration.

## Choose a service

These examples use native host bindings. Some services use inherited
handles or host defaults. Others require explicit launch grants.

| Task | Call and effects | What supplies it |
| --- | --- | --- |
| Write a line | [std::io::line](../src/library/line.alu) uses `Stdout` and `Stall` | Inherited standard output. The library handles short writes and adds a newline. |
| Grow a buffer | [appendGrowing](../tests/programs/owned-result.alu) uses `Alloc<A>` and `Free<A>` | The caller passes a mutable allocator. |
| Read a monotonic timestamp | [MonoNow.now](../examples/issue-auth/src/lib.alu) needs `MonoNow` | The host supplies a monotonic clock. |
| Fill random bytes | [Entropy.fill](../examples/issue-auth/src/lib.alu) needs `Entropy` | The host supplies randomness. The caller handles refusal. |
| Start workers | [std::thread::parallel](reference/concurrency.md) adds `Threads` to the worker's effects | `ALUNAN_THREADS=all` permits the native worker group. |
| Send a TCP reply | [std::net::sendAll](../src/library/sendAll.alu) needs `NetSend`, `Stall` and `Suspend` | The caller lends a connected stream. The [server](../examples/websocket/src/bin/server.alu) accepts it under `ALUNAN_LISTEN`. |
| Run a named tool | [std::process::runTool](adr/0402-granted-tools.md) needs `Spawn`, `ChildWait`, `SignalSend` and `Stall` | The launcher enables tools and grants the executable and arguments separately. |

## What can yield?

```alu
fn main() -> Int needs NetAccept, NetClose, NetReceive, NetSend, Stall, Suspend {
    withConnections(serve, connection)
}
```

In the [HTTP server](../examples/issue-http/server/src/main.alu),
`connection` handles one stream. If its read would block, another ready
connection can run on the same thread.

* [Suspend](adr/0005-suspension.md) marks a possible yield. It grants no socket access.
* [Stall](adr/0045-termination.md) means the compiler does not guarantee that the call returns.
* [serve](../examples/runtime/src/lib.alu) chooses the next TCP slot and its I/O budget. The [native host](../src/adr_0071_host_environments/network.c) waits for readiness and switches stacks.

[withConnections](../src/adr_0071_host_environments/serve.alu) is generic
over two sets of effects. It carries the driver's requirements `D` and
the connection handler's requirements `E` up to the caller. The compiler
allows `NetAccept`, `Threads`, `MonoNow`, local arena effects, `Stall` and
`Suspend` in the driver. The HTTP handler adds `NetReceive` and `NetSend`.
A [driver that also waits for worker signals](reference/concurrency.md#wait-for-a-socket-a-timer-or-another-thread)
uses `NetAccept.pollFor` and a private arena for its task group.

The TCP handler uses `NetAccept`. The [same scheduler with a stream handler](reference/concurrency.md#schedule-work-without-sockets)
uses only stdin and stdout. The handler supplies the waiting and resumption operations.
See [how to replace the driver](../examples/runtime/README.md).
