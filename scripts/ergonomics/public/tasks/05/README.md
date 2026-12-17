# Schedule jobs

Run two independent jobs before starting a third. The only argument is
the job server's TCP address, `127.0.0.1:port`.

Open a separate connection for each job. Send the job name followed by
LF. The server replies with `ok` or `fail` followed by LF and closes that
connection.

Send both `a` and `b` before waiting for either reply. The server may
wait for both requests. Start `c` only after both replies say `ok`.
If all three succeed, write `ok` and LF to stdout and exit 0. If any job
fails, exit 2 with empty stdout.

See `examples/session.txt`. Each socket has its own number.
