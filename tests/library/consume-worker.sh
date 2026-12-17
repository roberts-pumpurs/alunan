#!/bin/sh
set -eu
unset ALUNAN_THREADS CANCEL FAIL_START
trace=$(mktemp)
trap 'rm -f "$trace"' EXIT
code=0
output=$("$1" 2>"$trace") || code=$?
test "$code" = 2
test -z "$output"
test ! -s "$trace"

check() {
    code=0
    output=$("$1" 2>"$trace") || code=$?
    test "$code" = "$2"
    test "$output" = "$3"
    test "$(cat "$trace")" = "$4"
}
export ALUNAN_THREADS=one
check "$1" 17 sent awjr
CANCEL=1 check "$1" 9 sent awjr
FAIL_START=1 check "$1" 2 "" ar
ALUNAN_THREADS=all check "$1" 17 sent awjr
