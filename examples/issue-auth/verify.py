"""Check temporary issue tracker sessions with native and controlled host calls."""

import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
TESTS = PACKAGE / "tests"


def run(binary, mode, scenario="", expected=0):
    result = subprocess.run(
        [binary, mode], cwd=binary.parent, env={"SCENARIO": scenario},
        input=b"", capture_output=True, timeout=10,
    )
    if result.returncode != expected or result.stdout or result.stderr:
        raise AssertionError((mode, scenario, expected, result.returncode,
                              len(result.stdout), len(result.stderr)))


def missing_grants(compiler, caller, env):
    main = caller / "src/main.alu"
    source = main.read_text()
    effects = ["Entropy", "MonoNow"]
    for effect in effects:
        remaining = ", ".join(item for item in effects if item != effect)
        main.write_text(source.replace("needs Entropy, MonoNow", f"needs {remaining}"))
        refused(compiler, caller, env, f"issue requires {effect}")
    main.write_text(source.replace("-> Bool needs MonoNow", "-> Bool", 1))
    refused(compiler, caller, env, "authorize requires MonoNow")


def refused(compiler, caller, env, diagnostic):
    result = subprocess.run(
        [compiler, "build", "--locked", "-o", "invalid"], cwd=caller, env=env,
        capture_output=True, text=True, timeout=30,
    )
    if result.returncode != 2 or diagnostic not in result.stderr:
        raise AssertionError((diagnostic, result.returncode, result.stderr))


def main(compiler):
    with TemporaryDirectory(dir=TESTS) as tmp:
        work = Path(tmp) / PACKAGE.name
        work.mkdir()
        codec = PACKAGE.parent / "base64"
        shutil.copytree(codec / "src", work.parent / "base64/src")
        shutil.copy(codec / "alunan.toml", work.parent / "base64")
        env = dict(os.environ, TMPDIR=tmp, CLANG_MODULE_CACHE_PATH=str(work / "modules"))
        shutil.copy(PACKAGE / "alunan.toml", work)
        shutil.copytree(PACKAGE / "src", work / "src")
        caller = work / "tests/caller"
        shutil.copytree(TESTS / "caller", caller)
        native = work / "native"
        subprocess.run([compiler, "build", "--locked", "-o", native], cwd=caller, env=env, check=True)
        run(native, "live")
        for size in ("reader-short", "reader-long", "editor-short", "editor-long"):
            run(native, size, expected=10)

        with (work / "caller.c").open("wb") as out:
            subprocess.run([compiler, "dump-c", "--locked"], cwd=caller, env=env, stdout=out, check=True)
        controlled = work / "controlled"
        subprocess.run(["cc", "-std=c11", "-I", work, TESTS / "host.c", "-o", controlled],
                       cwd=work, env=env, check=True)
        run(controlled, "sample", "sample")
        run(controlled, "restart", "restart")
        run(controlled, "active", "before")
        for scenario in ("at", "after", "reversed", "authorize-clock-error"):
            run(controlled, "deny", scenario)
        for scenario in ("entropy-error", "duplicate", "issue-clock-error"):
            run(controlled, "sample", scenario, expected=10)
        missing_grants(compiler, caller, env)
    print("Session checks passed for grants, fields, roles, restart, expiry and host errors.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
