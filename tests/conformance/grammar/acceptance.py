import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


def acceptance(alunan):
    seed = (ROOT / "examples/line.alu").read_text(encoding="utf-8")
    path = Path("line.alu")

    def run(*args):
        return subprocess.run([alunan, *args, path], input=b"", capture_output=True, timeout=120)

    def check(source, *messages):
        data = "// café\n    ".encode()
        diagnostics = []
        rest = source
        for message in messages:
            before, marked = rest.split("«", 1)
            token, rest = marked.split("»", 1)
            data += before.encode()
            start = len(data)
            data += token.encode()
            diagnostics.append(dict(path=str(path), start=start, end=len(data),
                                    message=message, related=[]))
        data += rest.encode()
        path.write_bytes(data)

        result = run("check", "--json")
        if result.returncode != (1 if messages else 0) or result.stderr:
            raise AssertionError((source, result))
        report = json.loads(result.stdout)
        if report != {"version": 1, "diagnostics": diagnostics}:
            raise AssertionError((source, diagnostics, report))

        fmt = run("fmt")
        if fmt.returncode != (2 if messages else 0) or fmt.stdout or (not messages and fmt.stderr):
            raise AssertionError((source, fmt))
        errors = [line for line in fmt.stderr.decode().splitlines() if line.startswith("error:")]
        if errors != [f"error: {message}" for message in messages]:
            raise AssertionError((source, fmt))
        expected = data if messages else ("// café\n" + source).encode()
        actual = path.read_bytes()
        if actual != expected:
            raise AssertionError((expected, actual))

    def edit(original, replacement, *messages):
        before, after = seed.split(original)
        check(before + replacement + after, *messages)

    check(seed)
    argument_error = "expected `)` or `,` in argument list"
    for pair in ("visit(pattern: Bytes, line: Bytes)", "report(line, pattern)"):
        edit(pair, pair.replace(")", ",)"))
        edit(pair, pair.replace(",", ",«,»"), argument_error)
    edit("pattern: Bytes, line: Bytes", "pattern: Bytes «line»: Bytes", argument_error)
    edit("report(line, pattern)", "report(line «pattern»)", argument_error)
    edit("line: Bytes) -> Result", "line: Bytes) «Result»", "expected `->`")
    edit("fn main<A>", "fn main<A,«>»", "expected an expression")
    edit("Result<Unit, WriteError>;", "Result<Unit, WriteError,«>»;", "expected an expression")
    edit(
        "Free<A> {\n    if",
        "Free<A>«,» {\n    if",
        "remove the trailing comma after the last effect in `needs`",
    )

    edit("    2\n}", "    return 2;\n}")
    edit("    2\n}", "    return 2«» // café\n}", "expected `;` after the statement")
    edit("    2\n}\n", "    2«»", "expected `}` to close the block")
    edit("argv[1]", "if true { argv[1] } else { argv[1] }")
    edit("argv[1]", "if true { argv[1] }«»", "expected `else` after the value branch")
    edit("report(line, pattern)", "report(«if» true { line } else { line }, pattern)", argument_error)
    edit("argv[1]", "match true { true => argv[1], false => argv[1] }")
    edit("argv[1]", "«{» argv[1] }", "expected an expression")
    edit("argv[1]", "argv[1 + 0 * 2]")
    edit("argv[1]", "argv[1 + «]»", "expected an expression")
    edit("argv[1]", "argv[-«argv».len()]", "expected an expression")
    edit("argv[1]", "argv[1 «☃»]", "unsupported character `☃`")

    edit("Ok(true) => 0", "Ok(true) => { let n: Int = 0; n }")
    edit("Ok(true) => 0", "Ok(true) => { let n = «;» let m = «;» 0 }",
         "expected an expression", "expected an expression")
    edit("Ok(true) => 0", "Ok(true) «->» 0", "expected `=>`")
    edit("Ok(true) => 0", "Ok(true«,») => 0", "expected `)`")
    edit("Ok(true) => 0", "Ok(Ok«(»true)) => 0", argument_error)
    edit("Err(_: ReadError)", "Err(error: ReadError)")
    edit("Err(_: ReadError)", "Err(_ «ReadError»)", argument_error)
    edit('fail(b"out of memory"),', 'fail(b"out of memory")')
    edit("0,\n        Ok(false)", "0\n        «Ok»(false)", "expected an expression")
    edit("Ok(true) => 0,", "Ok(true) => 0,«,»", "expected an expression")
