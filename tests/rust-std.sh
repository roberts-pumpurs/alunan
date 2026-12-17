#!/bin/sh
# Run from the repository root with the pinned Rust targets, Zig and Docker.
set -eu
alu=${1:-target/debug/alunan}
case "$alu" in /*) ;; *) alu="$PWD/$alu" ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Fetch the locked crate once. Rebuild without any generated workspace.
(cd examples/rust-json && "$alu" check --locked)
mkdir "$work/rust-json"
cp -R examples/rust-json/alunan.toml examples/rust-json/alunan.lock \
    examples/rust-json/src examples/rust-json/logs "$work/rust-json"
export CARGO_NET_OFFLINE=true
for example in examples/rust-std "$work/rust-json"; do
    (cd "$example" && "$alu" run --locked)
    for cpu in aarch64 x86_64; do
        case "$cpu" in
            aarch64) arch=arm64 ;;
            x86_64) arch=amd64 ;;
        esac
        (cd "$example" && "$alu" build --target "$cpu-unknown-linux-gnu" --locked -o "$work/$cpu")
        docker run --rm --platform "linux/$arch" --network none \
            -v "$work:/checks:ro" python:3.12-slim "/checks/$cpu"
    done
done
cmp examples/rust-json/alunan.lock "$work/rust-json/alunan.lock"
