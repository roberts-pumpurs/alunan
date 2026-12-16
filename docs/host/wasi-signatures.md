# WASI call shapes

Use the [operation contracts](wasi-contracts.md) for effects and lifetime.
The [inventory](wasi-inventory.md) links to the WIT type definitions.
Each row gives a declaration line in its package file, receiver, ordered
inputs and output. A method borrows its receiver. Static calls have no
receiver borrow. Constructors create a resource. Preserve WIT's own
ownership conventions for named resource parameters. An empty input
list takes no explicit arguments. Unit means no result payload.
Read a future's inner result separately from its stream.

## 0.2.12

### [cli/environment.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/environment.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 12 | `environment.get-environment`  |  | `list<tuple<string, string>>` |
| 16 | `environment.get-arguments`  |  | `list<string>` |
| 21 | `environment.initial-cwd`  |  | `option<string>` |

### [cli/exit.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/exit.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 5 | `exit.exit`  | `status: result` | `Unit` |
| 16 | `exit.exit-with-code`  | `status-code: u8` | `Unit` |

### [cli/run.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/run.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 5 | `run.run`  |  | `result` |

### [cli/stdio.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/stdio.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 7 | `stdin.get-stdin`  |  | `input-stream` |
| 16 | `stdout.get-stdout`  |  | `output-stream` |
| 25 | `stderr.get-stderr`  |  | `output-stream` |

### [cli/terminal.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/cli/wit/terminal.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 35 | `terminal-stdin.get-terminal-stdin`  |  | `option<terminal-input>` |
| 48 | `terminal-stdout.get-terminal-stdout`  |  | `option<terminal-output>` |
| 61 | `terminal-stderr.get-terminal-stderr`  |  | `option<terminal-output>` |

### [clocks/monotonic-clock.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/clocks/wit/monotonic-clock.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 35 | `monotonic-clock.now`  |  | `instant` |
| 40 | `monotonic-clock.resolution`  |  | `duration` |
| 45 | `monotonic-clock.subscribe-instant`  | `when: instant` | `pollable` |
| 52 | `monotonic-clock.subscribe-duration`  | `when: duration` | `pollable` |

### [clocks/timezone.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/clocks/wit/timezone.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 16 | `timezone.display`  | `when: datetime` | `timezone-display` |
| 20 | `timezone.utc-offset`  | `when: datetime` | `s32` |

### [clocks/wall-clock.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/clocks/wit/wall-clock.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 39 | `wall-clock.now`  |  | `datetime` |
| 45 | `wall-clock.resolution`  |  | `datetime` |

### [filesystem/preopens.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/preopens.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 10 | `preopens.get-directories`  |  | `list<tuple<descriptor, string>>` |

### [filesystem/types.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/filesystem/wit/types.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 310 | `types.descriptor.read-via-stream`  | `offset: filesize` | `result<input-stream, error-code>` |
| 322 | `types.descriptor.write-via-stream`  | `offset: filesize` | `result<output-stream, error-code>` |
| 334 | `types.descriptor.append-via-stream`  |  | `result<output-stream, error-code>` |
| 340 | `types.descriptor.advise`  | `offset: filesize, length: filesize, advice: advice` | `result<_, error-code>` |
| 356 | `types.descriptor.sync-data`  |  | `result<_, error-code>` |
| 365 | `types.descriptor.get-flags`  |  | `result<descriptor-flags, error-code>` |
| 378 | `types.descriptor.get-type`  |  | `result<descriptor-type, error-code>` |
| 385 | `types.descriptor.set-size`  | `size: filesize` | `result<_, error-code>` |
| 393 | `types.descriptor.set-times`  | `data-access-timestamp: new-timestamp, data-modification-timestamp: new-timestamp` | `result<_, error-code>` |
| 412 | `types.descriptor.read`  | `length: filesize, offset: filesize` | `result<tuple<list<u8>, bool>, error-code>` |
| 429 | `types.descriptor.write`  | `buffer: list<u8>, offset: filesize` | `result<filesize, error-code>` |
| 446 | `types.descriptor.read-directory`  |  | `result<directory-entry-stream, error-code>` |
| 455 | `types.descriptor.sync`  |  | `result<_, error-code>` |
| 461 | `types.descriptor.create-directory-at`  | `path: string` | `result<_, error-code>` |
| 476 | `types.descriptor.stat`  |  | `result<descriptor-stat, error-code>` |
| 486 | `types.descriptor.stat-at`  | `path-flags: path-flags, path: string` | `result<descriptor-stat, error-code>` |
| 500 | `types.descriptor.set-times-at`  | `path-flags: path-flags, path: string, data-access-timestamp: new-timestamp, data-modification-timestamp: new-timestamp` | `result<_, error-code>` |
| 519 | `types.descriptor.link-at`  | `old-path-flags: path-flags, old-path: string, new-descriptor: borrow<descriptor>, new-path: string` | `result<_, error-code>` |
| 543 | `types.descriptor.open-at`  | `path-flags: path-flags, path: string, open-flags: open-flags, %flags: descriptor-flags` | `result<descriptor, error-code>` |
| 561 | `types.descriptor.readlink-at`  | `path: string` | `result<string, error-code>` |
| 572 | `types.descriptor.remove-directory-at`  | `path: string` | `result<_, error-code>` |
| 581 | `types.descriptor.rename-at`  | `old-path: string, new-descriptor: borrow<descriptor>, new-path: string` | `result<_, error-code>` |
| 597 | `types.descriptor.symlink-at`  | `old-path: string, new-path: string` | `result<_, error-code>` |
| 609 | `types.descriptor.unlink-file-at`  | `path: string` | `result<_, error-code>` |
| 621 | `types.descriptor.is-same-object`  | `other: borrow<descriptor>` | `bool` |
| 643 | `types.descriptor.metadata-hash`  |  | `result<metadata-hash-value, error-code>` |
| 650 | `types.descriptor.metadata-hash-at`  | `path-flags: path-flags, path: string` | `result<metadata-hash-value, error-code>` |
| 663 | `types.directory-entry-stream.read-directory-entry`  |  | `result<option<directory-entry>, error-code>` |
| 677 | `types.filesystem-error-code`  | `err: borrow<error>` | `option<error-code>` |

