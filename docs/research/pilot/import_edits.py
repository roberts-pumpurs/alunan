"""Replay the two independent cross-file edits or score new first attempts."""

import os
import shutil
import subprocess as sp
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ALU = ROOT / "target/debug/alunan"
FIXTURES = ROOT / "tests/programs"
EDITS = {"support/rules.alu", "support/partition.alu", "support/database.alu", "finish-recovery.alu"}


def expect(command, status=0, output=b"", source=b""):
    result = sp.run(command, input=source, capture_output=True)
    if (result.returncode, result.stdout, result.stderr) != (status, output, b""):
        raise AssertionError((command, result.returncode, result.stdout, result.stderr))


def run(path, cases, count=False):
    exe = path.with_suffix(".bin")
    expect([ALU, "check", path])
    expect([ALU, "build", path, "-o", exe])
    if count:
        code = sp.check_output([ALU, "dump-c", path])
        host = (ROOT / "tests/native_host.c").read_bytes()
        probe = path.with_suffix(".probe")
        expect(["xcrun", "clang", "-std=c11", "-fsanitize=address,undefined",
                "-fno-sanitize-recover=all", "-x", "c", "-", "-o", probe],
               source=b"#define main run_program\n" + code + b"\n" + host)
    for args, status, output in cases:
        expect([ALU, "run", path, *args], status, output)
        expect([exe, *args], status, output)
        if count:
            for failure, code in [("0", status), ("1", 1)]:
                expect([probe, "8", failure, "0", "0", "1", "0", "--", *args], code)


def score(work):
    run(work / "source-import.alu", [
        (["ark"], 0, b"ark\n"), (["Ark"], 0, b"Ark\n"),
        ([""], 1, b""), (["bA"], 1, b""), ([], 1, b""),
    ])
    split = work / "split-result-import.alu"
    run(split, [([], 0, b"abcd\n<Abcde!>\n")])
    source = split.read_text()
    for mid, output in [(0, b"\nabcdef\n"), (6, b"abcdef\n\n")]:
        prefix = source.split("    left[1]")[0].replace("1..7], 2", f"1..7], {mid}")
        split.write_text(prefix + """    discard Stdout.line(&left[0..left.len()]);
    discard Stdout.line(&right[0..right.len()]);
    0
}
""")
        run(split, [([], 0, output)])

    close = work / "finish-recovery.alu"
    run(close, [(["x"] * n, code, b"") for n, code in enumerate([0, 2, 3, 12])], True)
    library = work / "support/database.alu"
    source = library.read_text()
    library.write_text(source.replace('b"data"', 'b"abc"'))
    run(close, [(["x"] * 3, 8, b"")], True)
    # Force the overflow branch without allocating a machine-sized buffer.
    if "let size = data.len();" not in source:
        raise ValueError("adapt the overflow probe to this reader's size binding")
    library.write_text(source.replace("let size = data.len();", "let size = 18446744073709551615;"))
    close.write_text(close.read_text().replace("number == 7", "number == 18446744073709551615"))
    run(close, [(["x"] * 3, 12, b"")], True)


def attempt(submission):
    with TemporaryDirectory() as temp:
        work = Path(temp)
        os.environ["HOME"] = temp
        for name in EDITS | {"source-import.alu", "support/output.alu", "split-result-import.alu"}:
            (work / name).parent.mkdir(exist_ok=True)
            shutil.copyfile(FIXTURES / name, work / name)
        if submission.is_dir():
            changed = {str(f.relative_to(submission)) for f in submission.rglob("*.alu")}
            if changed != EDITS:
                raise ValueError(changed)
            for name in changed:
                shutil.copyfile(submission / name, work / name)
        else:
            sp.run(["patch", "-p0", "-i", submission], cwd=work, check=True)
        score(work)
        print(submission.name, "3/3 passed")


if __name__ == "__main__":
    for path in sys.argv[1:] or [HERE / "import-one.patch", HERE / "import-two.patch"]:
        attempt(Path(path).resolve())
