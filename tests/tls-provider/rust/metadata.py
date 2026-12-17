"""Inspect a pair of mandatory dependencies and the client without compiling them."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

cargo = os.environ.get("CARGO", "cargo")
requests = {
    "release-deps": """
generic-array = { version = "=0.14.7", default-features = false }
portable-atomic = { version = "=1.13.1", default-features = false }
""",
    "client": """
embedded-tls = { version = "=0.19.0", default-features = false, features = ["rustpki"] }
""",
}

status = 0
with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parent) as work:
    os.environ.update(
        CARGO_BUILD_JOBS="1", RUST_TEST_THREADS="2", CARGO_NET_OFFLINE="true",
        RUSTC_WRAPPER="", CARGO_TARGET_DIR=str(Path(work) / "target"),
    )
    for name, request in requests.items():
        root = Path(work) / name
        root.mkdir()
        (root / "lib.rs").touch()
        (root / "Cargo.toml").write_text(f"""[workspace]
resolver = "2"
[package]
name = "probe"
version = "0.0.0"
edition = "2021"
[lib]
path = "lib.rs"
[dependencies]
{request}""")
        print(name, flush=True)
        result = subprocess.run(
            [cargo, "metadata", "--offline", "--format-version", "1",
             "--filter-platform", "aarch64-apple-darwin"],
            cwd=root, stdout=subprocess.PIPE, check=False,
        )
        if result.returncode:
            status = result.returncode
            continue
        for package in json.loads(result.stdout)["packages"]:
            kinds = {kind for target in package["targets"] for kind in target["kind"]}
            for kind in sorted(kinds & {"custom-build", "proc-macro"}):
                print(package["name"], package["version"], kind, flush=True)
sys.exit(status)
