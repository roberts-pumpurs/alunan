#!/bin/sh
set -eu
mkdir -p target
work=$(mktemp -d "$PWD/target/tree-provider.XXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work"
${CC:-cc} -std=gnu11 -O2 -Wall -Werror -Wno-unused-function -Wno-unused-variable \
    tests/library/tree-provider-files.c -o "$work/files"
cd "$work"
mkdir -p root/a/b root/a/.hidden
printf x > root/a/b/leaf
printf x > root/a/.hidden/leaf
printf x > root/a/b/.leaf
touch root/a/log
ln -s b root/a/link
ln -s leaf root/a/b/alias
ALUNAN_DIR_READ="managed:$PWD/root" ./files
