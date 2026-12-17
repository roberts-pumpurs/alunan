"""Run with ALUNAN set to the absolute path of the compiler."""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ALUNAN = os.environ.get("ALUNAN", "")
SUM = "cannot prove the sum fits usize"
CONVERSION = "cannot prove the `toInt` argument fits Int"


def invoke(*command, status=0, env=None):
    result = subprocess.run(command, input=b"", capture_output=True, timeout=120, env=env, check=False)
    if result.returncode != status or result.stderr:
        raise AssertionError(result)
    return result.stdout


def check(source, error=None, target=None):
    data = f"// café\n{source}\n".encode()
    Path("case.alu").write_bytes(data)
    expected = []
    if error:
        expression, message = error
        token = expression.encode()
        start = data.index(token)
        expected.append(("case.alu", start, start + len(token), message))
    flags = ["--target", target] if target else []
    output = invoke(ALUNAN, "check", "--json", *flags, "case.alu", status=1 if error else 0)
    report = json.loads(output)
    actual = [(d["path"], d["start"], d["end"], d["message"]) for d in report["diagnostics"]]
    if report["version"] != 1 or actual != expected:
        raise AssertionError((target, source, expected, report))


def diagnostics():
    check("fn add(x: Int) -> Int { x + 1 }", ("x + 1", "operator does not accept Int"))
    check("fn byte(x: u8) -> u8 { x * 1u8 / 1u8 % 2u8 }")
    for op in ("+", "-"):
        expr = f"x {op} 1u8"
        check(f"fn byte(x: u8) -> u8 {{ {expr} }}", (expr, "operator does not accept u8"))
    check("fn add(x: usize) -> usize { x + }", ("}", "expected an expression"))
    check("fn add(x: usize) -> usize { x + 1 - 1 }", ("x + 1", SUM))
    check("fn sub(x: usize) -> usize { x - 1 }",
          ("x - 1", "cannot prove the subtraction stays nonnegative"))
    check("fn convert(x: usize) -> Int { toInt(x) }", ("toInt(x)", CONVERSION))
    check("fn small(n: usize) -> Bool { n <= 255 && toInt(n) < 8 }")
    check("fn small(n: usize) -> Bool { toInt(n) < 8 && n <= 255 }", ("toInt(n)", CONVERSION))
    check("fn smallOrLarge(n: usize) -> Bool { n > 255 || toInt(n) < 8 }")
    check("fn smallOrLarge(n: usize) -> Bool { toInt(n) < 8 || n > 255 }", ("toInt(n)", CONVERSION))
    check("fn zero(b: Bytes, i: usize) -> Bool { i < b.len() && b[i] == 0u8 }")
    check("fn zero(b: Bytes, i: usize) -> Bool { b[i] == 0u8 && i < b.len() }",
          ("b[i]", "cannot prove the byte index is below the slice length"))

    for target, bits in [(None, 64), ("wasm32-wasip2", 32), ("wasm32-wasip3", 32)]:
        signed = 2 ** (bits - 1) - 1
        unsigned = 2 ** bits - 1
        check(f"fn last() -> Int {{ toInt({signed}) }}", target=target)
        check(f"fn over() -> Int {{ toInt({signed + 1}) }}",
              (f"toInt({signed + 1})", CONVERSION), target)
        check(f"fn last() -> usize {{ {unsigned - 1} + 1 }}", target=target)
        check(f"fn over() -> usize {{ {unsigned} + 1 }}", (f"{unsigned} + 1", SUM), target)
        product = ("65536 * 65536", "cannot prove the product fits usize")
        check("fn product() -> usize { 65536 * 65536 * 0 }", product if bits == 32 else None, target)
        print(f"{target or 'host'} checked {bits}-bit Int and usize")


def execute(name, expected, source=None):
    # Modular Stdout selects native execution. Exercise the same source
    # with the current task helper in a standalone interpreter input.
    standalone = source
    if source is None:
        tasks = (HERE.parents[1] / "examples/tasks/src/lib.alu").read_text()
        start = tasks.index("pub fn exitStatus(") + len("pub ")
        helper = tasks[start:tasks.index("\n}", start) + 2]
        program = Path("src/main.alu").read_text()
        standalone = Path("status.alu")
        standalone.write_text(program.replace("use tasks::exitStatus;", helper))
        if invoke(ALUNAN, "run") != expected:
            raise AssertionError(f"{name} package run disagrees")
    interpreted = invoke(ALUNAN, "run", standalone, env={**os.environ, "PATH": ""})
    invoke(ALUNAN, "build", source or "--locked", "-o", name)
    native = invoke(f"./{name}")
    if interpreted != expected or native != expected:
        raise AssertionError((name, expected, interpreted, native))
    print(f"{name} interpreter and native exited 0 with {expected!r}")


def main():
    if not os.path.isabs(ALUNAN):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    with tempfile.TemporaryDirectory(dir=HERE) as work:
        os.chdir(work)
        os.environ.update(HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                          CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                          ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
        diagnostics()
        execute("order", b"A\nB\nC\n", HERE.parents[1] / "docs/reference/order.alu")
        shutil.copyfile(HERE / "status/alunan.toml", "alunan.toml")
        shutil.copytree(HERE / "status/src", "src")
        main_file = Path("src/main.alu")
        execute("original", b"last\nnext\noverflow\nand\nkept\ndone\n")
        source = main_file.read_text()
        main_file.write_text(source.replace("exitStatus(255)", "exitStatus(256)"))
        execute("mutant", b"last\nnext\noverflow\nor\ndone\n")
        os.chdir(HERE)


if __name__ == "__main__":
    main()
