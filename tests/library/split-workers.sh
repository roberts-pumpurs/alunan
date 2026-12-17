#!/bin/sh
set -eu
unset ALUNAN_THREADS ONE_CPU CANCEL FAIL_SECOND FAIL_THIRD FAIL_JOIN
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
ALUNAN_THREADS=one check "$1" 2 "" ""
export ALUNAN_THREADS=all
check "$1" 17 LLRRR a++wwjjpr
CANCEL=1 check "$1" 9 LLRRR a++wwjjpr
ONE_CPU=1 check "$1" 2 abcde apr
FAIL_SECOND=1 check "$1" 2 abcde a+jpr
FAIL_JOIN=1 check "$1" 86 "" a++wwjf
