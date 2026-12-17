"""Run python3 -B examples/search-filters/verify.py PATH_TO_ALUNAN."""

import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
GLOBS = (
    "*.alu",
    "src/**",
    "**/test?.alu",
    "/test1.alu",
    "src/*",
    "src/**/test?.alu",
    "**/src/**/test*.alu",
    "*a*b*c*",
    "absent/**",
)


def make_tree(root):
    for directory in ("", "src", "src/sub", "src/sub/deep", "else/src"):
        folder = root / directory
        folder.mkdir(parents=True)
        for name in ("test1.alu", "test12.alu", "keep.tmp", "drop.tmp", "aabc"):
            (folder / name).touch()
    (root / "src/cache").mkdir()
    (root / "src/cache/keep.alu").touch()
    (root / "cache").touch()
    (root / ".hidden.alu").touch()
    (root / ".ignore").write_bytes(
        b"# root\r\n\r\n*.tmp\r\n!keep.tmp\r\ncache/\n!src/cache/keep.alu\n"
        b"/test1.alu\nsrc/**/test12.alu\naabc   \n"
    )
    (root / "src/.ignore").write_bytes(b"!test12.alu\n/keep.tmp\n!aabc")
    (root / "src/sub/.ignore").write_bytes(b"test12.alu\n!/test12.alu\n*.tmp")


def reference(root, pattern):
    flags = (
        ["--no-ignore", "-g", pattern]
        if pattern
        else [
            "--no-ignore-parent",
            "--no-ignore-vcs",
            "--no-ignore-global",
            "--no-ignore-exclude",
        ]
    )
    result = subprocess.run(
        ["rg", "--no-config", "--files", "--hidden", "-0", "-j1", *flags],
        cwd=root,
        check=False,
        capture_output=True,
        timeout=10,
    )
    if result.returncode not in (0, 1) or result.stderr:
        raise AssertionError(f"rg {flags!r} failed: {result.stderr!r}")
    return sorted(result.stdout.split(b"\0")[:-1])


def decide(engines, *args, expected=None):
    codes = []
    for command in engines:
        result = subprocess.run(
            [*command, *args],
            cwd=CALLER,
            check=False,
            capture_output=True,
            timeout=10,
        )
        if result.stderr or result.stdout:
            raise AssertionError(
                f"{command} {args!r}: {result.stderr!r} {result.stdout!r}"
            )
        codes.append(result.returncode)
    allowed = (0, 1) if expected is None else (expected,)
    if codes[0] != codes[1] or codes[0] not in allowed:
        raise AssertionError(
            f"{args!r}: interpreter/native {codes}, expected {allowed}"
        )
    return codes[0] == 0


def selected(root, engines, pattern):
    pending = [(root, ())]
    files = []
    while pending:
        directory, rules = pending.pop()
        ignore = directory / ".ignore"
        if not pattern and ignore.exists():
            scope = directory.relative_to(root) if directory != root else ""
            rules = (*rules, scope, ignore.read_bytes())
        for entry in directory.iterdir():
            path = os.fsencode(entry.relative_to(root))
            if entry.is_dir():
                if pattern or decide(engines, path, "dir", "", *rules):
                    pending.append((entry, rules))
            elif decide(engines, path, "file", pattern, *rules):
                files.append(path)
    return sorted(files)


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        root = Path(work) / "tree"
        make_tree(root)
        binary = Path(work) / "filter"
        subprocess.run([compiler, "check", "--locked"], cwd=PACKAGE, check=True)
        subprocess.run(
            [compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True
        )
        engines = ([compiler, "run", "--locked", "--"], [binary])
        for pattern in (*GLOBS, ""):
            want = reference(root, pattern)
            got = selected(root, engines, pattern)
            if got != want:
                raise AssertionError(f"{pattern!r}: expected {want!r}, got {got!r}")
            print(f"{pattern or '.ignore'} selected {len(got)} files")
        decide(engines, b"src/\xff.alu", "file", b"?.alu", expected=0)
        decide(engines, b"src/\xfe.alu", "file", b"\xff.alu", expected=1)
        decide(
            engines, b"src/\xff.alu", "file", "*.alu", "src", b"\xff.alu", expected=1
        )
        decide(engines, "src/x", "file", "[ab]", expected=2)
        decide(engines, "src/x", "file", "", "", "[ab]\n!x", expected=2)
        decide(engines, "a" * 64, "file", "*a" * 32 + "b", expected=1)
        decide(engines, "a/" * 64 + "a", "file", "**/a/" * 32 + "b", expected=1)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
