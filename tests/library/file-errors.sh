#!/bin/sh
set -eu
caller=$1
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
export ALUNAN_DIR_APPEND_Logs=managed:$dir
unset FAIL_SYNC FAIL_WRITE LOSE_APPEND CLEAN_CLOSE PREOPENED_LOG
mkdir "$dir/app"
log=$dir/app/today.log
code=0
CLEAN_CLOSE=1 "$caller" app/today.log 3>>"$log" || code=$?
case $code in
    0) printf 'record\n' | cmp - "$log" ;;
    16) test ! -s "$log"
        echo "openat2 unsupported, supplying fd 3 for sync tests"
        export PREOPENED_LOG=1 ;;
    *) echo "unexpected lookup result $code" >&2; exit 1 ;;
esac
if test "$#" -eq 3; then
    : > "$log"
    if test -n "${PREOPENED_LOG:-}"; then
        TEST_CLOSED_STREAMS=01 CLEAN_CLOSE=1 "$3" 3>>"$log"
    else
        "$2" <&- >&-
    fi
    printf log | cmp - "$log"
    echo "The log received its append and no stdout bytes"
fi
check() {
    printf old > "$log"
    code=0
    "$caller" app/today.log 3>>"$log" || code=$?
    if test "$code" != "$1"; then
        echo "sync=${FAIL_SYNC:-ok} expected $1, got $code" >&2
        exit 1
    fi
    printf '%b' "old$2" | cmp - "$log"
}
check 20 'record\n'
FAIL_WRITE=1 check 24 ''
LOSE_APPEND=1 check 15 ''
FAIL_SYNC=ENOSPC check 25 'record\n'
FAIL_SYNC=EDQUOT check 26 'record\n'
FAIL_SYNC=EACCES check 27 'record\n'
FAIL_SYNC=EPERM check 27 'record\n'
FAIL_SYNC=EINTR check 28 'record\n'
FAIL_SYNC=ENOTSUP check 29 'record\n'
FAIL_SYNC=EOPNOTSUPP check 29 'record\n'
FAIL_SYNC=EINVAL check 29 'record\n'
FAIL_SYNC=ENOSYS check 29 'record\n'
FAIL_SYNC=EBADF check 30 'record\n'
FAIL_SYNC=EIO check 31 'record\n'
CLEAN_CLOSE=1 FAIL_SYNC=ENOSPC check 32 'record\n'
