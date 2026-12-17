#!/bin/sh
set -eu
unset ALUNAN_THREADS ONE_CPU CANCEL FAIL_SECOND FAIL_THIRD FAIL_JOIN FAIL_TABLE
trace=$(mktemp)
trap 'rm -f "$trace"' EXIT
program=$1
check() {
    code=0
    output=$(printf %s "$1" | "$program" 2>"$trace") || code=$?
    test "$code" = "$2"
    test "$output" = "$3"
    test "$(cat "$trace")" = "$4"
}
check 12345 2 "" ""
ALUNAN_THREADS=one check 12345 2 "" ""
export ALUNAN_THREADS=all
original='a|bb|ccc|'
check 1 2 "$original" apr
check 1234567890 2 "$original" apr
ONE_CPU=1 check 12345 2 "$original" apr
check 12345 17 'A|BB|CCC|' at+++wwwjjjdpr
CANCEL=1 check 12345 9 'A|BB|CCC|' at+++wwwjjjdpr
FAIL_TABLE=1 check 12345 2 "$original" axpr
FAIL_THIRD=1 check 12345 2 "$original" at++jjdpr
FAIL_JOIN=1 check 12345 86 "" at+++wwwjjf
