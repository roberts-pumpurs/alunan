"""Run python3 -B examples/search-regex/verify_cleanup.py PATH_TO_ALUNAN."""

import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "search"))
from verify import TIMEOUT, compare, grant


def denied(command, package, diagnostic):
    result = subprocess.run(
        command, cwd=package, capture_output=True, text=True, check=False
    )
    if result.returncode != 2 or diagnostic not in result.stderr:
        raise AssertionError(
            f"expected {diagnostic!r}, got {result.returncode}: {result.stderr}"
        )


def build_probe(alunan, work):
    package = work / HERE.name
    for folder in (HERE.name, "search", "search-filters", "file-reader", "byte-fields"):
        source = HERE.parent / folder
        target = work / folder
        shutil.copytree(source / "src", target / "src")
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(source / name, target / name)
    matcher = work / "rust-pattern/matcher"
    provider = HERE.parent / "rust-pattern/matcher"
    shutil.copytree(provider / "src", matcher / "src")
    shutil.copyfile(provider / "Cargo.toml", matcher / "Cargo.toml")

    main = package / "src/main.alu"
    caller = main.read_text()
    for item in ("compile", "find"):
        name = f"rust::matcher::{item}"
        main.write_text(f"use reviewed {name} as rejected;\n" + caller)
        denied(
            [alunan, "check", "--locked", "--bin", "search-regex"],
            package,
            f"no matching admission for reviewed Rust import {name}",
        )
    main.write_text(caller)

    manifest = package / "alunan.toml"
    lines = manifest.read_text().splitlines(keepends=True)
    manifest.write_text(
        "".join(line for line in lines if not line.startswith("native-entropy ="))
    )
    binary = work / "probe"
    build = [alunan, "build", "--bin", "search-regex", "-o", binary]
    symbol = "CCRandomGenerateBytes" if sys.platform == "darwin" else "getrandom"
    denied(
        [*build, "--locked"],
        package,
        f"unexpected native import {symbol}: Rust std needs rust.native-entropy",
    )

    # The probe has no registry dependencies. Generate its own lock offline.
    (package / "alunan.lock").unlink()
    (matcher / "Cargo.toml").write_text(
        '[package]\nname = "matcher"\nversion = "0.1.0"\nedition = "2021"\n'
    )
    shutil.copyfile(HERE / "tests/matcher.rs", matcher / "src/lib.rs")
    subprocess.run(build, cwd=package, check=True)
    return binary


def check_counts(
    binary,
    root,
    args,
    expected,
    data=None,
    *,
    releases=1,
    stdin=None,
    stdout=subprocess.PIPE,
):
    result = subprocess.run(
        [binary, *args],
        input=data,
        env=grant(root),
        stderr=subprocess.PIPE,
        stdin=stdin,
        stdout=stdout,
        timeout=TIMEOUT,
        check=False,
    )
    compare(
        f"{args} {result.stderr!r}", expected, result.returncode, result.stdout or b""
    )
    lines = result.stderr.splitlines()
    counts = lines.count(b"probe: compile"), lines.count(b"probe: release")
    if counts != (1, releases):
        raise AssertionError(
            f"{args}: expected (compiles, releases) = (1, {releases}), got {counts}"
        )


def check_cleanup(binary, root):
    root.mkdir()
    (root / "a").write_bytes(b"x\nno\nx")
    (root / "b").write_bytes(b"no\nx")
    first = b"a:1:x\na:3:x\n"
    check_counts(binary, root, ("x", "a", "b"), (0, first + b"b:2:x\n"))
    check_counts(binary, root, ("z", "a", "b"), (1, b""))
    check_counts(binary, root, ("x", "a", "missing"), (2, first))
    check_counts(binary, root, ("(", "a", "b"), (2, b""), releases=0)
    check_counts(binary, root, ("x",), (0, b"<stdin>:2:x\n"), b"no\nx")
    overflow = b"x\n" + b"y" * 256 + b"x"
    check_counts(binary, root, ("x",), (2, b"<stdin>:1:x\n"), overflow)
    with open(os.devnull, "wb") as write_only:
        check_counts(binary, root, ("x",), (2, b""), stdin=write_only)
    with open(os.devnull, "rb") as read_only:
        check_counts(binary, root, ("x", "a"), (2, b""), stdout=read_only)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    os.environ["CARGO_NET_OFFLINE"] = "true"
    with TemporaryDirectory() as work:
        root = Path(work).resolve()
        binary = build_probe(Path(sys.argv[1]).resolve(strict=True), root)
        check_cleanup(binary, root / "inputs")
    print(
        "Import checks passed. Compile and release counts matched on all eight paths."
    )
