#!/bin/sh
# Run on arm64 macOS with Xcode command line tools, Zig, uv and Docker.
set -eu
cd "$(dirname "$0")"
alu=../../target/debug/alunan
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export PYTHONOPTIMIZE=0

cargo build --locked
echo "macOS, native"
"$alu" build --locked
uv run verify.py
(cd ../websocket-relay && "$alu" build --locked)
(cd ../websocket-relay && "$alu" dump-c --locked) >"$work/relay.c"
xcrun clang -std=c11 -O2 -include ../websocket-relay/partial.c "$work/relay.c" -o "$work/partial"
uv run ../websocket-relay/verify.py ../websocket-relay/target/aarch64-apple-darwin/relay/relay \
    target/aarch64-apple-darwin/websocket "$work/partial"

echo "macOS, AddressSanitizer and UndefinedBehaviorSanitizer"
sanitize() {
    xcrun clang -std=c11 -O1 -g -fsanitize=address,undefined \
        -fno-sanitize-recover=all "$@"
}
for name in server client named; do
    "$alu" dump-c --locked --bin "$name" >"$work/$name.c"
    sanitize "$work/$name.c" -o "$work/$name"
done
sanitize -include shutdown.c "$work/server.c" -o "$work/stop"
sanitize -include client-close.c "$work/client.c" -o "$work/close"
uv run verify.py "$work" "$work/stop" "$work/close"
sanitize "$work/relay.c" -o "$work/relay"
sanitize -include ../websocket-relay/partial.c "$work/relay.c" -o "$work/partial"
uv run ../websocket-relay/verify.py "$work/relay" "$work" "$work/partial"

image=python:3.12-slim
verify_linux() {
    docker run --rm --platform "linux/$arch" --network none "$@" \
        -v "$PWD/verify.py:/verify.py:ro" -v "$out:/fixtures:ro" \
        -v "$PWD/target/$target/websocket:/programs:ro" \
        -e PYTHONPATH=/fixtures/deps "$image" python -u /verify.py \
        /programs /fixtures/stop /fixtures/close
}
for cpu in x86_64 aarch64; do
    case "$cpu" in
        x86_64) arch=amd64 ;;
        aarch64) arch=arm64 ;;
    esac
    target=$cpu-unknown-linux-gnu
    echo "Linux $arch, all available CPUs"
    "$alu" build --locked --target "$target"
    out=$work/$cpu
    mkdir "$out"
    uv pip install --target "$out/deps" --python-platform "$cpu-manylinux_2_28" \
        --python-version 3.12 --only-binary :all: -r verify.py
    for name in server client; do
        case "$name" in
            server) header=shutdown.c; binary=stop ;;
            client) header=client-close.c; binary=close ;;
        esac
        "$alu" dump-c --locked --bin "$name" --target "$target" >"$out/$name.c"
        zig cc -target "$cpu-linux-gnu.2.28" -std=c11 -O2 -include "$PWD/$header" \
            "$out/$name.c" -o "$out/$binary"
    done
    verify_linux
    (cd ../websocket-relay && "$alu" build --locked --target "$target" -o "$out/relay")
    (cd ../websocket-relay && "$alu" dump-c --locked --target "$target") >"$out/relay.c"
    zig cc -target "$cpu-linux-gnu.2.28" -std=c11 -O2 -include "$PWD/../websocket-relay/partial.c" \
        "$out/relay.c" -o "$out/partial"
    docker run --rm --platform "linux/$arch" --network none \
        -v "$PWD/../websocket-relay/verify.py:/verify.py:ro" -v "$out:/fixtures:ro" \
        -v "$PWD/target/$target/websocket:/programs:ro" \
        -e PYTHONPATH=/fixtures/deps "$image" python -u /verify.py /fixtures/relay /programs /fixtures/partial
    if [ "$arch" = arm64 ]; then
        # Select real CPU IDs. Prefer a sparse pair when the VM has three.
        pair=$(docker run --rm --platform linux/arm64 --network none "$image" python -c '
import os
cpus = sorted(os.sched_getaffinity(0))
if len(cpus) < 2:
    raise SystemExit("The two-worker check requires at least two Docker CPUs")
print(cpus[0], cpus[min(2, len(cpus) - 1)], sep=",")')
        for mask in "${pair%,*}" "$pair"; do
            echo "Linux arm64, CPU mask $mask"
            verify_linux --cpuset-cpus="$mask"
        done
    fi
done
