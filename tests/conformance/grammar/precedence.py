import os
import subprocess
from pathlib import Path


def precedence(alunan):
    fixture = Path(__file__).resolve().with_suffix(".alu")
    # The core::fmt import would make alunan run invoke the native toolchain.
    formatter = (fixture.parents[3] / "src/library/formatInto.alu").read_text()
    source = fixture.read_text().replace("use core::fmt::formatInto;", formatter.removeprefix("pub "))
    grouped = source.replace("/ 2 * trace(4)", "/ (2 * trace(4))")
    path = Path("case.alu")
    for name, program, expected in [
        ("original", source, b"20\n9\n4\n14\nselected\n"),
        ("grouped", grouped, b"20\n9\n4\n13\n10\n12\n"),
    ]:
        path.write_text(program)
        for command, env, stdout in [
            ([alunan, "check", path], None, b""),
            ([alunan, "run", path], {**os.environ, "PATH": ""}, expected),
            ([alunan, "build", path, "-o", name], None, b""),
            ([f"./{name}"], None, expected),
        ]:
            result = subprocess.run(command, input=b"", capture_output=True, env=env, timeout=120)
            if (result.returncode, result.stdout, result.stderr) != (0, stdout, b""):
                raise AssertionError((name, stdout, result))
        print(f"precedence {name} interpreter and native exited 0 with {expected!r}")
