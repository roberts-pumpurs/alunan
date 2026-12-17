#!/bin/sh
set -eu
unset ALUNAN_THREADS CANCEL FAIL_START FAIL_JOIN
trace=$(mktemp)
trap 'rm -f "$trace"' EXIT
check() {
    code=0
    output=$("$1" 2>"$trace") || code=$?
    test "$code" = "$2"
    test "$output" = "$3"
    test "$(cat "$trace")" = "$4"
}
check "$1" 2 "" ""
export ALUNAN_THREADS=one
check "$1" 17 wentwend awjpr
CANCEL=1 check "$1" 9 wentwent awjpr
FAIL_START=1 check "$1" 2 sent apr
FAIL_JOIN=1 check "$1" 86 went awf
ALUNAN_THREADS=all check "$1" 17 wentwend awjpr
