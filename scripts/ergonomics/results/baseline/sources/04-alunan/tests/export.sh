#!/bin/sh
# After alunan build --locked, run sh tests/export.sh <path-to-binary>.
set -eu
exe=$1
tmp=$(mktemp -d)
trap 'rm -f "$tmp/out" "$tmp/expected"; rmdir "$tmp"' EXIT

"$exe" < examples/issues.json > "$tmp/out"
cmp examples/issues.csv "$tmp/out"

printf '[]' | "$exe" > "$tmp/out"
printf 'id,title\n' > "$tmp/expected"
cmp "$tmp/expected" "$tmp/out"

# Exercise both field orders, the ID limits, and decoding before CSV quoting.
"$exe" > "$tmp/out" <<'JSON'
[
  {"id": 0, "title": ""},
  {"title": "\u0022a\u0022,\\b\r\nc\t\u0000\u007f", "owner": "jay", "\u0069d": 65535}
]
JSON
printf 'id,title\n0,""\n65535,"""a"",\\b\r\nc\t\000\177"\n' > "$tmp/expected"
cmp "$tmp/expected" "$tmp/out"

# A bad second object must suppress the header and the valid first row.
for issue in '{"id":1}' '{"title":"x"}' \
             '{"id":-1,"title":"x"}' '{"id":65536,"title":"x"}' \
             '{"id":1.5,"title":"x"}' '{"id":"1","title":"x"}' \
             '{"id":1,"title":null}' '{"id":1,"title":"\u0080"}' \
             '{"id":1,"title":"é"}'; do
    status=0
    printf '[{"id":7,"title":"ok"},%s]' "$issue" | "$exe" > "$tmp/out" || status=$?
    if [ "$status" -ne 2 ] || [ -s "$tmp/out" ]; then
        echo "Expected exit 2 and empty stdout for $issue" >&2
        exit 1
    fi
done
