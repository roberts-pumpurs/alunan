"""Run from the root after cargo build --release --locked on arm64 macOS."""

import os
import re
import shutil
import subprocess as sp
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent
COMPILER = ROOT / "target/release/alunan"


def output(*args):
    return sp.check_output(args, text=True).strip()


def timed(command, **kwargs):
    start = perf_counter_ns()
    result = sp.run(command, **kwargs)
    return (perf_counter_ns() - start) / 1e6, result


def invocation(exe):
    return [exe, "-a", "-F", "ark"] if exe == shutil.which("grep") else [exe, "ark"]


def verify(exe, prefix=False):
    for data in [
        b"bark\nark ark\noak\n",
        b"quiet\n",
        b"ark\0\xff\r\nbark",
        b"x" * 8191 + b"ark\n",
        b"x" * 1_000_000 + b"ark",
    ]:
        lines = data.split(b"\n")
        expected = b"".join(
            line + b"\n"
            for line in lines
            if (line.startswith(b"ark") if prefix else b"ark" in line)
        )
        result = sp.run(invocation(exe), input=data, capture_output=True)
        assert result.returncode == int(not expected), (exe, result.returncode)
        assert result.stdout == expected and not result.stderr, exe


def runtime(exe, data):
    command = invocation(exe)
    samples = []
    with data.open("rb") as stream:
        for i in range(8):
            stream.seek(0)
            elapsed, result = timed(command, stdin=stream, capture_output=True)
            assert result.returncode == 1 and not result.stdout and not result.stderr
            if i:
                samples.append(elapsed)
        stream.seek(0)
        usage = sp.run(
            ["/usr/bin/time", "-l", *command], stdin=stream, capture_output=True, text=True
        )
        assert usage.returncode == 1
        rss = int(re.search(r"(\d+)\s+maximum resident", usage.stderr)[1])
    return round(median(samples), 2), rss


def main(work):
    os.environ["LC_ALL"] = "C"
    os.environ["GOCACHE"] = str(work / "go-cache")
    os.environ["ZIG_GLOBAL_CACHE_DIR"] = str(work / "zig-global")
    os.environ["ZIG_LOCAL_CACHE_DIR"] = str(work / "zig-local")
    os.environ["SDKROOT"] = output("xcrun", "--show-sdk-path")
    print(output("git", "-C", ROOT, "rev-parse", "--short", "HEAD"))
    print(output("sysctl", "-n", "machdep.cpu.brand_string"), output("sw_vers", "-productVersion"))
    rustc = output("rustup", "which", "rustc")
    print(output(rustc, "-V"), output("go", "version"), "zig", output("zig", "version"))
    print(output("xcrun", "clang", "--version").splitlines()[0], "SDK", output("xcrun", "--show-sdk-version"))
    print("compiler bytes", COMPILER.stat().st_size)
    data = work / "lines"
    data.write_bytes((b"x" * 127 + b"\n") * 262144)
    print("source, first ms, unchanged ms, prefix edit ms, stripped bytes, median run ms, peak RSS bytes")
    for ext, command in [
        ("alu", [COMPILER, "build", "search.alu", "-o", "result"]),
        ("rs", [rustc, "--edition=2024", "-Copt-level=2", "search.rs", "-o", "result"]),
        ("go", ["go", "build", "-o", "result", "search.go"]),
        ("zig", ["zig", "build-exe", "search.zig", "-lc", "-O", "ReleaseSafe", "-femit-bin=result"]),
    ]:
        directory = work / ext
        directory.mkdir()
        source = directory / f"search.{ext}"
        original = ROOT / "examples/grep.alu" if ext == "alu" else HERE / source.name
        shutil.copyfile(original, source)
        exe = directory / "result"
        def build():
            return round(timed(command, cwd=directory, check=True)[0], 2)
        first = build()
        verify(exe)
        unchanged = build()
        verify(exe)
        run, rss = runtime(exe, data)
        stripped = directory / "stripped"
        sp.run(["xcrun", "strip", "-x", "-o", stripped, exe], check=True)
        condition = "start == 0 and " if ext == "zig" else "start == 0 && "
        text = source.read_text()
        assert text.count("start <=") == 1
        source.write_text(text.replace("start <=", condition + "start <="))
        edited = build()
        verify(exe, prefix=True)
        print(ext, first, unchanged, edited, stripped.stat().st_size, run, rss, flush=True)
    grep = shutil.which("grep")
    verify(grep)
    print("grep runtime and RSS", *runtime(grep, data))


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        main(Path(directory))
