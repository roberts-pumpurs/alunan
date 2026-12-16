#!/bin/sh
# The fault fixture records successful starts, joins and release on stderr.
set -eu
export ALUNAN_THREADS=all
unset PARTIAL_START FAIL_TABLE
trace=$(mktemp)
trap 'rm -f "$trace"' EXIT

code=0
workers=$("$1" 2>"$trace") || code=$?
test "$code" = 17
test "$workers" = 01 || test "$workers" = 10
test "$(cat "$trace")" = ++--r

code=0
workers=$(PARTIAL_START=1 "$1" 2>"$trace") || code=$?
test "$code" = 2
test -z "$workers"
test "$(cat "$trace")" = ++--r

code=0
workers=$(FAIL_TABLE=1 "$1" 2>"$trace") || code=$?
test "$code" = 2
test -z "$workers"
test ! -s "$trace"
