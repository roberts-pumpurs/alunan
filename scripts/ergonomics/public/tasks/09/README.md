# Edit an issue

The file `issue` in the current directory holds one line, `VERSION TITLE`.
Read one edit from stdin, either `allow EXPECTED_VERSION NEW_TITLE` or
`deny EXPECTED_VERSION NEW_TITLE`. Use single spaces and end both lines
with LF. Input versions are decimal integers from 1 to 999. Titles have
1 to 16 lowercase ASCII letters.

Reject a denied edit with exit 3. For an allowed edit, exit 2 if the
expected version differs from the saved version. In both cases, leave
the file unchanged and write nothing to stdout.

Otherwise, replace the file with the next version and the new title in
the same format. After saving, write the saved line to stdout once and
exit 0.

Start with `examples/issue` and read `examples/edit.txt`. Both the saved
file and stdout should match `examples/saved.txt`.
