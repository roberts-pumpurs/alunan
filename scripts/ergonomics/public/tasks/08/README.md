# Broadcast an update

Listen for two TCP clients at the only address argument,
`127.0.0.1:port`. As soon as you accept each client, send that client
one `+` byte. The second client may wait for the first greeting before
connecting.

Once both clients connect, read stdin through EOF. Send both clients
the same bytes in order, with no framing. The update can contain any
bytes and can be as large as 16 MiB.

Either client may pause after its greeting until the other receives the
whole update. Let the active client finish even while the other waits.
Close both connections after delivery and exit 0 with empty stdout.

See `examples/session.txt` for a small update.
