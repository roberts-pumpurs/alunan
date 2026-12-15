"""Measure the same classifier in handwritten and generated C on arm64 macOS."""

from pathlib import Path
import re
import subprocess as sp
import tempfile


def output(*args):
    return sp.check_output(args, text=True)


def measure(name, source, work):
    obj = work / "run.o"
    for opt in ["-O0", "-O2"]:
        sp.run(["xcrun", "clang", "-std=c11", opt, "-c", source, "-o", obj], check=True)
        sections = output("xcrun", "size", "-m", obj)
        size = re.search(r"\(__TEXT, __text\): (\d+)", sections)[1]
        asm = output("xcrun", "otool", "-tv", obj)
        branches = re.findall(r"^\w+\s+(?:b\.\w+|cbnz|cbz|tbnz|tbz)\s", asm, re.M)
        print(name, opt, "text bytes", size, "conditional branches", len(branches))


def generated(name, work):
    compiler = "target/release/alunan"
    path = Path("tests/programs") / f"{name}-classify.alu"
    binary = work / "classifier"
    sp.run([compiler, "build", path, "-o", binary], check=True)
    for args, status in [(["", "broken"], 1), (["a\nb", "broken"], 2),
                         (["ark"], 0), (["#"], 4), (["#", "broken"], 3)]:
        for cmd in [[compiler, "run", path], [binary]]:
            result = sp.run([*cmd, *args], capture_output=True)
            if (result.returncode, result.stdout, result.stderr) != (status, b"", b""):
                raise SystemExit(f"unexpected outcome {result}")
    # Export run and omit the CLI entry point. Clang drops unused static functions.
    dump = output(compiler, "dump-c", path)
    function = re.search(r"// run at line \d+\nstatic NestedResult (f\d+)\(", dump)[1]
    code = dump[:dump.index("int main(")]
    source = work / "generated.c"
    source.write_text(code.replace(f"static NestedResult {function}(", f"NestedResult {function}("))
    measure(name, source, work)


with tempfile.TemporaryDirectory() as tmp:
    directory = Path(tmp)
    model = Path("docs/research/backends/raise.c")
    test = directory / "test"
    sp.run(["xcrun", "clang", "-std=c11", "-O2", "-DTEST_RAISE", model, "-o", test], check=True)
    sp.run([test], check=True)
    measure("model", model, directory)
    for name in ["raise", "result"]:
        generated(name, directory)
