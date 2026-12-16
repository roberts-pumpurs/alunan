#!/bin/sh
# Run from the repository root with Zig and Docker on PATH.
set -eu
alu=${1:-target/debug/alunan}
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
for cpu in aarch64 x86_64; do
    case "$cpu" in
        aarch64) arch=arm64 ;;
        x86_64) arch=amd64 ;;
    esac
    target=$cpu-unknown-linux-gnu
    compile() {
        zig cc -target "$cpu-linux-gnu.2.28" -std=c11 -O2 "$@"
    }
    "$alu" dump-c --target "$target" tests/library/streams.alu > "$dir/streams.c"
    compile -I "$dir" tests/library/linux-transfers.c -o "$dir/transfers"
    "$alu" build --target "$target" tests/library/streams.alu -o "$dir/streams"
    "$alu" build --target "$target" tests/library/nested-streams.alu -o "$dir/nested"
    cp tests/library/nested-streams.py "$dir/"
    for fixture in io-errors provider-errors; do
        "$alu" dump-c --target "$target" "tests/library/$fixture.alu" > "$dir/$fixture.c"
        compile -include "$PWD/tests/library/$fixture.c" "$dir/$fixture.c" -o "$dir/$fixture"
    done
    docker run --rm --platform "linux/$arch" --network none \
        -v "$dir:/checks:ro" python:3.12-slim sh -ec '
            cd /checks
            ./transfers
            ./transfers oversized
            ./io-errors
            ./provider-errors
            python nested-streams.py ./nested
            result=$(printf "round trip" | ./streams)
            test "$result" = "round trip"
        '
    echo "$target passed"
done