### [http/handler.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/handler.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 19 | `incoming-handler.handle`  | `request: incoming-request, response-out: response-outparam` | `Unit` |
| 45 | `outgoing-handler.handle`  | `request: outgoing-request, options: option<request-options>` | `result<future-incoming-response, error-code>` |

### [http/types.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/http/wit/types.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 121 | `types.http-error-code`  | `err: borrow<io-error>` | `option<error-code>` |
| 183 | `types.fields.constructor`  |  | `fields` |
| 199 | `types.fields.from-list` static | `entries: list<tuple<field-name,field-value>>` | `result<fields, header-error>` |
| 208 | `types.fields.get`  | `name: field-name` | `list<field-value>` |
| 213 | `types.fields.has`  | `name: field-name` | `bool` |
| 223 | `types.fields.set`  | `name: field-name, value: list<field-value>` | `result<_, header-error>` |
| 233 | `types.fields.delete`  | `name: field-name` | `result<_, header-error>` |
| 243 | `types.fields.append`  | `name: field-name, value: field-value` | `result<_, header-error>` |
| 255 | `types.fields.entries`  |  | `list<tuple<field-name,field-value>>` |
| 261 | `types.fields.clone`  |  | `fields` |
| 278 | `types.incoming-request.method`  |  | `method` |
| 282 | `types.incoming-request.path-with-query`  |  | `option<string>` |
| 286 | `types.incoming-request.scheme`  |  | `option<scheme>` |
| 290 | `types.incoming-request.authority`  |  | `option<string>` |
| 301 | `types.incoming-request.headers`  |  | `headers` |
| 306 | `types.incoming-request.consume`  |  | `result<incoming-body>` |
| 324 | `types.outgoing-request.constructor`  | `headers: headers` | `outgoing-request` |
| 335 | `types.outgoing-request.body`  |  | `result<outgoing-body>` |
| 339 | `types.outgoing-request.method`  |  | `method` |
| 343 | `types.outgoing-request.set-method`  | `method: method` | `result` |
| 348 | `types.outgoing-request.path-with-query`  |  | `option<string>` |
| 353 | `types.outgoing-request.set-path-with-query`  | `path-with-query: option<string>` | `result` |
| 358 | `types.outgoing-request.scheme`  |  | `option<scheme>` |
| 363 | `types.outgoing-request.set-scheme`  | `scheme: option<scheme>` | `result` |
| 369 | `types.outgoing-request.authority`  |  | `option<string>` |
| 375 | `types.outgoing-request.set-authority`  | `authority: option<string>` | `result` |
| 386 | `types.outgoing-request.headers`  |  | `headers` |
| 399 | `types.request-options.constructor`  |  | `request-options` |
| 403 | `types.request-options.connect-timeout`  |  | `option<duration>` |
| 408 | `types.request-options.set-connect-timeout`  | `duration: option<duration>` | `result` |
| 412 | `types.request-options.first-byte-timeout`  |  | `option<duration>` |
| 417 | `types.request-options.set-first-byte-timeout`  | `duration: option<duration>` | `result` |
| 422 | `types.request-options.between-bytes-timeout`  |  | `option<duration>` |
| 428 | `types.request-options.set-between-bytes-timeout`  | `duration: option<duration>` | `result` |
| 449 | `types.response-outparam.send-informational`  | `status: u16, headers: headers` | `result<_, error-code>` |
| 464 | `types.response-outparam.set` static | `param: response-outparam, response: result<outgoing-response, error-code>` | `Unit` |
| 480 | `types.incoming-response.status`  |  | `status-code` |
| 490 | `types.incoming-response.headers`  |  | `headers` |
| 495 | `types.incoming-response.consume`  |  | `result<incoming-body>` |
| 525 | `types.incoming-body.%stream`  |  | `result<input-stream>` |
| 530 | `types.incoming-body.finish` static | `this: incoming-body` | `future-trailers` |
| 545 | `types.future-trailers.subscribe`  |  | `pollable` |
| 567 | `types.future-trailers.get`  |  | `option<result<result<option<trailers>, error-code>>>` |
| 580 | `types.outgoing-response.constructor`  | `headers: headers` | `outgoing-response` |
| 584 | `types.outgoing-response.status-code`  |  | `status-code` |
| 589 | `types.outgoing-response.set-status-code`  | `status-code: status-code` | `result` |
| 600 | `types.outgoing-response.headers`  |  | `headers` |
| 608 | `types.outgoing-response.body`  |  | `result<outgoing-body>` |
| 640 | `types.outgoing-body.write`  |  | `result<output-stream>` |
| 652 | `types.outgoing-body.finish` static | `this: outgoing-body, trailers: option<trailers>` | `result<_, error-code>` |
| 669 | `types.future-incoming-response.subscribe`  |  | `pollable` |
| 686 | `types.future-incoming-response.get`  |  | `option<result<result<incoming-response, error-code>>>` |

