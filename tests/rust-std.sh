#!/bin/sh
# Run from the repository root with the pinned Rust targets, Zig and Docker.
set -eu
alu=${1:-target/debug/alunan}
case "$alu" in /*) ;; *) alu="$PWD/$alu" ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Fetch the locked crates once. Rebuild without any generated workspace.
(cd examples/rust-json && "$alu" check --locked)
(cd examples/rust-regex && "$alu" check --locked)
(cd examples/rust-pattern && "$alu" build --locked -o "$work/pattern")
"$work/pattern" '^[0-9]+$' none 42
status=0
"$work/pattern" '^[0-9]+$' none abc || status=$?
test "$status" -eq 1
status=0
"$work/pattern" '(' none || status=$?
test "$status" -eq 2
copy_example() {
    mkdir "$work/$1"
    cp -R "examples/$1/alunan.toml" "examples/$1/alunan.lock" \
        "examples/$1/src" "examples/$1/$2" "$work/$1"
}
copy_example rust-json logs
copy_example rust-json-keys keys
copy_example rust-hashmap counts
copy_example rust-regex alerts
copy_example rust-pattern matcher
export CARGO_NET_OFFLINE=true
for example in examples/rust-std "$work/rust-json" "$work/rust-json-keys" \
    "$work/rust-hashmap" "$work/rust-regex" "$work/rust-pattern"; do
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

original="$PWD/examples/rust-hashmap/alunan.lock"
keys_lock="$PWD/examples/rust-json-keys/alunan.lock"
regex_lock="$PWD/examples/rust-regex/alunan.lock"
pattern_lock="$PWD/examples/rust-pattern/alunan.lock"
cd "$work/rust-hashmap"
# On Linux the host adapters already import both getrandom and poll.
# The same command still needs a separate grant for the Rust bridge.
cat > src/main.alu <<'EOF'
use std::io::Stdout;
use std::random::Entropy;
use foreign rust::counts::peak_frequency;

fn main() -> Int needs Foreign<rust::counts>, Abort, Stall, Entropy, Stdout, Suspend {
    let mut buffer = [0u8; 1];
    discard Entropy.fill(&mut buffer);
    discard Stdout.writeWhenReady(b"ok");
    if peak_frequency(b"a a") == 2u32 { 0 } else { 1 }
}
EOF
"$alu" build --target aarch64-unknown-linux-gnu --locked -o "$work/mixed"
targets="aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu"
if [ "$(uname -s)" = Darwin ]; then targets="aarch64-apple-darwin $targets"; fi
deny_without_grant() (
    cd "$1"
    mv alunan.toml granted.toml
    sed '/^native-entropy = /d' granted.toml > alunan.toml
    for target in $targets; do
        case "$target" in
            *darwin) symbol=CCRandomGenerateBytes ;;
            *linux*) symbol=getrandom ;;
        esac
        if "$alu" build --target "$target" --locked -o "$work/denied" 2>error; then
            echo "accepted Rust entropy without a grant on $target" >&2
            exit 1
        fi
        grep -F "unexpected native import $symbol: Rust std needs rust.native-entropy" error
    done
)
(
    cd "$work/rust-json-keys"
    mv keys/src/lib.rs original
    sed 's/duplicates += 1/duplicates += 2/' original > keys/src/lib.rs
    for target in $targets; do
        if "$alu" build --target "$target" --locked -o "$work/denied" 2>error; then
            echo "accepted changed Rust sources on $target" >&2
            exit 1
        fi
        grep -F 'rust.native-entropy local inputs changed' error
    done
    mv original keys/src/lib.rs
)
deny_without_grant "$work/rust-json-keys"
cmp "$keys_lock" "$work/rust-json-keys/alunan.lock"
deny_without_grant "$work/rust-regex"
cmp "$regex_lock" "$work/rust-regex/alunan.lock"
deny_without_grant "$work/rust-pattern"
cmp "$pattern_lock" "$work/rust-pattern/alunan.lock"
deny_without_grant "$work/rust-hashmap"

# A grant for entropy does not admit a standalone poll import.
mv granted.toml alunan.toml
cat > counts/src/lib.rs <<'EOF'
pub fn peak_frequency(_: &[u8]) -> u32 {
    extern "C" { fn poll(fds: *mut std::ffi::c_void, count: usize, timeout: i32) -> i32; }
    unsafe { poll(std::ptr::null_mut(), 0, 0) as u32 }
}
EOF
if "$alu" build --target x86_64-unknown-linux-gnu --locked -o "$work/denied" 2>error; then
    echo "accepted poll without getrandom in the Rust bridge" >&2
    exit 1
fi
grep -F "unexpected native import poll" error
cmp "$original" alunan.lock
