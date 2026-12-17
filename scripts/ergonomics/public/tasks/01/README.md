# Search a tree

Find a word in the regular text files under the current directory. Take
the word as the only argument, 1 to 16 lowercase ASCII letters. Search
recursively, but skip every directory named `skip`. Names and text
are ASCII. The files contain at most 16 KiB of text in total.

Match literal, case-sensitive substrings. For each matching line, write
`path:line:text` to stdout once, even if the word occurs twice. Use a
relative path with slash separators and no leading `./`. Count lines
from 1. End each result with LF even if the file lacks a final LF.

Sort by path bytes, then by numeric line number. Exit 0 for matches or
1 for no matches. If any included file is unreadable, exit 2 with empty
stdout, even if you found matches.

Run with `rain` in `examples/tree`. Stdout should match `examples/results.txt`.