### [io/error.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/error.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 32 | `error.error.to-debug-string`  |  | `string` |

### [io/poll.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/poll.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 15 | `poll.pollable.ready`  |  | `bool` |
| 23 | `poll.pollable.block`  |  | `Unit` |
| 46 | `poll.poll`  | `in: list<borrow<pollable>>` | `list<u32>` |

### [io/streams.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/io/wit/streams.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 68 | `streams.input-stream.read`  | `len: u64` | `result<list<u8>, stream-error>` |
| 76 | `streams.input-stream.blocking-read`  | `len: u64` | `result<list<u8>, stream-error>` |
| 86 | `streams.input-stream.skip`  | `len: u64` | `result<u64, stream-error>` |
| 94 | `streams.input-stream.blocking-skip`  | `len: u64` | `result<u64, stream-error>` |
| 106 | `streams.input-stream.subscribe`  |  | `pollable` |
| 134 | `streams.output-stream.check-write`  |  | `result<u64, stream-error>` |
| 150 | `streams.output-stream.write`  | `contents: list<u8>` | `result<_, stream-error>` |
| 165 | `streams.output-stream.blocking-write-and-flush`  | `contents: list<u8>` | `result<_, stream-error>` |
| 180 | `streams.output-stream.flush`  |  | `result<_, stream-error>` |
| 185 | `streams.output-stream.blocking-flush`  |  | `result<_, stream-error>` |
| 198 | `streams.output-stream.subscribe`  |  | `pollable` |
| 207 | `streams.output-stream.write-zeroes`  | `len: u64` | `result<_, stream-error>` |
| 219 | `streams.output-stream.blocking-write-zeroes-and-flush`  | `len: u64` | `result<_, stream-error>` |
| 238 | `streams.output-stream.splice`  | `src: borrow<input-stream>, len: u64` | `result<u64, stream-error>` |
| 251 | `streams.output-stream.blocking-splice`  | `src: borrow<input-stream>, len: u64` | `result<u64, stream-error>` |

### [random/insecure-seed.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/insecure-seed.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 26 | `insecure-seed.insecure-seed`  |  | `tuple<u64, u64>` |

### [random/insecure.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/insecure.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 17 | `insecure.get-insecure-random-bytes`  | `len: u64` | `list<u8>` |
| 24 | `insecure.get-insecure-random-u64`  |  | `u64` |

### [random/random.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/random/wit/random.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 21 | `random.get-random-bytes`  | `len: u64` | `list<u8>` |
| 28 | `random.get-random-u64`  |  | `u64` |

### [sockets/instance-network.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/instance-network.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 10 | `instance-network.instance-network`  |  | `network` |

### [sockets/ip-name-lookup.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/ip-name-lookup.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 29 | `ip-name-lookup.resolve-addresses`  | `network: borrow<network>, name: string` | `result<resolve-address-stream, error-code>` |
| 47 | `ip-name-lookup.resolve-address-stream.resolve-next-address`  |  | `result<option<ip-address>, error-code>` |
| 54 | `ip-name-lookup.resolve-address-stream.subscribe`  |  | `pollable` |

### [sockets/network.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/network.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 122 | `network.network-error-code`  | `err: borrow<error>` | `option<error-code>` |

### [sockets/tcp-create-socket.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/tcp-create-socket.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 29 | `tcp-create-socket.create-tcp-socket`  | `address-family: ip-address-family` | `result<tcp-socket, error-code>` |

