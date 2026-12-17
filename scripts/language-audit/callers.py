"""Run python3 -B scripts/language-audit/callers.py COMPILER from the checkout.

One site is one match of a named pattern on a source line. The denominator
is all physical lines in the listed Alunan files, including blanks. Filters
describe the checked-in spelling. They cannot establish why an author used
it. Count a reduction only in a package whose original and edit both pass.
"""

import difflib
import re
import shutil
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXAMPLES = HERE.parents[1] / "examples"
FAMILIES = (
    "search*", "rust-pattern", "task*", "fetch", "document-records", "http-codec",
    "store*", "store/caller", "ordered-bytes", "issue*", "issue-http/server",
    "websocket*", "base64", "file-reader", "byte-fields",
)
SITES = {
    "enum": r"\benum \w+ \{",
    "match": r"\bmatch (?=[^{]*\{)",
    "full-view": r"&(\w+)\[0\.\.\1\.len\(\)\]",
    "inner-from": r"->\s*\w+<[^>]*\bfrom\s+[^>]+>",
    "outer-from": r"->\s*\w+<[^>]+>\s+from\b",
    "format-fallback": r"let Ok\(\w+\) = formatInto\(.*\) else",
    "private-End": r"^fn \w+End\(",
    "copy": r"\bcopy \w+",
    "copyBytes": r"\bcopyBytes\(",
    "bound-alias": r"\blet (start|end) = \w+\.\1;",
    "offset-find": r"\b(\w+) \+ find\(&(\w+)\[\1\.\.\2\.len\(\)\], ([^)]+)\)",
    "prefix-find": r"&(\w+)\[0\.\.find\(\1, ([^)]+)\)\]",
    "same-field": r"\b(\w+): \1(?=\s*[,}])",
    "payload-move": r"\bOk\(\w+\.\w+\(move \w+\)\)",
}


def census():
    files = {EXAMPLES / name for name in ("grep.alu", "stream.alu", "store-publication/reader/hold.alu")}
    for family in FAMILIES:
        for package in EXAMPLES.glob(family):
            files.update(package.glob("src/**/*.alu"))
    totals = Counter(dict.fromkeys(SITES, 0))
    lines = 0
    for path in sorted(files, key=str):
        source = path.read_text().splitlines()
        lines += len(source)
        hits = []
        for number, line in enumerate(source, 1):
            for name, pattern in SITES.items():
                for match in re.finditer(pattern, line):
                    hits.append(f"{number}.{match.start() + 1}={name}")
                    totals[name] += 1
        print(f"examples/{path.relative_to(EXAMPLES)} {len(source)} lines", *hits)
    print(f"{len(files)} files, {lines} lines", dict(sorted(totals.items())))


# Each edit gives the expected number of replacements, pattern and new text.
OFFSET = (1, SITES["offset-find"], r"fieldEnd(\2, \1, \3)")
PREFIX = (2, SITES["prefix-find"], r"splitField(\1, \2)")
EDITS = {
    "fetch": {
        "lib": [
            (1, r"\Ause ", "use byte_fields::{fieldEnd, splitField};\nuse "),
            OFFSET, PREFIX, (4, SITES["same-field"], r"\1"),
        ],
        "main": [(1, "equal, find};", "equal};\nuse byte_fields::fieldEnd;"), OFFSET],
    },
    "http-codec": {
        "body": [(3, SITES["same-field"], r"\1")],
        "head": [
            (1, "byte_fields::{", "byte_fields::{fieldEnd, "),
            (2, SITES["offset-find"], r"fieldEnd(\2, \1, \3)"),
            (2, SITES["same-field"], r"\1"),
        ],
    },
    "issue-api": {
        "routes": [
            (1, r"let edit = (EditRequest \{ id, expected, open \});\n    Ok\(Route\.Edit\(move edit\)\)",
             r"Ok(Route.Edit(\1))"),
        ],
    },
    "ordered-bytes": {
        "lib": [(4, r"(entries\[.*?\] = )copy ", r"\1move ")],
    },
    "task-command": {
        "lib": [
            (1, "core::bytes::{equal, find};", "core::bytes::equal;\nuse byte_fields::splitField;"), PREFIX,
            (2, r"        let start = (prior|entry)\.start;\n        let end = \1\.end;\n", ""),
            (2, r"(prior|entry)\.next <= at \|\| start > end \|\| end >",
             r"\1.next <= at || \1.start > \1.end || \1.end >"),
            (1, r"let entry = &data\[start\.\.end\]", "let entry = &data[prior.start..prior.end]"),
            (1, r"let value = &data\[start\.\.end\]", "let value = &data[entry.start..entry.end]"),
        ],
    },
}


