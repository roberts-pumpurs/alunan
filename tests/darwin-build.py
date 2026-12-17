"""On arm64 macOS with Xcode and Zig, run with Python 3.11 or later.

python3 -B tests/darwin-build.py ALUNAN
python3 -B tests/darwin-build.py --compare BASE_RELEASE CANDIDATE_RELEASE
"""

import csv
import hashlib
import json
import os
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/build-phases"))
from measure import REPLY, Output, copy_package, run, server

DARWIN = "aarch64-apple-darwin"
PATH = "/usr/bin:/bin:/usr/sbin:/sbin"
OK = Output(0, b"", b"")


def environment(home):
    home.mkdir(exist_ok=True)
    return {"HOME": home, "TMPDIR": home, "PATH": PATH}


def build(compiler, cwd, env, *args):
    result = subprocess.run(
        [compiler, "build", *args], cwd=cwd, env=env, capture_output=True, timeout=180, check=False
    )
    return Output(result.returncode, result.stdout, result.stderr)


def observed(label, compiler, cwd, env, *args):
    report = cwd / "clang.csv"
    report.write_bytes(b"")
    env = dict(env, CC_PRINT_PROC_STAT="1", CC_PRINT_PROC_STAT_FILE=report)
    output = build(compiler, cwd, env, *args)
    rows = list(csv.reader(report.read_text().splitlines()))
    jobs = [row[0] for row in rows]
    print(
        f"{label}: status={output.status} clang={jobs.count('clang')} ld={jobs.count('ld')}"
        f" cpu_us={sum(int(row[2]) for row in rows if row[0] in ('clang', 'ld'))}",
        flush=True,
    )
    return output, jobs


def acceptance(compiler, work):
    app = work / "app"
    lib = work / "lib"
    for package in (app, lib):
        (package / "src").mkdir(parents=True)
        (package / "alunan.toml").write_text(
            f"[package]\nname='{package.name}'\nversion='1.0.0'\n"
            + ("[dependencies]\nlib={path='../lib'}\n" if package == app else "")
        )
    source = app / "src/main.alu"
    source.write_text("""
use lib::value;
use std::io::Stdout;
fn main() -> Int needs Stdout { discard Stdout.line(b"ready"); value() }
""")
    dep = lib / "src/lib.alu"
    original = "pub fn value() -> Int { 7 }"
    dep.write_text(original)
    binary = app / "target" / DARWIN / "app/app"
    custom = app / "another output"
    env = environment(work / "home")
    initial, calls = observed("cold", compiler, app, env)
    assert initial == Output(0, b"", f"built {DARWIN} {binary}\n".encode()), initial
    assert calls == ["clang", "ld"], calls
    expected = Output(7, b"ready\n", b"")
    assert run(binary) == expected

    def rebuild(label, *options, settings=env, diagnostics=initial):
        actual, jobs = observed(label, compiler, app, settings, *options)
        assert actual == diagnostics, (label, actual, diagnostics)
        return jobs

    unchanged = rebuild("unchanged")
    assert run(binary) == expected
    installed = binary.read_bytes()
    binary.unlink()
    mask = os.umask(0o077)
    try:
        restored = rebuild("deleted")
    finally:
        os.umask(mask)
    assert binary.stat().st_mode & 0o777 == 0o700 and binary.read_bytes() == installed
    assert run(binary) == expected

    lock = app / "alunan.lock"
    saved = lock.read_bytes()
    lock.write_bytes(saved.replace(b"1.0.0", b"1.0.1"))
    stale, jobs = observed("stale lock", compiler, app, env, "--locked")
    assert stale.status == 2 and b"stale" in stale.stderr and not jobs, stale
    assert binary.read_bytes() == installed
    lock.write_bytes(saved)

    invalid = original.replace("7", "false")
    dep.write_text(invalid)
    bad, jobs = observed("invalid dependency", compiler, app, env)
    assert bad.status == 2 and b"expected Int, found Bool" in bad.stderr and not jobs, bad
    assert binary.read_bytes() == installed
    dep.write_text(original)
    mask = os.umask(0o002)
    try:
        rebuild("repaired")
    finally:
        os.umask(mask)
    assert binary.stat().st_mode & 0o777 == 0o775
    assert run(binary) == expected

    rebuild("custom output", "-o", custom, diagnostics=OK)
    assert run(custom) == expected
    repeated = rebuild("unchanged custom output", "-o", custom, diagnostics=OK)
    assert run(custom) == expected
    for path, error in ((source, b"cannot replace"), (app, b"destination is a directory")):
        rejected, jobs = observed("invalid output", compiler, app, env, "-o", path)
        assert rejected.status == 2 and error in rejected.stderr and not jobs, rejected
    changed_source = original.replace("7", "9")
    dep.write_text(changed_source)
    assert rebuild("edited dependency") == ["clang", "ld"]
    edited = Output(9, b"ready\n", b"")
    assert run(binary) == edited and run(custom) == expected
    stamp = binary.stat().st_mtime_ns
    custom.replace(binary)
    os.utime(binary, ns=(stamp, stamp))
    rebuild("replaced executable")
    assert run(binary) == edited
    binary.chmod(0o600)
    rebuild("removed execute permission")
    assert run(binary) == edited
    shutil.rmtree(app / "target")
    dep.write_text(invalid)
    cold = environment(work / "cold")
    rebuild("cold invalid dependency", settings=cold, diagnostics=bad)
    assert not binary.exists()
    dep.write_text(changed_source)
    rebuild("cold edited dependency", settings=cold)
    assert run(binary) == edited

    if not (tool := shutil.which("zig")):
        sys.exit("The Linux target check needs zig in PATH")
    zig = Path(tool).parent
    cross = dict(env, PATH=f"{PATH}:{zig}", ZIG_GLOBAL_CACHE_DIR=work / "zig-cache")
    rebuild(
        "Linux",
        "--target",
        "x86_64-unknown-linux-gnu",
        "-o",
        binary,
        settings=cross,
        diagnostics=OK,
    )
    assert binary.read_bytes()[:6] == b"\x7fELF\x02\x01"
    rebuild("Darwin", "--target", DARWIN)
    assert run(binary) == edited

    tools = work / "tools"
    tools.mkdir()
    xcrun = tools / "xcrun"
    xcrun.write_text("""#!/bin/sh
if [ "$*" = "--find clang" ]; then
    echo "$(dirname "$0")/clang"
else
    exec /usr/bin/xcrun "$@"
fi
""")
    xcrun.chmod(0o755)
    clang = tools / "clang"
    clang.write_text('#!/bin/sh\nexec /usr/bin/xcrun clang "$@"\n')
    clang.chmod(0o755)
    changed = dict(env, PATH=f"{tools}:{PATH}")
    alternate = rebuild("alternate compiler", settings=changed)
    assert alternate == ["clang", "ld"], alternate
    clang.write_text("#!/bin/sh\necho 'changed compiler' >&2\nexit 42\n")
    failed, _ = observed("changed compiler", compiler, app, changed)
    assert failed.status == 2 and b"changed compiler" in failed.stderr, failed
    assert run(binary) == edited
    rebuild("restored compiler")
    assert run(binary) == edited

    grant = work / "grant"
    grant.mkdir()
    (grant / "config.toml").write_bytes(b"allowed")
    reader = work / "read-file.alu"
    shutil.copyfile(ROOT / "tests/read-file.alu", reader)
    rebuild("grant required", reader, "-o", binary, diagnostics=OK)
    denied = run(binary)
    assert denied.status == 2, denied
    permission = {"ALUNAN_DIR_READ_ConfigOnly": f"managed:{grant}"}
    assert run(binary, **permission) == Output(0, b"allowed\n", b"")
    warm_grant = rebuild("unchanged grant", reader, "-o", binary, diagnostics=OK)
    assert run(binary) == denied
    assert run(binary, **permission) == Output(0, b"allowed\n", b"")

    package = copy_package("websocket", work)
    server_args = ("--locked", "--bin", "server")
    executable = package / "target" / DARWIN / "websocket/server"
    expected_reply = Output(0, b"", b"", REPLY)
    clean, calls = observed("cold server", compiler, package, env, *server_args)
    assert clean.status == 0 and calls == ["clang", "ld"], (clean, calls)
    assert server(executable) == expected_reply
    warm, warm_server = observed("unchanged server", compiler, package, env, *server_args)
    assert clean == warm, (clean, warm)
    assert server(executable) == expected_reply
    unexpected = {
        "default": unchanged,
        "deleted": restored,
        "custom": repeated,
        "grant": warm_grant,
        "server": warm_server,
    }
    assert not any(unexpected.values()), unexpected