### [sockets/tcp.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/tcp.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 86 | `tcp.tcp-socket.start-bind`  | `network: borrow<network>, local-address: ip-socket-address` | `result<_, error-code>` |
| 88 | `tcp.tcp-socket.finish-bind`  |  | `result<_, error-code>` |
| 133 | `tcp.tcp-socket.start-connect`  | `network: borrow<network>, remote-address: ip-socket-address` | `result<_, error-code>` |
| 135 | `tcp.tcp-socket.finish-connect`  |  | `result<tuple<input-stream, output-stream>, error-code>` |
| 163 | `tcp.tcp-socket.start-listen`  |  | `result<_, error-code>` |
| 165 | `tcp.tcp-socket.finish-listen`  |  | `result<_, error-code>` |
| 194 | `tcp.tcp-socket.accept`  |  | `result<tuple<tcp-socket, input-stream, output-stream>, error-code>` |
| 213 | `tcp.tcp-socket.local-address`  |  | `result<ip-socket-address, error-code>` |
| 226 | `tcp.tcp-socket.remote-address`  |  | `result<ip-socket-address, error-code>` |
| 232 | `tcp.tcp-socket.is-listening`  |  | `bool` |
| 238 | `tcp.tcp-socket.address-family`  |  | `ip-address-family` |
| 250 | `tcp.tcp-socket.set-listen-backlog-size`  | `value: u64` | `result<_, error-code>` |
| 262 | `tcp.tcp-socket.keep-alive-enabled`  |  | `result<bool, error-code>` |
| 264 | `tcp.tcp-socket.set-keep-alive-enabled`  | `value: bool` | `result<_, error-code>` |
| 277 | `tcp.tcp-socket.keep-alive-idle-time`  |  | `result<duration, error-code>` |
| 279 | `tcp.tcp-socket.set-keep-alive-idle-time`  | `value: duration` | `result<_, error-code>` |
| 292 | `tcp.tcp-socket.keep-alive-interval`  |  | `result<duration, error-code>` |
| 294 | `tcp.tcp-socket.set-keep-alive-interval`  | `value: duration` | `result<_, error-code>` |
| 307 | `tcp.tcp-socket.keep-alive-count`  |  | `result<u32, error-code>` |
| 309 | `tcp.tcp-socket.set-keep-alive-count`  | `value: u32` | `result<_, error-code>` |
| 318 | `tcp.tcp-socket.hop-limit`  |  | `result<u8, error-code>` |
| 320 | `tcp.tcp-socket.set-hop-limit`  | `value: u8` | `result<_, error-code>` |
| 333 | `tcp.tcp-socket.receive-buffer-size`  |  | `result<u64, error-code>` |
| 335 | `tcp.tcp-socket.set-receive-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 337 | `tcp.tcp-socket.send-buffer-size`  |  | `result<u64, error-code>` |
| 339 | `tcp.tcp-socket.set-send-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 359 | `tcp.tcp-socket.subscribe`  |  | `pollable` |
| 385 | `tcp.tcp-socket.shutdown`  | `shutdown-type: shutdown-type` | `result<_, error-code>` |

### [sockets/udp-create-socket.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/udp-create-socket.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 29 | `udp-create-socket.create-udp-socket`  | `address-family: ip-address-family` | `result<udp-socket, error-code>` |

### [sockets/udp.wit](https://github.com/WebAssembly/WASI/blob/v0.2.12/proposals/sockets/wit/udp.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 70 | `udp.udp-socket.start-bind`  | `network: borrow<network>, local-address: ip-socket-address` | `result<_, error-code>` |
| 72 | `udp.udp-socket.finish-bind`  |  | `result<_, error-code>` |
| 115 | `udp.udp-socket.%stream`  | `remote-address: option<ip-socket-address>` | `result<tuple<incoming-datagram-stream, outgoing-datagram-stream>, error-code>` |
| 134 | `udp.udp-socket.local-address`  |  | `result<ip-socket-address, error-code>` |
| 147 | `udp.udp-socket.remote-address`  |  | `result<ip-socket-address, error-code>` |
| 153 | `udp.udp-socket.address-family`  |  | `ip-address-family` |
| 162 | `udp.udp-socket.unicast-hop-limit`  |  | `result<u8, error-code>` |
| 164 | `udp.udp-socket.set-unicast-hop-limit`  | `value: u8` | `result<_, error-code>` |
| 177 | `udp.udp-socket.receive-buffer-size`  |  | `result<u64, error-code>` |
| 179 | `udp.udp-socket.set-receive-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 181 | `udp.udp-socket.send-buffer-size`  |  | `result<u64, error-code>` |
| 183 | `udp.udp-socket.set-send-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 190 | `udp.udp-socket.subscribe`  |  | `pollable` |
| 219 | `udp.incoming-datagram-stream.receive`  | `max-results: u64` | `result<list<incoming-datagram>, error-code>` |
| 226 | `udp.incoming-datagram-stream.subscribe`  |  | `pollable` |
| 242 | `udp.outgoing-datagram-stream.check-send`  |  | `result<u64, error-code>` |
| 279 | `udp.outgoing-datagram-stream.send`  | `datagrams: list<outgoing-datagram>` | `result<u64, error-code>` |
| 286 | `udp.outgoing-datagram-stream.subscribe`  |  | `pollable` |

