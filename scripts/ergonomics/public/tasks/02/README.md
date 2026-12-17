# Total bytes by key

Read usage records from stdin and report the total bytes for each key.
Each line contains a key, one space, an unsigned decimal count, and LF.
Keys have 1 to 16 lowercase ASCII letters. Counts range from 0 to 65535.
A key can recur anywhere in the input. Expect at most 64 records.

Write one line per key to stdout in ascending byte order of the keys.
Use the same format, with the full total in decimal. Include zero totals.
Exit 0 even for empty input, which produces no output.

See `examples/usage.txt` and `examples/totals.txt`.
