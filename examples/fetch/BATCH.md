# Fetch several documents over one HTTP/1.1 connection

Run both terminals in `examples/fetch`. In the first, serve two text
files with a version of Python that supports `--protocol`.

```sh
mkdir -p target/batch-site
printf 'first\n' > target/batch-site/a.txt
printf 'second\n' > target/batch-site/b.txt
python3 -m http.server 8080 --bind 127.0.0.1 --protocol HTTP/1.1 --directory target/batch-site
```

In the second terminal, set `A` to the absolute path of the Alunan
compiler. Grant the exact DNS name and port for lookup. Grant the
numeric address and port separately for the connection.

```sh
"$A" build --locked --bin batch -o target/batch
(
    export ALUNAN_RESOLVE=localhost:8080
    export ALUNAN_CONNECT=127.0.0.1:8080
    target/batch GET "$ALUNAN_RESOLVE" /a.txt /b.txt
    target/batch HEAD "$ALUNAN_RESOLVE" /a.txt /b.txt
)
```

GET prints `first` and `second` on separate lines. The files supply
the newlines. The command adds no separators. HEAD writes nothing.
Both commands accept 200 and 204. A 204 contributes no bytes.

## Choose the paths

Pass one method, one `HOST:PORT` and two to eight paths. Each path
can contain up to 1,024 bytes including its query. The [fetch rules
for names and paths](README.md#choose-the-destination) apply to every
request. An invalid last path prevents the entire batch from connecting.
Use plain HTTP only. The batch command rejects redirects.

## Check the exit status

The client sends all requests before reading the first reply.
If the server asks to close before the last reply, the batch fails.
Later requests may already have reached the server. The client never
retries them. Only the last body can end at connection close.
For that body, an orderly close cannot reveal a missing suffix.

Each request has a five-second write deadline. One five-second read
deadline covers all replies, including interim heads and trailers.
A slow stdout reader can delay socket reads past that deadline.
Use SIGINT or SIGTERM to cancel a pending read or write.

Use the output only if the command exits with status zero. A timeout,
cancellation or malformed reply can leave complete earlier documents
and part of the current document on stdout.

## Verify connection reuse

```sh
"$A" check --locked --bin batch
python3 -B verify_batch.py "$A"
```

The [loopback peer](verify_batch.py) waits for every request on the
same socket before it sends any reply. See [ADR 0505](../../docs/adr/0505-batch.md)
for how the client separates replies that arrive in one read.