## 0.3.3

### [cli/environment.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/environment.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 12 | `environment.get-environment`  |  | `list<tuple<string, string>>` |
| 16 | `environment.get-arguments`  |  | `list<string>` |
| 21 | `environment.get-initial-cwd`  |  | `option<string>` |

### [cli/exit.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/exit.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 5 | `exit.exit`  | `status: result` | `Unit` |
| 16 | `exit.exit-with-code`  | `status-code: u8` | `Unit` |

### [cli/run.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/run.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 5 | `run.run` async |  | `result` |

### [cli/stdio.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/stdio.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 32 | `stdin.read-via-stream`  |  | `tuple<stream<u8>, future<result<_, error-code>>>` |
| 48 | `stdout.write-via-stream`  | `data: stream<u8>` | `future<result<_, error-code>>` |
| 64 | `stderr.write-via-stream`  | `data: stream<u8>` | `future<result<_, error-code>>` |

### [cli/terminal.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/cli/wit/terminal.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 35 | `terminal-stdin.get-terminal-stdin`  |  | `option<terminal-input>` |
| 48 | `terminal-stdout.get-terminal-stdout`  |  | `option<terminal-output>` |
| 61 | `terminal-stderr.get-terminal-stderr`  |  | `option<terminal-output>` |

### [clocks/monotonic-clock.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/clocks/wit/monotonic-clock.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 30 | `monotonic-clock.now`  |  | `mark` |
| 35 | `monotonic-clock.get-resolution`  |  | `duration` |
| 39 | `monotonic-clock.wait-until` async | `when: mark` | `Unit` |
| 45 | `monotonic-clock.wait-for` async | `how-long: duration` | `Unit` |

### [clocks/system-clock.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/clocks/wit/system-clock.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 45 | `system-clock.now`  |  | `instant` |
| 50 | `system-clock.get-resolution`  |  | `duration` |

### [clocks/timezone.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/clocks/wit/timezone.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 19 | `timezone.iana-id`  |  | `option<string>` |
| 34 | `timezone.utc-offset`  | `when: instant` | `option<s64>` |
| 45 | `timezone.to-debug-string`  |  | `string` |

### [filesystem/preopens.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/filesystem/wit/preopens.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 10 | `preopens.get-directories`  |  | `list<tuple<descriptor, string>>` |

### [filesystem/types.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/filesystem/wit/types.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 329 | `types.descriptor.read-via-stream`  | `offset: filesize` | `tuple<stream<u8>, future<result<_, error-code>>>` |
| 347 | `types.descriptor.write-via-stream`  | `data: stream<u8>, offset: filesize` | `future<result<_, error-code>>` |
| 363 | `types.descriptor.append-via-stream`  | `data: stream<u8>` | `future<result<_, error-code>>` |
| 369 | `types.descriptor.advise` async | `offset: filesize, length: filesize, advice: advice` | `result<_, error-code>` |
| 385 | `types.descriptor.sync-data` async |  | `result<_, error-code>` |
| 394 | `types.descriptor.get-flags` async |  | `result<descriptor-flags, error-code>` |
| 407 | `types.descriptor.get-type` async |  | `result<descriptor-type, error-code>` |
| 414 | `types.descriptor.set-size` async | `size: filesize` | `result<_, error-code>` |
| 422 | `types.descriptor.set-times` async | `data-access-timestamp: new-timestamp, data-modification-timestamp: new-timestamp` | `result<_, error-code>` |
| 442 | `types.descriptor.read-directory`  |  | `tuple<stream<directory-entry>, future<result<_, error-code>>>` |
| 451 | `types.descriptor.sync` async |  | `result<_, error-code>` |
| 457 | `types.descriptor.create-directory-at` async | `path: string` | `result<_, error-code>` |
| 472 | `types.descriptor.stat` async |  | `result<descriptor-stat, error-code>` |
| 482 | `types.descriptor.stat-at` async | `path-flags: path-flags, path: string` | `result<descriptor-stat, error-code>` |
| 496 | `types.descriptor.set-times-at` async | `path-flags: path-flags, path: string, data-access-timestamp: new-timestamp, data-modification-timestamp: new-timestamp` | `result<_, error-code>` |
| 515 | `types.descriptor.link-at` async | `old-path-flags: path-flags, old-path: string, new-descriptor: borrow<descriptor>, new-path: string` | `result<_, error-code>` |
| 539 | `types.descriptor.open-at` async | `path-flags: path-flags, path: string, open-flags: open-flags, %flags: descriptor-flags` | `result<descriptor, error-code>` |
| 557 | `types.descriptor.readlink-at` async | `path: string` | `result<string, error-code>` |
| 568 | `types.descriptor.remove-directory-at` async | `path: string` | `result<_, error-code>` |
| 577 | `types.descriptor.rename-at` async | `old-path: string, new-descriptor: borrow<descriptor>, new-path: string` | `result<_, error-code>` |
| 593 | `types.descriptor.symlink-at` async | `old-path: string, new-path: string` | `result<_, error-code>` |
| 610 | `types.descriptor.unlink-file-at` async | `path: string` | `result<_, error-code>` |
| 622 | `types.descriptor.is-same-object` async | `other: borrow<descriptor>` | `bool` |
| 644 | `types.descriptor.metadata-hash` async |  | `result<metadata-hash-value, error-code>` |
| 651 | `types.descriptor.metadata-hash-at` async | `path-flags: path-flags, path: string` | `result<metadata-hash-value, error-code>` |