def edit(package):
    for module, changes in EDITS[package.name].items():
        path = package / "src" / f"{module}.alu"
        original = updated = path.read_text()
        for expected, pattern, replacement in changes:
            updated, count = re.subn(pattern, replacement, updated)
            if count != expected:
                raise ValueError(f"{path} expected {expected} matches of {pattern}, found {count}")
        path.write_text(updated)
        before, after = original.splitlines(), updated.splitlines()
        delta = list(difflib.unified_diff(before, after, n=0, lineterm=""))[2:]
        removed = sum(line.startswith("-") for line in delta)
        added = sum(line.startswith("+") for line in delta)
        print(f"examples/{package.name}/src/{path.name}  -{removed} +{added}  "
              f"lines {len(before)} to {len(after)}, bytes {len(original.encode())} to {path.stat().st_size}")
        print(*delta, sep="\n")


def copy_package(source, target):
    shutil.copytree(source / "src", target / "src")
    for name in ("alunan.toml", "alunan.lock"):
        shutil.copyfile(source / name, target / name)
    for suite in (source / "tests").glob("*.alu"):
        (target / "tests").mkdir(exist_ok=True)
        shutil.copyfile(suite, target / "tests" / suite.name)


def reject_live_view(compiler, cwd, env, path):
    source = path.read_text()
    changed = re.sub(r"entries\[i - 1\] = (copy|move) next;",
                     r"\g<0>\n        if items.len() == 0 { return 0; }", source)
    path.write_text(changed)
    bad = subprocess.run([compiler, "check", "--locked"], cwd=cwd, env=env, capture_output=True, text=True, check=False)
    path.write_text(source)
    reason = "exclusive access would invalidate borrowed items"
    if bad.returncode != 2 or reason not in bad.stderr:
        raise AssertionError((bad.returncode, bad.stderr))
    print(f"check --locked rejected use after write, exit 2, {reason}")


def compare(compiler, name, work):
    package = work / name
    deps = {
        "fetch": ["document-records", "http-codec", "byte-fields"],
        "http-codec": ["byte-fields"],
        "task-command": ["task-config", "byte-fields"],
    }
    for dep in [name, *deps.get(name, [])]:
        copy_package(EXAMPLES / dep, work / dep)
    command = "test"
    cwd = package
    if name == "ordered-bytes":
        command = "run"
        cwd = package / "tests/caller"
        copy_package(EXAMPLES / name / "tests/caller", cwd)

    for side in ("original", "edited"):
        if side == "edited":
            edit(package)
        home = work / side
        home.mkdir()
        env = {"HOME": str(home), "TMPDIR": str(home)}
        if side == "edited" and name in ("fetch", "task-command"):
            with (package / "alunan.toml").open("a") as manifest:
                manifest.write('byte_fields = { path = "../byte-fields" }\n')
            subprocess.run([compiler, "check"], cwd=cwd, env=env, check=True)
        run = subprocess.run([compiler, command, "--locked"], cwd=cwd, env=env, stdout=subprocess.PIPE, check=True)
        print(name, side, command, "--locked passed")
        if command == "test":
            results = run.stdout.splitlines()
            if not results or not all(line.startswith(b"ok ") for line in results):
                raise AssertionError(run.stdout)
            print(len(results), "tests passed")
        else:
            reject_live_view(compiler, cwd, env, package / "src/lib.alu")
        if side == "original":
            baseline = run.stdout
        elif run.stdout != baseline:
            raise AssertionError(f"{name} output changed")


if __name__ == "__main__":
    compiler = Path(sys.argv[1]).resolve()
    census()
    for name in sorted(EDITS):
        with tempfile.TemporaryDirectory(dir=HERE) as work:
            compare(compiler, name, Path(work))
