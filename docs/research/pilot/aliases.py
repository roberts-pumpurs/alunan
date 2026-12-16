"""Compare complete compiler invocations on the same saved declarations."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path
from statistics import median
from time import perf_counter_ns


def chain(n):
    types = [f"type View{i} = View{i+1};" for i in range(n)]
    effects = [f"effects Print{i} = Print{i+1};" for i in range(n)]
    return "\n".join(types + effects + [
        f"type View{n} = Bytes;",
        f"effects Print{n} = Stdout;",
        "fn emit(x: View0) -> Unit needs Print0 { discard Stdout.line(x); }",
        'fn main(args: &[Bytes]) -> Int needs Stdout { emit(b"ok"); 0 }',
    ])


def compare(compilers, directory):
    source = directory / "program.alu"
    env = dict(os.environ, HOME=str(directory))
    for label, code in [
        ("type errors", Path("tests/programs/alias-errors.alu").read_text()),
        ("effect errors", Path("tests/programs/effect-alias-errors.alu").read_text()),
        ("200 aliases", chain(100)),
        ("10000 aliases", chain(5000)),
    ]:
        source.write_text(code)
        times = {compiler: [] for compiler in compilers}
        counts = {}
        for i in range(12):
            for compiler in compilers[::(-1 if i % 2 else 1)]:
                start = perf_counter_ns()
                result = subprocess.run([compiler, "run", source], capture_output=True, env=env)
                elapsed = (perf_counter_ns() - start) / 1e6
                messages = result.stderr.count(b"error: ")
                if label.endswith("errors"):
                    assert result.returncode == 2 and messages and not result.stdout, result
                else:
                    assert (result.returncode, result.stdout, result.stderr) == (0, b"ok\n", b""), result
                assert counts.setdefault(compiler, messages) == messages
                if i >= 2:
                    times[compiler].append(elapsed)
        for compiler in compilers:
            print(label, compiler, counts[compiler], "errors", round(median(times[compiler]), 2), "ms")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        compare(sys.argv[1:] or ["target/release/alunan"], Path(tmp))
