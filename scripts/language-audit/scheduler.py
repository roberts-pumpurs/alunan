"""Check how the scheduler borrows its state, using the shipped command fixture."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from compiler import ROOT, compare_report, edit


def audit(compiler, work):
    package = work / "task-graph"
    caller = package / "tests/caller"
    for folder in (package, caller, work / "byte-fields"):
        source = ROOT / "examples" / folder.relative_to(work)
        shutil.copytree(source / "src", folder / "src")
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(source / name, folder / name)

    def invoke(status, *args):
        reply = subprocess.run(
            [compiler, *args], cwd=caller, capture_output=True, text=True, check=False, timeout=120,
            env={"PATH": os.environ["PATH"], "HOME": str(work), "TMPDIR": str(work), "XDG_CACHE_HOME": str(work)},
        )
        if reply.returncode != status:
            raise SystemExit(f"{args} returned {reply.returncode}: {reply.stdout}{reply.stderr}")
        return reply

    schedule = package / "src/schedule.alu"
    original = schedule.read_text()
    view = "&state[0..state.len()]"
    marker = "let marker = state[task];"
    saved = edit(original, view, "saved")
    saved = edit(saved, marker, f"{marker}\n        let saved = {view};\n        state[task] = marker;")
    cases = [
        (edit(original, view, "&state"), f"pass a slice such as `{view}`", ["&state"]),
        (saved, "exclusive access would invalidate borrowed bytes",
         ["state[task]", "ready(data, saved, task, reference)", view, "state"]),
        (edit(original, view, "&state[0..state.len() + 1]"), "cannot prove the slice range",
         ["&state[0..state.len() + 1]", "state.len() + 1"]),
    ]
    invoke(0, "check", "--locked")
    for edited, reason, expected in cases:
        schedule.write_text(edited)
        for command in ("check", "build", "run"):
            result = invoke(2, command, "--locked")
            if reason not in result.stderr:
                raise SystemExit(result.stderr)

        source = schedule.read_bytes()
        report = json.loads(invoke(1, "check", "--locked", "--json").stdout)
        compare_report(schedule, reason, result.stderr, report)
        errors = report["diagnostics"]
        spans = [source[label["start"]:label["end"]].decode()
                 for error in errors for label in [error, *error["related"]]]
        if spans[0] != expected[0] or not set(expected).issubset(spans):
            raise SystemExit(report)

    schedule.write_text(original)
    invoke(0, "run", "--locked", "--", "test build;build check;check",
           ">check", "wait", "+check", ">build", "+build", ">test", "+test", "done")
    invoke(0, "run", "--locked", "--", "test build;build", ">build", "-build", "done")
    print("Repaired scheduler passed both completion histories.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parent) as directory:
        audit(Path(sys.argv[1]).resolve(), Path(directory))
