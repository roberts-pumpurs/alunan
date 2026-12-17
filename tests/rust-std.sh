#!/bin/sh
# Run from the repository root with the pinned Rust targets, Zig and Docker.
set -eu
alu=${1:-target/debug/alunan}
case "$alu" in /*) ;; *) alu="$PWD/$alu" ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd examples/rust-std
"$alu" run --locked
for cpu in aarch64 x86_64; do
    case "$cpu" in
        aarch64) arch=arm64 ;;
        x86_64) arch=amd64 ;;
    esac
    "$alu" build --target "$cpu-unknown-linux-gnu" --locked -o "$work/$cpu"
    docker run --rm --platform "linux/$arch" --network none \
        -v "$work:/checks:ro" python:3.12-slim "/checks/$cpu"
done
