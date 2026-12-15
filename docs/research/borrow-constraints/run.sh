#!/bin/sh
# Use the same native Z3 as the Python probes on arm64 macOS.
set -eu
cd "$(dirname "$0")"
lib=$(uv run --with z3-solver==5.5.0.0 python -c 'from pathlib import Path; import z3; print(Path(z3.__file__).parent / "lib")')
export Z3_LIBRARY_PATH_OVERRIDE="$lib" Z3_SYS_Z3_VERSION=5.5.0
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-rpath,$lib"
exec cargo "$@"
