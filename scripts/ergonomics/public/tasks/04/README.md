# Export issue titles

Convert a JSON array on stdin to CSV on stdout. Each object needs an
integer `id` between 0 and 65535 and an ASCII string `title`. Fields can
appear in any order. Ignore extra string fields. The input contains at
most 64 objects and 16 KiB in total.

Start with `id,title` and keep the input order. Write each ID in decimal,
then a comma and the title in double quotes. Double each quote inside
the title. Preserve decoded backslashes and embedded line breaks. End
the header and each row with LF.

Exit 0 on success. If any object lacks a required field or has an invalid
ID or title, exit 2 without writing anything to stdout, even the header.

See `examples/issues.json` and `examples/issues.csv`.
