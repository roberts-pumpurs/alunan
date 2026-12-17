"""Run python3 -B verify_cached.py /absolute/path/to/alunan."""

import hashlib
import os
import shutil
import signal
import subprocess
import sys
import time
from contextlib import suppress
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
FIXTURE = PACKAGE / "cached"
MANIFEST = (FIXTURE / "tasks.toml").read_bytes()
ALWAYS_RUN = b"""
[tasks.omitted]
tool = "copy"
args = ["omitted", "notes", "one"]
outputs = ["one"]

[tasks.empty]
tool = "copy"
args = ["empty", "notes", "two"]
inputs = []
outputs = ["two"]
"""


def setup(root):
    project = shutil.copytree(FIXTURE / "project", root / "project")
    tools = root / "tools"
    tools.mkdir()
    cache = root / "cache"
    cache.mkdir(mode=0o700)
    grants = {
        "ALUNAN_DIR_LIST": f"managed:{project}",
        "ALUNAN_DIR_INSPECT": f"managed:{project}",
        "ALUNAN_DIR_DESCEND": f"managed:{project}",
        "ALUNAN_DIR_READ_Project": f"managed:{project}",
        "ALUNAN_DIR_READ_Tools": f"managed:{tools}",
        "ALUNAN_DIR_READ_Cache": f"managed:{cache}",
        "ALUNAN_DIR_CREATE": f"managed:{cache}",
        "ALUNAN_DIR_RENAME": f"managed:{cache}",
        "ALUNAN_DIR_SYNC": f"managed:{cache}",
        "ALUNAN_TOOLS": "1",
        "ALUNAN_ENV_generate": "all",
    }
    for name in ("copy", "generate"):
        grants[f"ALUNAN_TOOL_{name}"] = shutil.copy(FIXTURE / "tool", tools / name)
        grants[f"ALUNAN_ARGV_{name}"] = "all"
    return grants


def invoke(binary, root, grants, data, interrupt=False):
    log = root / "launches"
    log.write_bytes(b"")
    manifest = root / "tasks.toml"
    manifest.write_bytes(data)
    with manifest.open("rb") as source, subprocess.Popen(
        [binary], cwd=root / "project", env=grants, stdin=source,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True,
    ) as runner:
        try:
            if interrupt:
                deadline = time.monotonic() + 10
                while not log.read_bytes():
                    if runner.poll() is not None or time.monotonic() >= deadline:
                        raise AssertionError(f"child did not start, runner exit {runner.poll()}")
                    time.sleep(0.01)
                runner.send_signal(signal.SIGINT)
            _, err = runner.communicate(timeout=60)
        except BaseException:
            with suppress(ProcessLookupError):
                os.killpg(runner.pid, signal.SIGKILL)
            raise
    return runner.returncode, log.read_text().splitlines(), err


def verify(binary, root):
    grants = setup(root)
    project = root / "project"

    def run(label, order, data=MANIFEST, status=0, env=grants, interrupt=False):
        code, launches, err = invoke(binary, root, env, data, interrupt)
        if (code, launches) != (status, order):
            raise AssertionError(
                f"{label}: expected exit {status} and {order}, got {code} and {launches}, "
                f"stderr {err!r}"
            )

    run("malformed manifest", [], MANIFEST + b'[tasks.bad]\nargs = [\n', 1)
    invalid = b'[tasks.bad]\ntool = "copy"\nenv = ["X=one", "X=two"]\n'
    run("late invalid request", [], MANIFEST + invalid, 1)
    invalid = MANIFEST.replace(b'outputs = ["docs.txt"]', b'outputs = ["../docs.txt"]')
    run("late invalid path", [], invalid, 1)

    run("cold build", ["generate", "bundle", "docs"])
    run("unchanged build", [])
    run("comment only", [], b"# no changes to commands\n" + MANIFEST)

    generated = project / "generated"
    generated.unlink()
    generated.symlink_to("notes")
    run("link in declared output", [], status=2)
    generated.unlink()
    run("repair missing output", ["generate"])

    record = root / "cache" / hashlib.sha256(b"generate").hexdigest()
    record.rename(root / "success")
    record.symlink_to(root / "success")
    run("cache lookup error", [], status=2)
    record.unlink()
    record.mkdir()
    generated.unlink()
    run("cache invalidation error", [], status=2)
    record.rmdir()
    run("repair cache", ["generate"])

    source = project / "source"
    original = source.read_bytes()
    denied = grants.copy()
    del denied["ALUNAN_ARGV_generate"]
    for change, order, status, env in [
        ("fail", ["generate", "docs"], 37, grants),
        ("denied", [], 2, denied),
        ("wait", ["generate"], 130, grants),
    ]:
        if change == "fail":
            (project / "notes").write_text("new notes\n")
        source.write_text(change + "\n")
        run(change, order, status=status, env=env, interrupt=change == "wait")
        if change == "fail":
            run("retry failed input", ["generate"], status=37)
        source.write_bytes(original)
        run(f"revert after {change}", ["generate"])
        run(f"unchanged after {change} recovery", [])

    missing = MANIFEST.replace(b'outputs = ["generated"]', b'outputs = ["generated", "extra"]')
    run("missing output after success", ["generate"], missing, 2)
    run("revert after missing output", ["generate"])

    generated.unlink()
    run("removed output", ["generate"])
    generated.write_text("altered\n")
    run("altered output", ["generate"])

    source.write_text("other\n")
    run("changed input", ["generate", "bundle"])
    if (project / "bundle.txt").read_bytes() != b"v1-other.zip\n":
        raise AssertionError("bundle did not consume the regenerated file")

    data = MANIFEST.replace(b"PREFIX=v1-", b"PREFIX=v2-")
    run("changed environment", ["generate", "bundle"], data)
    data = data.replace(b".zip", b".tar")
    run("changed argument", ["bundle"], data)
    if (project / "bundle.txt").read_bytes() != b"v2-other.tar\n":
        raise AssertionError("bundle did not use the new environment and argument")

    data = data.replace(b'deps = ["generate"]', b'deps = ["generate", "docs"]')
    run("added dependency", ["bundle"], data)
    with (root / "tools" / "generate").open("ab") as tool:
        tool.write(b"\n")
    run("changed tool, identical generated bytes", ["generate", "bundle"], data)
    run("unchanged after edits", [], data)

    run("undeclared inputs", ["omitted", "empty"], ALWAYS_RUN)
    run("unchanged undeclared inputs", ["omitted", "empty"], ALWAYS_RUN)

    source.unlink()
    source.symlink_to("notes")
    run("link in declared input", [], data, 2)


def main(compiler):
    if not compiler.is_absolute():
        raise SystemExit("pass the absolute path to alunan")
    with TemporaryDirectory(dir=PACKAGE) as directory:
        root = Path(directory)
        binary = root / "cached"
        subprocess.run(
            [compiler, "build", "--locked", "--bin", "cached", "-o", binary],
            cwd=PACKAGE, check=True,
        )
        verify(binary, root)
    print("Cached task launches, rebuilds, validation and retries passed.")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
