#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
mkdir -p target
work=$(mktemp -d "$PWD/target/build-phases.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
git archive --output="$work/source.tar" HEAD
tar -xf "$work/source.tar" -C "$work"
cd "$work"
export TMPDIR="$work"
GIT_CEILING_DIRECTORIES="$(dirname "$PWD")" git apply scripts/build-phases/probes.patch
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$work/target}"
cargo build --locked --offline --release --jobs 1 --bin alunan
python3 -B scripts/build-phases/measure.py "$CARGO_TARGET_DIR/release/alunan"
