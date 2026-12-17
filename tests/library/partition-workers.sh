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
check 123 2 "" ""
ALUNAN_THREADS=one check 1 2 "" ""
export ALUNAN_THREADS=all
check "" 2 abcde apr
check 1234567 2 abcde apr
ONE_CPU=1 check 123 2 abcde apr
ONE_CPU=1 check 1 17 AAAAA at+wjdpr
check 123 17 AABBC at+++wwwjjjdpr
check 123456 17 ABCDE at++++++wwwwwwjjjjjjdpr
CANCEL=1 check 123 9 AABBC at+++wwwjjjdpr
FAIL_TABLE=1 check 123 2 abcde axpr
FAIL_THIRD=1 check 123 2 abcde at++jjdpr
FAIL_JOIN=1 check 123 86 "" at+++wwwjjf
