"""Check public import paths and the Base64 boundary with a matching compiler."""

import csv
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def check(compiler):
    with (ROOT / "docs/research/library-inventory-alunan.tsv").open() as manifest:
        paths = {row["path"] for row in csv.DictReader(manifest, delimiter="\t")
                 if "::" in row["path"]}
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
        probe("use core::encoding::digit;\n" + main, "unknown toolchain path core::encoding::digit")

        codecs = (ROOT / "tests/library/codecs.alu").read_text()
        probe(codecs)
        probe(codecs.replace("base64, ", "", 1), "unknown function `base64`")
        print(f"Checked {len(paths)} declarations, {len(modules)} modules including roots, "
              "private digit and the Base64 caller.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: python3 lookup.py PATH_TO_ALUNAN")
    check(sys.argv[1])
