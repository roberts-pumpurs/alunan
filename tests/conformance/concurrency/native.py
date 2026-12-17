import os
import subprocess
import sys
from pathlib import Path

LIBRARY = Path(__file__).resolve().parents[2] / "library"


def build_probe(alunan, source, name):
    Path("workers.alu").write_text(source)
    code = subprocess.run([alunan, "dump-c", "workers.alu"], check=True,
                          stdout=subprocess.PIPE, timeout=120)
    Path("workers.c").write_bytes(code.stdout)
    cc = ["zig", "cc"] if sys.platform == "linux" else ["cc"]
    subprocess.run([*cc, "-std=c11", "-include", LIBRARY / "split-workers.c",
                    "workers.c", "-o", name], check=True, timeout=120)


def native(alunan):
    source = (LIBRARY / "cut-workers.alu").read_text()
    write = "discard Stdout.write(&data[0..data.len()]);"
    mutant = source.replace(write, write + "\n    if data.len() > 0 { data[0] = b'X'; }")
    if mutant == source:
        raise AssertionError("expected the worker to write its slice")
    build_probe(alunan, source, "original")
    build_probe(alunan, mutant, "mutant")

    env = os.environ.copy()
    for key in ("ALUNAN_THREADS", "ONE_CPU", "CANCEL", "FAIL_SECOND", "FAIL_THIRD",
                "FAIL_JOIN", "FAIL_TABLE"):
        env.pop(key, None)
    granted = {"ALUNAN_THREADS": "all"}
    joined = b"at+++wwwjjjdpr"
    for program, settings, status, parent, trace in [
        ("original", {}, 2, b"", b""),
        ("original", dict(granted, ONE_CPU="1"), 2, b"a|bb|ccc|", b"apr"),
        ("original", dict(granted, FAIL_THIRD="1"), 2, b"a|bb|ccc|", b"at++jjdpr"),
        ("original", dict(granted, FAIL_JOIN="1"), 86, b"", b"at+++wwwjjf"),
        ("original", dict(granted, CANCEL="1"), 9, b"A|BB|CCC|", joined),
        ("original", granted, 17, b"A|BB|CCC|", joined),
        ("mutant", granted, 17, b"X|XB|XCC|", joined),
    ]:
        result = subprocess.run([f"./{program}"], input=b"12345", env={**env, **settings},
                                capture_output=True, timeout=120, check=False)
        expected = status, parent, trace
        if (result.returncode, result.stdout, result.stderr) != expected:
            raise AssertionError((settings, expected, result))
        print(f"workers {program} {settings} exit {status}, parent {parent!r}, trace {trace!r}")
