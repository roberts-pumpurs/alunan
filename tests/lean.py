"""Run from the repository root with Lean 4.36.0 and a debug alunan build."""

import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
ALUNAN = ROOT / "target/debug/alunan"
LIB = ROOT / "verification"


def execute(*command, cwd=ROOT, status=0):
    proc = subprocess.run(command, cwd=cwd, text=True, capture_output=True)
    if proc.returncode != status:
        raise RuntimeError(f"{command} returned {proc.returncode}, expected {status}\n"
                           f"{proc.stdout}{proc.stderr}")
    return proc.stdout


def export(item, *args, cwd=ROOT):
    return execute(ALUNAN, "dump-lean", "--item", item, *args, cwd=cwd)


def prove(data, cases, work):
    file = work / "Subject.lean"
    file.write_text(data + "".join(
        f"example : Subject.program.run 256 [{args}] = some (.returned ({value})) "
        ":= by decide +kernel\n" for args, value in cases))
    execute("lean", file, cwd=work)


def must_fail(data, work):
    file = work / "Mutation.lean"
    file.write_text(data)
    if "is false" not in execute("lean", file, cwd=work, status=1):
        raise AssertionError("expected Lean to disprove the mutated claim")


def exercise(source, item, cases, work, subject=None):
    file = work / "probe.alu"
    binary = work / "probe"
    # Report the first wrong result through the same command in both engines.
    checks = "".join(f"    if {item}({args}) != {want} {{ return {i}; }}\n"
                     for i, (args, want, _, _) in enumerate(cases, 1))
    file.write_text(source + "\nfn main() -> Int {\n" + checks + "    0\n}\n")
    execute(ALUNAN, "run", file)
    execute(ALUNAN, "build", file, "-o", binary)
    execute(binary)
    data = export(item, file)
    if subject:
        def graph(s):
            return next(line for line in s.splitlines() if line.startswith("-- graph "))
        if graph(subject) != graph(data):
            raise AssertionError(f"{item} changed when compiled in isolation")
        data = subject
    prove(data, [(args, want) for _, _, args, want in cases], work)
    return data


def main(work):
    os.environ["LEAN_PATH"] = str(work)
    if "version 4.36.0," not in execute("lean", "--version"):
        raise RuntimeError("select leanprover/lean4:v4.36.0")
    execute("lean", "-o", work / "Alunan.olean", "Alunan.lean", cwd=LIB)
    execute("lean", "Checks.lean", cwd=LIB)
    exercise("fn yes() -> Bool { true }", "yes", [("", "true", "", ".scalar .bool 1")], work)
    branch = exercise("fn less(x: u8) -> Bool { if x < 42u8 { return true; } false }",
                      "less", [("41u8", "true", ".scalar .u8 41", ".scalar .bool 1"),
                               ("42u8", "false", ".scalar .u8 42", ".scalar .bool 0")], work)
    must_fail(branch.replace(".branch 2 1 2", ".branch 2 1 99"), work)
    exercise(r'fn last() -> u8 { b"\x00\xff"[1] }', "last",
             [("", "255u8", "", ".scalar .u8 255")], work)
    exercise("fn wrap(x: u32) -> u32 { wrappingAdd(x, 1u32) }", "wrap",
             [("4294967295u32", "0u32", ".scalar .u32 4294967295", ".scalar .u32 0")], work)
    increment = "fn next(x: usize) -> usize { wrappingAdd(x, 1) }"
    exercise(increment, "next",
             [("4294967295", "4294967296", ".scalar .usize 4294967295",
               ".scalar .usize 4294967296")], work)
    (work / "wasm.alu").write_text(increment)
    wasm = export("next", work / "wasm.alu", "--target", "wasm32-wasip2")
    prove(wasm, [(".scalar .usize 4294967295", ".scalar .usize 0")], work)

    for file, item, cases in [
        ("websocket/src/handshake.alu", "validVersion",
         [(("",), False), (("0",), True), (("01",), False), (("13",), True),
          (("2x",), False), (("255",), True), (("256",), False), (("1000",), False)]),
        ("line.alu", "matches",
         [(("", ""), True), (("abc", "bc"), True), (("a", "ab"), False),
          (("aba", "bb"), False)]),
    ]:
        path = ROOT / "examples" / file
        original = (export("handshake.alu::validVersion", "--bin", "server", "--locked",
                           cwd=ROOT / "examples/websocket") if item == "validVersion"
                    else export(item, path))
        text = path.read_text()
        start = text.index(f"fn {item}(")
        function = text[start:text.index("\n}", start) + 2]
        exercise(function, item, [
            (", ".join(f'b"{s}"' for s in args), str(want).lower(),
             ", ".join(f".bytes {list(s.encode())}" for s in args),
             f".scalar .bool {int(want)}") for args, want in cases], work, original)
        if item == "validVersion":
            proof = (work / "Subject.lean").read_text()
            (work / "Subject.lean").write_text(original)
            execute("lean", "-o", "Subject.olean", "Subject.lean", cwd=work)
            print(execute("lean", "Version.lean", cwd=LIB).strip())
            must_fail(proof.replace(".binary .le ", ".binary .lt "), work)
    print("Lean, interpreter and native code agree on 18 cases. "
          "The wasm32 width check passed. Lean rejected both mutations.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
