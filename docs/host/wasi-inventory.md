# WASI declaration inventory

See [WASI](wasi.md) for admission rules and sources. Group by package, interface and resource. Each resource also has implicit drop.

## 0.2.12

181 explicit callables and 25 resources.

| Package and interface | Resource | Declarations |
| --- | --- | --- |
| [cli/environment](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/environment.wit) |  | get-environment, get-arguments, initial-cwd |
| [cli/exit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/exit.wit) |  | exit, exit-with-code |
| [cli/run](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/run.wit) |  | run |
| [cli/stdin](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/stdio.wit) |  | get-stdin |
| [cli/stdout](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/stdio.wit) |  | get-stdout |
| [cli/stderr](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/stdio.wit) |  | get-stderr |
| [cli/terminal-input](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/terminal.wit) | terminal-input |  |
| [cli/terminal-output](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/terminal.wit) | terminal-output |  |
| [cli/terminal-stdin](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/terminal.wit) |  | get-terminal-stdin |
| [cli/terminal-stdout](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/terminal.wit) |  | get-terminal-stdout |
| [cli/terminal-stderr](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/terminal.wit) |  | get-terminal-stderr |
| [clocks/monotonic-clock](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/clocks/wit/monotonic-clock.wit) |  | now, resolution, subscribe-instant, subscribe-duration |
| [clocks/timezone](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/clocks/wit/timezone.wit) |  | display, utc-offset |
| [clocks/wall-clock](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/clocks/wit/wall-clock.wit) |  | now, resolution |
| [filesystem/preopens](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/preopens.wit) |  | get-directories |
| [filesystem/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/types.wit) | descriptor | read-via-stream, write-via-stream, append-via-stream, advise, sync-data, get-flags, get-type, set-size, set-times, read, write, read-directory, sync, create-directory-at, stat, stat-at, set-times-at, link-at, open-at, readlink-at, remove-directory-at, rename-at, symlink-at, unlink-file-at, is-same-object, metadata-hash, metadata-hash-at |
| [filesystem/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/types.wit) | directory-entry-stream | read-directory-entry |
| [filesystem/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/types.wit) |  | filesystem-error-code |
| [http/incoming-handler](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/handler.wit) |  | handle |
| [http/outgoing-handler](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/handler.wit) |  | handle |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) |  | http-error-code |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | fields | constructor, from-list, get, has, set, delete, append, entries, clone |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | incoming-request | method, path-with-query, scheme, authority, headers, consume |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | outgoing-request | constructor, body, method, set-method, path-with-query, set-path-with-query, scheme, set-scheme, authority, set-authority, headers |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | request-options | constructor, connect-timeout, set-connect-timeout, first-byte-timeout, set-first-byte-timeout, between-bytes-timeout, set-between-bytes-timeout |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | response-outparam | send-informational, set |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | incoming-response | status, headers, consume |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | incoming-body | %stream, finish |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | future-trailers | subscribe, get |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | outgoing-response | constructor, status-code, set-status-code, headers, body |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | outgoing-body | write, finish |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit) | future-incoming-response | subscribe, get |
| [io/error](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/error.wit) | error | to-debug-string |
| [io/poll](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/poll.wit) | pollable | ready, block |
| [io/poll](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/poll.wit) |  | poll |
| [io/streams](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/streams.wit) | input-stream | read, blocking-read, skip, blocking-skip, subscribe |
| [io/streams](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/streams.wit) | output-stream | check-write, write, blocking-write-and-flush, flush, blocking-flush, subscribe, write-zeroes, blocking-write-zeroes-and-flush, splice, blocking-splice |
| [random/insecure-seed](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/insecure-seed.wit) |  | insecure-seed |
| [random/insecure](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/insecure.wit) |  | get-insecure-random-bytes, get-insecure-random-u64 |
| [random/random](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/random.wit) |  | get-random-bytes, get-random-u64 |
| [sockets/instance-network](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/instance-network.wit) |  | instance-network |
| [sockets/ip-name-lookup](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/ip-name-lookup.wit) |  | resolve-addresses |
| [sockets/ip-name-lookup](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/ip-name-lookup.wit) | resolve-address-stream | resolve-next-address, subscribe |
| [sockets/network](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/network.wit) | network |  |
| [sockets/network](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/network.wit) |  | network-error-code |
| [sockets/tcp-create-socket](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/tcp-create-socket.wit) |  | create-tcp-socket |
| [sockets/tcp](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/tcp.wit) | tcp-socket | start-bind, finish-bind, start-connect, finish-connect, start-listen, finish-listen, accept, local-address, remote-address, is-listening, address-family, set-listen-backlog-size, keep-alive-enabled, set-keep-alive-enabled, keep-alive-idle-time, set-keep-alive-idle-time, keep-alive-interval, set-keep-alive-interval, keep-alive-count, set-keep-alive-count, hop-limit, set-hop-limit, receive-buffer-size, set-receive-buffer-size, send-buffer-size, set-send-buffer-size, subscribe, shutdown |
| [sockets/udp-create-socket](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/udp-create-socket.wit) |  | create-udp-socket |
| [sockets/udp](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/udp.wit) | udp-socket | start-bind, finish-bind, %stream, local-address, remote-address, address-family, unicast-hop-limit, set-unicast-hop-limit, receive-buffer-size, set-receive-buffer-size, send-buffer-size, set-send-buffer-size, subscribe |
| [sockets/udp](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/udp.wit) | incoming-datagram-stream | receive, subscribe |
| [sockets/udp](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/udp.wit) | outgoing-datagram-stream | check-send, send, subscribe |

