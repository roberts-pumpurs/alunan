"""Run from the repo root. Optionally pass the compiler at 87baba0."""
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


# Compare the two real compilers on the same calls, including a handler
# that borrows storage. The former syntax omits just the new bound.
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
        path.write_text(source.replace(": NoRaise", ""))
        missing = subprocess.run([current, "check", path], capture_output=True)
        assert missing.returncode == 2 and b"E: NoRaise" in missing.stderr
        if len(sys.argv) == 2:
            assert code == compile_with(sys.argv[1], "dump-c", path)
            assert output == compile_with(sys.argv[1], "run", path)
            print("identical C and interpreter output at 87baba0")
