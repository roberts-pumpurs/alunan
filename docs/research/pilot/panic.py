"""Compare three levels of Panic and Result propagation on arm64 macOS."""

from pathlib import Path
import subprocess as sp
import tempfile


def measure(name, directory):
    source = Path("tests/programs") / f"{name}-depth.alu"
    compiler = "target/release/alunan"
    # Use the same executable name so the linker's signature has the same size.
    binary = directory / "validator"
    sp.run([compiler, "build", source, "-o", binary], check=True)
    for count, status in enumerate([1, 2, 3, 0]):
        args = ["x"] * count
        for cmd in [[compiler, "run", source], [binary]]:
            result = sp.run([*cmd, *args], capture_output=True)
            if (result.returncode, result.stdout, result.stderr) != (status, b"", b""):
                raise SystemExit(f"unexpected outcome {result}")
    c = sp.check_output([compiler, "dump-c", source], text=True)
    functions = c[c.index("// length at line"):]
    dump = sp.check_output(["xcrun", "otool", "-t", binary], text=True)
    words = [word for line in dump.splitlines()[2:] for word in line.split()[1:]]
    print(name, "source bytes", source.stat().st_size, "C branches", functions.count("if ("),
          "tag forwards", functions.count(".error != OK"), "text bytes", 4 * len(words),
          "executable bytes", binary.stat().st_size)
    return words


with tempfile.TemporaryDirectory() as work:
    panic = measure("panic", Path(work))
    result = measure("result", Path(work))
    print("identical __text", panic == result)
