# Decode a stream

Read binary records from stdin. Each starts with a two-byte unsigned
big-endian length, followed by that many bytes. Lengths range from 0 to
1024. The stream contains at most 64 records and 16 KiB in total.
The sender can split the length or payload across writes.

As soon as a record is complete, write its payload unchanged to stdout
and append one LF. Flush before waiting for more input. The sender may
wait for that output before sending the next record.

Exit 0 if EOF falls between records or the stream is empty. If EOF
cuts a length or payload short, exit 2. Keep the output for complete
records and omit the partial one.

Decode `examples/records.bin` to get `examples/output.bin`.