### [http/types.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/types.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 194 | `types.fields.constructor`  |  | `fields` |
| 212 | `types.fields.from-list` static | `entries: list<tuple<field-name,field-value>>` | `result<fields, header-error>` |
| 220 | `types.fields.get`  | `name: field-name` | `list<field-value>` |
| 224 | `types.fields.has`  | `name: field-name` | `bool` |
| 233 | `types.fields.set`  | `name: field-name, value: list<field-value>` | `result<_, header-error>` |
| 239 | `types.fields.delete`  | `name: field-name` | `result<_, header-error>` |
| 247 | `types.fields.get-and-delete`  | `name: field-name` | `result<list<field-value>, header-error>` |
| 256 | `types.fields.append`  | `name: field-name, value: field-value` | `result<_, header-error>` |
| 267 | `types.fields.copy-all`  |  | `list<tuple<field-name,field-value>>` |
| 272 | `types.fields.clone`  |  | `fields` |
| 308 | `types.request.new` static | `headers: headers, contents: option<stream<u8>>, trailers: future<result<option<trailers>, error-code>>, options: option<request-options>` | `tuple<request, future<result<_, error-code>>>` |
| 316 | `types.request.get-method`  |  | `method` |
| 319 | `types.request.set-method`  | `method: method` | `result` |
| 323 | `types.request.get-path-with-query`  |  | `option<string>` |
| 327 | `types.request.set-path-with-query`  | `path-with-query: option<string>` | `result` |
| 331 | `types.request.get-scheme`  |  | `option<scheme>` |
| 335 | `types.request.set-scheme`  | `scheme: option<scheme>` | `result` |
| 340 | `types.request.get-authority`  |  | `option<string>` |
| 345 | `types.request.set-authority`  | `authority: option<string>` | `result` |
| 355 | `types.request.get-options`  |  | `option<request-options>` |
| 361 | `types.request.get-headers`  |  | `headers` |
| 375 | `types.request.consume-body` static | `this: request, res: future<result<_, error-code>>` | `tuple<stream<u8>, future<result<option<trailers>, error-code>>>` |
| 387 | `types.request-options.constructor`  |  | `request-options` |
| 390 | `types.request-options.get-connect-timeout`  |  | `option<duration>` |
| 395 | `types.request-options.set-connect-timeout`  | `duration: option<duration>` | `result<_, request-options-error>` |
| 398 | `types.request-options.get-first-byte-timeout`  |  | `option<duration>` |
| 403 | `types.request-options.set-first-byte-timeout`  | `duration: option<duration>` | `result<_, request-options-error>` |
| 407 | `types.request-options.get-between-bytes-timeout`  |  | `option<duration>` |
| 412 | `types.request-options.set-between-bytes-timeout`  | `duration: option<duration>` | `result<_, request-options-error>` |
| 416 | `types.request-options.clone`  |  | `request-options` |
| 440 | `types.response.new` static | `headers: headers, contents: option<stream<u8>>, trailers: future<result<option<trailers>, error-code>>` | `tuple<response, future<result<_, error-code>>>` |
| 447 | `types.response.get-status-code`  |  | `status-code` |
| 451 | `types.response.set-status-code`  | `status-code: status-code` | `result` |
| 457 | `types.response.get-headers`  |  | `headers` |
| 471 | `types.response.consume-body` static | `this: response, res: future<result<_, error-code>>` | `tuple<stream<u8>, future<result<option<trailers>, error-code>>>` |

### [http/worlds.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/http/wit/worlds.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 125 | `filter-handler.handle-request` async | `req: request` | `result<filter-action, error-code>` |
| 130 | `filter-handler.handle-response` async | `resp: response` | `result<response, error-code>` |
| 146 | `handler.handle` async | `request: request` | `result<response, error-code>` |
| 167 | `client.send` async | `request: request` | `result<response, error-code>` |

### [random/insecure-seed.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/insecure-seed.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 26 | `insecure-seed.get-insecure-seed`  |  | `tuple<u64, u64>` |

### [random/insecure.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/insecure.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 24 | `insecure.get-insecure-random-bytes`  | `max-len: u64` | `list<u8>` |
| 31 | `insecure.get-insecure-random-u64`  |  | `u64` |

### [random/random.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/random/wit/random.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 29 | `random.get-random-bytes`  | `max-len: u64` | `list<u8>` |
| 36 | `random.get-random-u64`  |  | `u64` |

