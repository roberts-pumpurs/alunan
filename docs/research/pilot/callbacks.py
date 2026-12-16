"""Run from the repo root. Optionally pass compilers at 87baba0 and 7abf47a."""
from itertools import combinations
from pathlib import Path
import subprocess
import sys
import tempfile


def subsets(names):
    for size in range(len(names) + 1):
        for subset in combinations(names, size):
            yield frozenset(subset)


# One generic helper should work with each subset of the ordinary
# permissions. The caller must still supply each permission it uses.
ordinary = {"Stdout", "Save", "Stall"}
control = {"Panic", "Raise<Issue>"}
cases = list(subsets(sorted(ordinary | control)))
for name, policy in [
    ("bound", lambda effects: effects.isdisjoint(control)),
    ("inferred from Result", lambda effects: effects.isdisjoint(control)),
    ("fixed needs Stdout", lambda effects: effects <= {"Stdout"}),
    ("fixed union", lambda effects: effects <= ordinary),
]:
    accepted = [effects for effects in cases if policy(effects)]
    assert all(effects.isdisjoint(control) for effects in accepted)
    # A fixed signature charges every listed permission on every call.
    required = {"fixed needs Stdout": {"Stdout"}, "fixed union": ordinary}.get(name)
    exact = sum(required is None or effects == required for effects in accepted)
    print(name, "accepted", len(accepted), "exact caller permissions", exact)


def compile_with(compiler, action, path):
    return subprocess.run([compiler, action, path], capture_output=True, check=True).stdout


def assembly(code):
    return subprocess.run(
        ["xcrun", "clang", "-O2", "-std=c11", "-x", "c", "-", "-S", "-o", "-"],
        input=code, stdout=subprocess.PIPE, check=True,
    ).stdout


def native(code, exe):
    subprocess.run(
        ["xcrun", "clang", "-O2", "-std=c11", "-x", "c", "-", "-o", exe],
        input=code, check=True,
    )
    return subprocess.check_output([exe])


if len(sys.argv) > 3:
    raise SystemExit("usage: callbacks.py [compiler-at-87baba0 [compiler-at-7abf47a]]")
current = "target/release/alunan"
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "writer.alu"
    for name in ["callback-result", "callback-allocator"]:
        source = Path(f"tests/programs/{name}.alu").read_text()
        path.write_text(source)
        code = compile_with(current, "dump-c", path)
        output = compile_with(current, "run", path)
        assert output == (b"line\nline\n" if name == "callback-result" else b"one two\n")
        print(name, len(code), "C bytes", output)
        exe = Path(tmp) / "writer"
        assert native(code, exe) == output
        if len(sys.argv) == 3:
            explicit = compile_with(sys.argv[2], "dump-c", path)
            assert compile_with(sys.argv[2], "run", path) == output
        path.write_text(source.replace(": NoRaise", ""))
        missing = subprocess.run([current, "check", path], capture_output=True)
        assert missing.returncode == 2 and b"E: NoRaise" in missing.stderr
        if len(sys.argv) >= 2:
            previous = compile_with(sys.argv[1], "dump-c", path)
            print("87baba0", len(previous), "C bytes", "identical C", previous == code)
            assert output == compile_with(sys.argv[1], "run", path) == native(previous, exe)
            print("identical output, identical current assembly", assembly(code) == assembly(previous))
            if len(sys.argv) == 3:
                # The original pair uses the same Result layout.
                assert explicit == previous
                assert assembly(explicit) == assembly(previous)
                print("identical C and optimized assembly at 87baba0 and 7abf47a")
