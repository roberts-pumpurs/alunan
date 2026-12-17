import os
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def exits(alunan):
    preview = (HERE / "exits/preview.alu").read_text()
    csv = (ROOT / "examples/document-records/src/csv.alu").read_text()
    formatter = (ROOT / "src/library/formatInto.alu").read_text()
    # A core::fmt import selects native execution. Keep both runs on the same standalone source.
    helpers = csv.replace("use core::fmt::formatInto;", formatter).replace("pub ", "")
    mutant = preview.replace("[0u8; 6]", "[0u8; 7]")
    if mutant == preview:
        raise AssertionError("expected a six-byte row buffer")

    for name, caller, rows, rejected in [
        ("original", preview, b"1,ok\n", b"abc\n"),
        ("mutant", mutant, b"1,ok\n2,abc\n", b"long\n"),
    ]:
        Path("preview.alu").write_text(caller + "\n" + helpers)
        subprocess.run([alunan, "build", "preview.alu", "-o", name], check=True, timeout=120)
        for args, expected in [
            (["ok", "x"], (0, b"1,ok\n2,x\ndone\n", b"")),
            (["ok", "abc", "long", "x"], (1, rows, rejected)),
        ]:
            for command, env in [
                ([alunan, "run", "preview.alu", "--"], {**os.environ, "PATH": ""}),
                ([f"./{name}"], None),
            ]:
                result = subprocess.run([*command, *args], input=b"", capture_output=True,
                                        env=env, timeout=120, check=False)
                if (result.returncode, result.stdout, result.stderr) != expected:
                    raise AssertionError((name, expected, result))
            print(f"preview {name} {args} interpreter and native {expected!r}")