### [sockets/ip-name-lookup.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/sockets/wit/ip-name-lookup.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 60 | `ip-name-lookup.resolve-addresses` async | `name: string` | `result<list<ip-address>, error-code>` |

### [sockets/types.wit](https://github.com/WebAssembly/WASI/blob/v0.3.3/proposals/sockets/wit/types.wit)

| Line | Operation | Inputs | Output |
| --- | --- | --- | --- |
| 195 | `types.tcp-socket.create` static | `address-family: ip-address-family` | `result<tcp-socket, error-code>` |
| 231 | `types.tcp-socket.bind`  | `local-address: ip-socket-address` | `result<_, error-code>` |
| 268 | `types.tcp-socket.connect` async | `remote-address: ip-socket-address` | `result<_, error-code>` |
| 341 | `types.tcp-socket.listen`  |  | `result<stream<tcp-socket>, error-code>` |
| 366 | `types.tcp-socket.send`  | `data: stream<u8>` | `future<result<_, error-code>>` |
| 396 | `types.tcp-socket.receive`  |  | `tuple<stream<u8>, future<result<_, error-code>>>` |
| 416 | `types.tcp-socket.get-local-address`  |  | `result<ip-socket-address, error-code>` |
| 429 | `types.tcp-socket.get-remote-address`  |  | `result<ip-socket-address, error-code>` |
| 435 | `types.tcp-socket.get-is-listening`  |  | `bool` |
| 443 | `types.tcp-socket.get-address-family`  |  | `ip-address-family` |
| 457 | `types.tcp-socket.set-listen-backlog-size`  | `value: u64` | `result<_, error-code>` |
| 470 | `types.tcp-socket.get-keep-alive-enabled`  |  | `result<bool, error-code>` |
| 472 | `types.tcp-socket.set-keep-alive-enabled`  | `value: bool` | `result<_, error-code>` |
| 487 | `types.tcp-socket.get-keep-alive-idle-time`  |  | `result<duration, error-code>` |
| 489 | `types.tcp-socket.set-keep-alive-idle-time`  | `value: duration` | `result<_, error-code>` |
| 503 | `types.tcp-socket.get-keep-alive-interval`  |  | `result<duration, error-code>` |
| 505 | `types.tcp-socket.set-keep-alive-interval`  | `value: duration` | `result<_, error-code>` |
| 520 | `types.tcp-socket.get-keep-alive-count`  |  | `result<u32, error-code>` |
| 522 | `types.tcp-socket.set-keep-alive-count`  | `value: u32` | `result<_, error-code>` |
| 531 | `types.tcp-socket.get-hop-limit`  |  | `result<u8, error-code>` |
| 533 | `types.tcp-socket.set-hop-limit`  | `value: u8` | `result<_, error-code>` |
| 557 | `types.tcp-socket.get-receive-buffer-size`  |  | `result<u64, error-code>` |
| 559 | `types.tcp-socket.set-receive-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 561 | `types.tcp-socket.get-send-buffer-size`  |  | `result<u64, error-code>` |
| 563 | `types.tcp-socket.set-send-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 586 | `types.udp-socket.create` static | `address-family: ip-address-family` | `result<udp-socket, error-code>` |
| 608 | `types.udp-socket.bind`  | `local-address: ip-socket-address` | `result<_, error-code>` |
| 647 | `types.udp-socket.connect`  | `remote-address: ip-socket-address` | `result<_, error-code>` |
| 665 | `types.udp-socket.disconnect`  |  | `result<_, error-code>` |
| 710 | `types.udp-socket.send` async | `data: list<u8>, remote-address: option<ip-socket-address>` | `result<_, error-code>` |
| 736 | `types.udp-socket.receive` async |  | `result<tuple<list<u8>, ip-socket-address>, error-code>` |
| 756 | `types.udp-socket.get-local-address`  |  | `result<ip-socket-address, error-code>` |
| 769 | `types.udp-socket.get-remote-address`  |  | `result<ip-socket-address, error-code>` |
| 777 | `types.udp-socket.get-address-family`  |  | `ip-address-family` |
| 786 | `types.udp-socket.get-unicast-hop-limit`  |  | `result<u8, error-code>` |
| 788 | `types.udp-socket.set-unicast-hop-limit`  | `value: u8` | `result<_, error-code>` |
| 804 | `types.udp-socket.get-receive-buffer-size`  |  | `result<u64, error-code>` |
| 806 | `types.udp-socket.set-receive-buffer-size`  | `value: u64` | `result<_, error-code>` |
| 808 | `types.udp-socket.get-send-buffer-size`  |  | `result<u64, error-code>` |
| 810 | `types.udp-socket.set-send-buffer-size`  | `value: u64` | `result<_, error-code>` |

## Snapshot-01

