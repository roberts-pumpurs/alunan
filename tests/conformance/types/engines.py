from pathlib import Path

from conformance.run import execute
from check import check

HERE = Path(__file__).resolve().parent


def behavior():
    paths = (HERE.parents[2] / "examples/search/src/paths.alu").read_text()
    start = paths.index("fn before(")
    before = paths[start:paths.index("\n}", start) + 2]
    check(before)
    check(before.replace("let a =", "let a: usize ="), ("left[i]", "expected usize, found u8"))
    caller = (HERE / "paths.alu").read_text()
    program = Path("paths.alu")
    program.write_text(caller + "\n" + before)
    execute("paths", b"src/\x7f\nsrc/a/f\n", program)

    reversed_order = before.replace("return a < b;", "return a > b;")
    program.write_text(caller + "\n" + reversed_order)
    execute("reversed", b"src/\x80\nsrc/a/f\n", program)
