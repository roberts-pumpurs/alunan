"""Run python3 -B examples/search/verify_selection.py PATH_TO_RECURSIVE."""

import runpy
import subprocess
import sys
from itertools import permutations
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import SNAPSHOT, TIMEOUT, extract_snapshot, grant, tree_grants
from verify_output import first_record
from verify_stream import check

FILTERS = runpy.run_path(str(Path(__file__).resolve().parents[1] / "search-filters/verify.py"))


def selection_cases(root):
    FILTERS["make_tree"](root)
    for path in root.rglob("*"):
        if path.is_file():
            # A matching comment keeps each .ignore searchable without changing its rules.
            path.write_bytes(b"# hit\n" + path.read_bytes())

    reference = FILTERS["reference"]
    files = set(reference(root, "*"))
    if len(files) != 31:
        raise AssertionError(f"expected 31 files, found {len(files)}")
    yield ["hit"], files
    included = set(reference(root, ""))
    yield ["--ignore", "hit"], included
    for glob in (*FILTERS["GLOBS"], "*.tmp", ".ignore"):
        matches = set(reference(root, glob))
        yield ["-g", glob, "hit"], matches
        # A positive rg -g overrides ignores. Recursive search intersects the two.
        yield ["--ignore", "-g", glob, "hit"], included & matches


def check_selection(binary, root):
    for args, files in selection_cases(root):
        ordered = sorted(files, key=lambda path: path.split(b"/"))
        output = b"".join(b"./" + path + b":1:# hit\n" for path in ordered)
        check(binary, tree_grants(root), args, (0 if files else 1, output))
        print(f"{args}: {len(files)} files")


def check_flags(binary, root):
    root.mkdir()
    env = tree_grants(root)
    line = b"--ignore -g --json --color"
    (root / "one.alu").write_bytes(line)
    for literal in ("--ignore", "-g", "--json", "--color", "--", "-"):
        check(binary, env, ["--", literal], (0, b"./one.alu:1:" + line + b"\n"))

    (root / "ignored.alu").write_bytes(line)
    (root / "other.txt").write_bytes(line)
    (root / ".ignore").write_bytes(b"ignored.alu\n")
    for mode in ("--json", "--color"):
        record = first_record(mode, b"./one.alu", line)
        for parts in permutations([(mode,), ("--ignore",), ("-g", "*.alu")]):
            args = [arg for part in parts for arg in part]
            check(binary, env, [*args, "--", "-g"], (0, record))
        for other in ("--json", "--color"):
            check(binary, env, [mode, "--ignore", "-g", "*", other, "hit"], (2, b""))
    for args in (
        ["-g"], ["-g", "*"], ["-g", "", "hit"], ["-g", "!*.alu", "hit"],
        ["-g", "*", "--ignore", "-g", "*.alu", "hit"],
        ["--ignore", ""], ["--ignore", "a\nb"], ["hit", "--ignore"],
    ):
        check(binary, env, args, (2, b""))
    for key in env:
        denied = env.copy()
        del denied[key]
        check(binary, denied, ["--ignore", "-g", "*.alu", "-"], (2, b""))


def check_reads(binary, root, contents):
    root.mkdir()
    env = tree_grants(root)
    for glob in ("[ab]", "a**b", "src/", "a//b", "{a,b}", r"a\b"):
        check(binary, env, ["-g", glob, "hit"], (2, b""))

    (root / "cache").mkdir()
    (root / "cache/.ignore").write_bytes(b"[bad]\n")
    (root / "cache/file.alu").write_bytes(b"hit")
    (root / "drop.alu").write_bytes(b"hit")
    (root / "miss.txt").write_bytes(b"hit")
    (root / "keep.alu").write_bytes(b"hit")
    rules = b"cache/\n!cache/file.alu\ndrop.alu\n"
    (root / ".ignore").write_bytes(rules)
    args = ["--ignore", "-g", "*.alu", "hit"]
    expected = (0, b"./keep.alu:1:hit\n")
    check(binary, env, args, expected)

    # The read grant lacks every excluded file, including the pruned .ignore.
    contents.mkdir()
    restricted = {**env, **grant(contents)}
    (contents / "keep.alu").write_bytes(b"hit")
    check(binary, restricted, args, (2, b""))
    (contents / ".ignore").write_bytes(rules)
    check(binary, restricted, args, expected)
    check(binary, restricted, ["-g", "drop.alu", "hit"], (2, b""))

    (root / ".ignore").write_bytes(b"")
    check(binary, env, args, (2, b""))
    (root / ".ignore").write_bytes(b"[bad]\n!keep.alu\n")
    check(binary, env, ["--ignore", "-g", "absent", "hit"], (2, b""))
    check(binary, env, ["-g", "keep.alu", "hit"], expected)


def check_rule_scope(binary, root):
    # These siblings sort before .ignore. The first rule crosses a read boundary.
    (root / "!src").mkdir(parents=True)
    (root / "!src-").mkdir()
    (root / ".ignore").write_bytes(b"#\0\xff" + b"x" * 8185 + b"\n*.alu\r\n")
    (root / "!src/.ignore").write_bytes(b"!keep.alu")
    (root / "!src-/.ignore").symlink_to("../!src/.ignore")
    for path in ("!first.alu", "!src/keep.alu", "!src-/keep.alu"):
        (root / path).write_bytes(b"hit\0\xff")
    check(binary, tree_grants(root), ["--ignore", "-g", "*.alu", "hit"],
          (0, b"./!src/keep.alu:1:hit\0\xff\n"))


def snapshot_output(root):
    extract_snapshot(root)
    result = subprocess.run(
        [
            "rg", "--no-config", "--hidden", "--no-ignore", "--sort", "path",
            "--color", "never", "--no-heading", "-nHF", "-g", "*.alu", "--", "openChecked", ".",
        ],
        cwd=root,
        capture_output=True,
        timeout=TIMEOUT,
        check=True,
    )
    files = {line.split(b":", 1)[0] for line in result.stdout.splitlines()}
    if result.stderr or result.stdout.count(b"\n") != 10 or len(files) != 6:
        raise AssertionError(f"{SNAPSHOT}: unexpected ripgrep result {result!r}")
    return result.stdout


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    binary = Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory() as work:
        base = Path(work).resolve()
        check_flags(binary, base / "flags")
        check_selection(binary, base / "tree")
        check_reads(binary, base / "reads", base / "contents")
        check_rule_scope(binary, base / "scope")
        snapshot = base / "snapshot"
        output = snapshot_output(snapshot)
        check(binary, tree_grants(snapshot), ["-g", "*.alu", "openChecked"], (0, output))
        print(f"{SNAPSHOT} *.alu openChecked: 10 lines, {len(output)} bytes")