Use the [WITX declarations](https://github.com/WebAssembly/WASI/blob/snapshot-01/phases/snapshot/witx/wasi_snapshot_preview1.witx)
and [type definitions](https://github.com/WebAssembly/WASI/blob/snapshot-01/phases/snapshot/witx/typenames.witx).
The output column lists named results in declaration order. The
nonreturning exit declaration has no result.

| Line | Operation | Inputs | Outputs |
| --- | --- | --- | --- |
| 17 | `args_get` | argv: (pointer (pointer u8)), argv_buf: (pointer u8) | error: errno |
| 23 | `args_sizes_get` |  | error: errno, argc: size, argv_buf_size: size |
| 33 | `environ_get` | environ: (pointer (pointer u8)), environ_buf: (pointer u8) | error: errno |
| 39 | `environ_sizes_get` |  | error: errno, environc: size, environ_buf_size: size |
| 51 | `clock_res_get` | id: clockid | error: errno, resolution: timestamp |
| 60 | `clock_time_get` | id: clockid, precision: timestamp | error: errno, time: timestamp |
| 72 | `fd_advise` | fd: fd, offset: filesize, len: filesize, advice: advice | error: errno |
| 85 | `fd_allocate` | fd: fd, offset: filesize, len: filesize | error: errno |
| 96 | `fd_close` | fd: fd | error: errno |
| 103 | `fd_datasync` | fd: fd | error: errno |
| 110 | `fd_fdstat_get` | fd: fd | error: errno, stat: fdstat |
| 119 | `fd_fdstat_set_flags` | fd: fd, flags: fdflags | error: errno |
| 128 | `fd_fdstat_set_rights` | fd: fd, fs_rights_base: rights, fs_rights_inheriting: rights | error: errno |
| 137 | `fd_filestat_get` | fd: fd | error: errno, buf: filestat |
| 146 | `fd_filestat_set_size` | fd: fd, size: filesize | error: errno |
| 155 | `fd_filestat_set_times` | fd: fd, atim: timestamp, mtim: timestamp, fst_flags: fstflags | error: errno |
| 168 | `fd_pread` | fd: fd, iovs: iovec_array, offset: filesize | error: errno, nread: size |
| 180 | `fd_prestat_get` | fd: fd | error: errno, buf: prestat |
| 188 | `fd_prestat_dir_name` | fd: fd, path: (pointer u8), path_len: size | error: errno |
| 198 | `fd_pwrite` | fd: fd, iovs: ciovec_array, offset: filesize | error: errno, nwritten: size |
| 211 | `fd_read` | fd: fd, iovs: iovec_array | error: errno, nread: size |
| 230 | `fd_readdir` | fd: fd, buf: (pointer u8), buf_len: size, cookie: dircookie | error: errno, bufused: size |
| 252 | `fd_renumber` | fd: fd, to: fd | error: errno |
| 261 | `fd_seek` | fd: fd, offset: filedelta, whence: whence | error: errno, newoffset: filesize |
| 274 | `fd_sync` | fd: fd | error: errno |
| 281 | `fd_tell` | fd: fd | error: errno, offset: filesize |
| 290 | `fd_write` | fd: fd, iovs: ciovec_array | error: errno, nwritten: size |
| 301 | `path_create_directory` | fd: fd, path: string | error: errno |
| 310 | `path_filestat_get` | fd: fd, flags: lookupflags, path: string | error: errno, buf: filestat |
| 323 | `path_filestat_set_times` | fd: fd, flags: lookupflags, path: string, atim: timestamp, mtim: timestamp, fst_flags: fstflags | error: errno |
| 340 | `path_link` | old_fd: fd, old_flags: lookupflags, old_path: string, new_fd: fd, new_path: string | error: errno |
| 362 | `path_open` | fd: fd, dirflags: lookupflags, path: string, oflags: oflags, fs_rights_base: rights, fs_rights_inheriting: rights, fdflags: fdflags | error: errno, opened_fd: fd |
| 389 | `path_readlink` | fd: fd, path: string, buf: (pointer u8), buf_len: size | error: errno, bufused: size |
| 404 | `path_remove_directory` | fd: fd, path: string | error: errno |
| 413 | `path_rename` | fd: fd, old_path: string, new_fd: fd, new_path: string | error: errno |
| 426 | `path_symlink` | old_path: string, fd: fd, new_path: string | error: errno |
| 439 | `path_unlink_file` | fd: fd, path: string | error: errno |
| 447 | `poll_oneoff` | in: (const_pointer subscription), out: (pointer event), nsubscriptions: size | error: errno, nevents: size |
| 462 | `proc_exit` | rval: exitcode |  |
| 469 | `proc_raise` | sig: signal | error: errno |
| 477 | `sched_yield` |  | error: errno |
| 487 | `random_get` | buf: (pointer u8), buf_len: size | error: errno |
| 497 | `sock_recv` | fd: fd, ri_data: iovec_array, ri_flags: riflags | error: errno, ro_datalen: size, ro_flags: roflags |
| 513 | `sock_send` | fd: fd, si_data: ciovec_array, si_flags: siflags | error: errno, so_datalen: size |
| 526 | `sock_shutdown` | fd: fd, how: sdflags | error: errno |
