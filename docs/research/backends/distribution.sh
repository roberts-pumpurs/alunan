#!/bin/sh
# Probe building and running on arm64 macOS. Pass an absolute path to Zig 0.16.0.
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
policy="$work/without-tools.sb"
cat > "$policy" <<'POLICY'
(version 1)
(allow default)
(deny network*)
(deny file-read*
    (subpath "/Library/Developer/CommandLineTools")
    (subpath "/Applications/Xcode.app")
    (literal "/usr/bin/xcrun"))
(deny process-exec
    (subpath "/Library/Developer/CommandLineTools")
    (subpath "/Applications/Xcode.app")
    (literal "/usr/bin/xcrun")
    (literal "/usr/bin/clang")
    (literal "/usr/bin/ld"))
POLICY

isolated() {
    sandbox-exec -f "$policy" /usr/bin/env -i HOME="$work" PATH="$work" \
        TMPDIR="$work" ZIG_GLOBAL_CACHE_DIR="$work/global" \
        ZIG_LOCAL_CACHE_DIR="$work/local" "$@"
}

zig=${1:?pass an absolute path to zig}
set -- -std=c11 -O2 -DTEST_REPORT matcher.c report.c
xcrun --sdk macosx clang "$@" -o "$work/apple"
isolated "$work/apple"
if isolated "$(xcrun --find clang)" --version >/dev/null 2>&1 ||
   isolated /bin/cat "$(xcrun --show-sdk-path)/usr/include/stdint.h" >/dev/null 2>&1; then
    echo "The profile did not isolate the selected developer tools." >&2
    exit 1
fi

isolated "$zig" cc -target aarch64-macos "$@" -o "$work/bundled"
isolated "$work/bundled"
otool -L "$work/apple" "$work/bundled"