def report(**data):
    print(json.dumps(data), flush=True)


def compare(compilers, work):
    sides = {}
    for label, compiler in zip(("base", "candidate"), compilers, strict=True):
        directory = work / label
        package = copy_package("websocket", directory)
        env = environment(directory / "home")
        sides[label] = compiler, package, env
        report(
            side=label,
            compiler=str(compiler),
            sha256=hashlib.sha256(compiler.read_bytes()).hexdigest(),
        )
    samples = {side: [] for side in sides}
    failures = 0
    for trial in range(6):
        for label, (compiler, package, env) in sides.items():
            binary = package / "target" / DARWIN / "websocket/server"
            expected = Output(0, b"", f"built {DARWIN} {binary}\n".encode())
            row = {"side": label, "trial": trial or "prime", "load": os.getloadavg()}
            try:
                start = time.monotonic_ns()
                actual = build(compiler, package, env, "--locked", "--bin", "server")
                row["ms"] = (time.monotonic_ns() - start) / 1e6
                assert actual == expected, actual
                reply = server(binary)
                assert reply == Output(0, b"", b"", REPLY), reply
            except (AssertionError, OSError, subprocess.TimeoutExpired) as error:
                failures += 1
                row["error"] = repr(error)
            else:
                if trial:
                    samples[label].append(row["ms"])
            report(**row)
        if failures:
            sys.exit(f"{failures} failed builds or server checks")
    for label, times in samples.items():
        report(
            side=label,
            failures=failures,
            n=len(times),
            median_ms=statistics.median(times),
            range_ms=[min(times), max(times)],
        )


if __name__ == "__main__":
    with TemporaryDirectory() as temp:
        work = Path(temp).resolve()
        match sys.argv[1:]:
            case [alunan]:
                acceptance(Path(alunan).resolve(), work)
            case ["--compare", base, candidate]:
                compare([Path(base).resolve(), Path(candidate).resolve()], work)
            case _:
                sys.exit(__doc__)
