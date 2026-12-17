#!/bin/sh
set -eu

if [ "$(uname -sm)" != 'Darwin arm64' ]; then
    echo 'This toolchain requires arm64 macOS.' >&2
    exit 1
fi

root="$PWD/target/mlir-21.1.8"
mkdir -p "$root/bin" "$root/tmp"
export XDG_CACHE_HOME="$root/cache" TMPDIR="$root/tmp"

# llvmPackages_21 at nixpkgs 4df1b885d76a54e1aa1a318f8d16fd6005b6401f.
nix --extra-experimental-features nix-command copy --from https://cache.nixos.org \
    --to "local?root=$root" \
    /nix/store/99q16nl33z8ymppksbic94f86846phgq-mlir-21.1.8 \
    /nix/store/329vgmwkd4vp36lfih4l0l6z6n43q3fr-llvm-21.1.8

# Resolve absolute Nix install names only inside the child tool.
for name in mlir-opt mlir-translate opt llc llvm-objdump llvm-dwarfdump; do
    cat > "$root/bin/$name" <<'WRAPPER'
#!/bin/sh
set -eu
store="${0%/*}/../nix/store"
libs=$(printf '%s:' "$store"/*/lib)
export DYLD_LIBRARY_PATH="${libs%:}"
exec "$store"/*/bin/"${0##*/}" "$@"
WRAPPER
    chmod +x "$root/bin/$name"
    "$root/bin/$name" --version | grep 'LLVM version 21.1.8'
done
