"""Check public import paths and external package boundaries with a matching compiler."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

from alunan import inventory

ROOT = Path(__file__).resolve().parents[2]


def check(compiler):
    paths = {path for path in inventory() if "::" in path}
    modules = set()
    for path in paths:
        while "::" in path:
            path = path.rsplit("::", 1)[0]
            modules.add(path)

    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target) as home:
        source = Path(home) / "probe.alu"
        env = dict(os.environ, HOME=home, TMPDIR=home)

        def probe(text, expected_error=None):
            source.write_text(text)
            result = subprocess.run(
                [compiler, "check", source], env=env, capture_output=True, text=True, check=False
            )
            if expected_error is None:
                if result.returncode:
                    sys.exit(result.stderr)
            elif result.returncode != 2 or expected_error not in result.stderr:
                sys.exit(f"expected {expected_error}, got {result.returncode} {result.stderr}")

        imports = "".join(
            f"use {path} as Check{i};\n" for i, path in enumerate(sorted(paths | modules))
        )
        main = "fn main() -> Int { 0 }\n"
        probe(imports + main)
        probe("use core::bytes::lowerAscii;\n" + main, "unknown toolchain path core::bytes::lowerAscii")

        probe((ROOT / "tests/library/codecs.alu").read_text())
        for retired in (
            "core::encoding", "core::encoding::sha1", "core::encoding::base64",
            "std::fs::readFile", "core::bytes::fieldEnd",
            "core::bytes::splitField", "core::bytes::trimAsciiStart", "core::bytes::trimAsciiEnd",
            "core::bytes::trimAscii",
        ):
            probe(f"use {retired};\n" + main, f"unknown toolchain path {retired}")
        print(f"Checked {len(paths)} declarations, {len(modules)} modules including roots, "
              "private lowerAscii and retired package imports.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 lookup.py PATH_TO_ALUNAN")
    check(sys.argv[1])