## 0.3.3

132 explicit callables and 9 resources.

| Package and interface | Resource | Declarations |
| --- | --- | --- |
| [cli/environment](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/environment.wit) |  | get-environment, get-arguments, get-initial-cwd |
| [cli/exit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/exit.wit) |  | exit, exit-with-code |
| [cli/run](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/run.wit) |  | run |
| [cli/stdin](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/stdio.wit) |  | read-via-stream |
| [cli/stdout](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/stdio.wit) |  | write-via-stream |
| [cli/stderr](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/stdio.wit) |  | write-via-stream |
| [cli/terminal-input](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/terminal.wit) | terminal-input |  |
| [cli/terminal-output](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/terminal.wit) | terminal-output |  |
| [cli/terminal-stdin](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/terminal.wit) |  | get-terminal-stdin |
| [cli/terminal-stdout](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/terminal.wit) |  | get-terminal-stdout |
| [cli/terminal-stderr](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/terminal.wit) |  | get-terminal-stderr |
| [clocks/monotonic-clock](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/clocks/wit/monotonic-clock.wit) |  | now, get-resolution, wait-until, wait-for |
| [clocks/system-clock](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/clocks/wit/system-clock.wit) |  | now, get-resolution |
| [clocks/timezone](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/clocks/wit/timezone.wit) |  | iana-id, utc-offset, to-debug-string |
| [filesystem/preopens](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/filesystem/wit/preopens.wit) |  | get-directories |
| [filesystem/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/filesystem/wit/types.wit) | descriptor | read-via-stream, write-via-stream, append-via-stream, advise, sync-data, get-flags, get-type, set-size, set-times, read-directory, sync, create-directory-at, stat, stat-at, set-times-at, link-at, open-at, readlink-at, remove-directory-at, rename-at, symlink-at, unlink-file-at, is-same-object, metadata-hash, metadata-hash-at |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/types.wit) | fields | constructor, from-list, get, has, set, delete, get-and-delete, append, copy-all, clone |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/types.wit) | request | new, get-method, set-method, get-path-with-query, set-path-with-query, get-scheme, set-scheme, get-authority, set-authority, get-options, get-headers, consume-body |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/types.wit) | request-options | constructor, get-connect-timeout, set-connect-timeout, get-first-byte-timeout, set-first-byte-timeout, get-between-bytes-timeout, set-between-bytes-timeout, clone |
| [http/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/types.wit) | response | new, get-status-code, set-status-code, get-headers, consume-body |
| [http/filter-handler](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/worlds.wit) |  | handle-request, handle-response |
| [http/handler](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/worlds.wit) |  | handle |
| [http/client](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/worlds.wit) |  | send |
| [random/insecure-seed](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/insecure-seed.wit) |  | get-insecure-seed |
| [random/insecure](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/insecure.wit) |  | get-insecure-random-bytes, get-insecure-random-u64 |
| [random/random](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/random.wit) |  | get-random-bytes, get-random-u64 |
| [sockets/ip-name-lookup](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/sockets/wit/ip-name-lookup.wit) |  | resolve-addresses |
| [sockets/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/sockets/wit/types.wit) | tcp-socket | create, bind, connect, listen, send, receive, get-local-address, get-remote-address, get-is-listening, get-address-family, set-listen-backlog-size, get-keep-alive-enabled, set-keep-alive-enabled, get-keep-alive-idle-time, set-keep-alive-idle-time, get-keep-alive-interval, set-keep-alive-interval, get-keep-alive-count, set-keep-alive-count, get-hop-limit, set-hop-limit, get-receive-buffer-size, set-receive-buffer-size, get-send-buffer-size, set-send-buffer-size |
| [sockets/types](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/sockets/wit/types.wit) | udp-socket | create, bind, connect, disconnect, send, receive, get-local-address, get-remote-address, get-address-family, get-unicast-hop-limit, set-unicast-hop-limit, get-receive-buffer-size, set-receive-buffer-size, get-send-buffer-size, set-send-buffer-size |

## Historical snapshot-01

45 export declarations.

args_get, args_sizes_get, environ_get, environ_sizes_get, clock_res_get, clock_time_get, fd_advise, fd_allocate, fd_close, fd_datasync, fd_fdstat_get, fd_fdstat_set_flags, fd_fdstat_set_rights, fd_filestat_get, fd_filestat_set_size, fd_filestat_set_times, fd_pread, fd_prestat_get, fd_prestat_dir_name, fd_pwrite, fd_read, fd_readdir, fd_renumber, fd_seek, fd_sync, fd_tell, fd_write, path_create_directory, path_filestat_get, path_filestat_set_times, path_link, path_open, path_readlink, path_remove_directory, path_rename, path_symlink, path_unlink_file, poll_oneoff, proc_exit, proc_raise, sched_yield, random_get, sock_recv, sock_send, sock_shutdown.
