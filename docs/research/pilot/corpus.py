"""Compare run and build on every standalone pilot fixture."""

import os
import subprocess as sp
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[3]
ALU = ROOT / "target/release/alunan"
CASES = [
    ([], b""),
    ([b"ark"], b"quiet\nbark\0\xff\r\nark"),
    ([b"x", b"y"], b"\n"),
    ([b"\xff"], b"\xff\n"),
]


def run(args, data=b"", executable=None):
    result = sp.run(args, executable=executable, input=data, capture_output=True, timeout=30)
    if result.returncode < 0 or result.returncode == 101 and b"panicked at" in result.stderr:
        raise AssertionError((args, result.returncode, result.stderr))
    return result.returncode, result.stdout, result.stderr


def compare(path, exe, reason):
    check = run([ALU, "check", path])
    dump = run([ALU, "dump-c", path])
    build = run([ALU, "build", path, "-o", exe])
    if reason is not None:
        if check[0] != 2 or not check[2].startswith(f"error: {reason}\n".encode()):
            raise AssertionError((path, reason, check))
        if exe.exists() or not (check == dump == build == run([ALU, "run", path, "ark"])):
            raise AssertionError((path, check, dump, build))
        return "rejected"
    hints = all(line.startswith((b"hint: ", b"  declared needs ", b"  required by ", b"  unused "))
                for line in check[2].splitlines())
    if check[:2] != (0, b"") or not hints or dump[0] != 0:
        raise AssertionError((path, check, dump[2]))
    explain = run([ALU, "explain", "--host", path])
    if explain[0] != 0 or not explain[1].startswith(b"entry main\n"):
        raise AssertionError((path, explain))
    if build != (0, b"", b""):
        raise AssertionError((path, build))
    for args, data in CASES:
        reference = run([ALU, "run", path, *args], data)
        # Alunan exposes argv[0]. Give the executable the same name as the source.
        native = run([path, *args], data, executable=exe)
        if reference != native:
            raise AssertionError((path, args, data, reference, native))
    exe.unlink()
    return "executed"


def main():
    os.chdir(ROOT)
    counts = Counter()
    manifest = Path("tests/programs/rejections.txt")
    rejected = {}
    for line in manifest.read_text().splitlines():
        name, reason = line.split(" ", 1)
        rejected[manifest.parent / name] = reason
    with TemporaryDirectory() as home:
        os.environ["HOME"] = home
        for directory in ["examples", "tests/programs"]:
            for path in sorted(Path(directory).glob("*.alu")):
                outcome = compare(path, Path(home) / "program", rejected.pop(path, None))
                print(path, outcome)
                counts[outcome] += 1
    if rejected:
        raise AssertionError(f"missing sources: {list(rejected)}")
    print(dict(counts), counts["executed"] * len(CASES), "execution comparisons")


if __name__ == "__main__":
    main()
