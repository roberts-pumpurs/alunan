# Repair a resource leak

Our worker sometimes exits with a lease still held. Fix the leak and
preserve the successful exchange with the lease broker.

Request lease A by writing `A` to stdout. Flush before reading one byte
from stdin. The broker replies `+` to grant the lease or `-` to deny it.
If you get A, request B the same way with `B`.

With both leases, write `!` to signal work, release B with `b`, release
A with `a`, and exit 0. On denial, skip the work, release every held
lease exactly once in reverse order, and exit 2. Send no other bytes,
including line breaks.

See `examples/session.txt` for a successful exchange.
