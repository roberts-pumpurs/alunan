#!/bin/sh
# Run from the project root with the executable printed by alunan build --locked.
set -eu
solution=${1:?pass the path to the solution executable}
actual=$(mktemp)
trap 'rm -f "$actual"' EXIT

"$solution" <examples/log.txt >"$actual"
diff -u examples/store.txt "$actual"

# The same commit only takes effect once its LF arrives.
printf 'put a one\ncommit\ndel a\nput b two\ncommit' | "$solution" >"$actual"
printf 'a one\n' | diff -u - "$actual"
printf 'put a one\ncommit\ndel a\nput b two\ncommit\n' | "$solution" >"$actual"
printf 'b two\n' | diff -u - "$actual"

# The last operation on each key wins, including keys that share a prefix.
"$solution" >"$actual" <<'LOG'
put aaa third
put aa second
put a old
del aa
del a
put a first
put commit fourth
commit
LOG
printf 'a first\naaa third\ncommit fourth\n' | diff -u - "$actual"

printf 'put a one\nput b two\n' | "$solution" >"$actual"
test ! -s "$actual"
