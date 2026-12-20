"""Compare clean, locked arm64 macOS builds with and without Base64."""

import hashlib
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
PACKAGE = HERE.parents[1] / "examples/base64"
INDEX = (sys.executable, "-B", HERE.parent / "package-index/index.py")
TARGET = "aarch64-apple-darwin"
LOCKED = ("--locked", "--target", TARGET)


def require(ok, evidence):
    if not ok:
        raise AssertionError(evidence)


def package_sizes(run, app):
    run(*INDEX, "publish", "index", PACKAGE)
    run(*INDEX, "review", "index", ".")
    source = sum(p.stat().st_size for p in (PACKAGE / "src").rglob("*.alu"))
    manifest = (PACKAGE / "alunan.toml").stat().st_size
    archive = app / "index/base64/0.1.0.json"
    print(f"Base64 source {source}, manifest {manifest}, raw {source + manifest}, archive {archive.stat().st_size} bytes")


def check_host(report, used):
    lines = report.splitlines()
    require(f"target {TARGET}" in lines, report)
    grants = [line for line in lines if line.startswith(("launch ", "request ", "provider ", "binding "))]
    require(len(grants) == 1 and grants[0].startswith("launch args Arguments borrowed "), report)
    require("reachable main -> equal " in report, report)
    require(("vendor/base64/src/lib.alu" in report) == used, report)


def inspect(run, used):
    kind = run("file", "probe")
    require("Mach-O 64-bit executable arm64" in kind, kind)
    libraries = run("otool", "-L", "probe").splitlines()[1:]
    require([line.split()[0] for line in libraries] == ["/usr/lib/libSystem.B.dylib"], libraries)
    imports = sorted(run("nm", "-uj", "probe").split())
    expected = ["___stack_chk_fail", "___stack_chk_guard", "_strlen"] if used else ["_strlen"]
    require(imports == expected, imports)
    sizes = run("size", "-m", "probe")
    code, = re.findall(r"Section __text: (\d+)", sizes)
    return int(code), imports


def sample(compiler, app, case, first):
    home, tmp, cache = app / "home", app / "tmp", app / "cache"
    for folder in (home, tmp, cache):
        folder.mkdir()
    env = dict(PATH="/usr/bin:/bin", HOME=home, TMPDIR=tmp, CFFIXED_USER_HOME=home,
               XDG_CACHE_HOME=cache, CLANG_MODULE_CACHE_PATH=cache / "clang",
               XCRUN_NO_CACHE="1", xcrun_nocache="1")

    def run(*args, status=0):
        result = subprocess.run(args, cwd=app, env=env, text=True, capture_output=True, timeout=120)
        require(result.returncode == status, (args, status, result))
        return result.stdout

    used = case == "used"
    manifest = HERE / ("core" if case == "core" else "base64")
    for name in ("alunan.toml", "alunan.lock"):
        shutil.copyfile(manifest / name, app / name)
    shutil.copytree(HERE / ("base64" if used else "core") / "src", app / "src")
    if case != "core":
        vendor = app / "vendor/base64"
        shutil.copytree(PACKAGE / "src", vendor / "src")
        shutil.copyfile(PACKAGE / "alunan.toml", vendor / "alunan.toml")

    build = subprocess.run([compiler, "build", "--backend", "c", *LOCKED, "--trace", "-o", "probe"],
                           cwd=app, env=env, capture_output=True, text=True, timeout=120)
    require(build.returncode == 0 and "reuse native executable" not in build.stderr, build)
    if first and case == "core":
        for line in build.stderr.splitlines():
            if line.startswith(("Apple clang version", "macOS SDK")):
                print(line)
    report = run(compiler, "explain", "--host", *LOCKED)
    check_host(report, used)
    code, imports = inspect(run, used)
    if first:
        print(case, "launch args only, libSystem", *imports)
    run("./probe", "foo", "foo", status=int(used))
    run("./probe", "foo", "Zm9v", status=int(not used))
    run("./probe", "foo", "fop", status=1)
    if used:
        run("./probe", "fo", "Zm8=")
        run("./probe", "foo", "Zm9w", status=1)
        run("./probe", "x" * 49, "", status=3)
    if first and case == "unused":
        package_sizes(run, app)
    binary = (app / "probe").read_bytes()
    return len(binary), code, hashlib.sha256(binary).hexdigest()


def main():
    compiler = Path(os.environ["ALUNAN"])
    require(compiler.is_absolute(), "Set ALUNAN to the absolute path of a release compiler")
    with compiler.open("rb") as binary:
        print("compiler sha256", hashlib.file_digest(binary, "sha256").hexdigest())
    print("macOS", platform.mac_ver()[0], TARGET)
    samples = {"core": [], "unused": [], "used": []}
    print("round case file_bytes text_bytes sha256")
    for number in range(1, 6):
        for case, rows in samples.items():
            with TemporaryDirectory(dir="/private/tmp") as folder:
                row = sample(compiler, Path(folder), case, number == 1)
            rows.append(row)
            print(number, case, *row, flush=True)
    print("bytes, median [min, max]")
    for case, rows in samples.items():
        for label, values in zip(("file", "__text"), zip(*rows)):
            print(case, label, statistics.median(values), [min(values), max(values)])
    print("identical core and unused hashes in all rounds", samples["core"] == samples["unused"])


if __name__ == "__main__":
    main()
