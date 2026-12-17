"""Run python3 -B scripts/language-audit/compiler.py COMPILER in the checkout."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "editors"))
import diagnostics


class Case(NamedTuple):
    name: str
    source: str
    stdout: bytes = b""
    error: str = ""
    syntax_error: bool = False
    compare_c: bool = False


def edit(source, before, after):
    if source.count(before) != 1:
        raise ValueError(f"expected exactly one {before!r}")
    return source.replace(before, after)


def spellings():
    programs = ROOT / "tests/programs"
    mixed = (programs / "mixed-fields.alu").read_text()
    permissions = (programs / "permission-aliases.alu").read_text()
    named = (programs / "named-lifetimes.alu").read_text()
    yield Case("named", named, b"ax\n")
    yield Case("mixed-contract", edit(named, "Option<&'buf [u8]>", "Option<&'buf [u8]> from self.buffer"),
               error="choose one return lifetime spelling")
    explicit = edit(named, "longest<'a>(left: &'a [u8], right: &'a [u8]) -> &'a [u8]",
                    "longest(left: &[u8], right: &[u8]) -> &[u8] from { left, right }")
    explicit = edit(explicit, "scan<'buf>(self only { &pattern, &'buf buffer, &mut count }) -> Option<&'buf [u8]>",
                    "scan(self only { &pattern, &buffer, &mut count }) -> Option<&[u8] from self.buffer>")
    for name, source, field, output in [
        ("incremental", explicit, "self.buffer", b"ax\n"),
        ("mixed-fields", mixed, "self.buffer", b"aa\naa\naa\n"),
        ("permission-aliases", permissions, "state.buffer", b"ax\n"),
    ]:
        outer = edit(source, f"Option<&[u8] from {field}>", f"Option<&[u8]> from {field}")
        for style, text in [("inner", source), ("outer", outer)]:
            yield Case(f"{name}-{style}", text, output)
            if name == "permission-aliases":
                conflict = edit(text, "data[0] = b'z';", """let tag = "é🌊"; data[2] = b'z';""")
                yield Case(f"loan-{style}", conflict.replace("\n", "\r\n"),
                           error="exclusive access would invalidate borrowed bytes")


def excerpt(path, first, stop="\n}"):
    source = (ROOT / "examples" / path).read_text()
    start = source.index(first)
    end = source.index(stop, start)
    return source[start:end + len(stop)] + "\n"


def lists():
    source = (ROOT / "examples/issue-http/src/header.alu").read_text() + """
use std::io::{Stdout, writeAll};

fn send(status: Status) -> Bool needs Stdout, Stall {
    let mut dst = [0u8; 128];
    let result = header(status, 42, &mut dst);
    match move result {
        Ok(n) => match writeAll(&dst[0..n]) { Ok(_) => true, Err(_) => false },
        Err(_) => false,
    }
}

fn main() -> Int needs Stdout, Stall {
    if send(Status.Created) && send(Status.Bad) { return 0; }
    1
}
"""
    output = b"".join(
        b"HTTP/1.1 " + status + b"\r\nContent-Type: application/json\r\nContent-Length: 42\r\nConnection: close\r\n\r\n"
        for status in (b"201 Created", b"400 Bad Request")
    )
    variants = "Ok, Created, Bad"
    last = r'Status.Bad => b"HTTP/1.1 400 Bad Request\r\n",'
    for name, text in [("plain", source), ("trailing", edit(source, variants, variants + ","))]:
        yield Case(f"header-{name}-trailing", text, output, compare_c=True)
        yield Case(f"header-{name}-plain", edit(text, last, last[:-1]), output, compare_c=True)

    arms = source[source.index("Status.Ok =>"):source.index(last) + len(last)]
    yield Case("empty-enum", edit(source, variants, ""), error="an enum needs at least one variant")
    yield Case("empty-match", edit(source, arms, ""), error="missing match arm for Status.Ok")
    yield Case("missing-arm", edit(source, last, ""), error="missing match arm for Status.Bad")
    yield Case("duplicate-variant", edit(source, variants, "Ok, Created, Created"),
               error="duplicate variant Status.Created")
    yield Case("missing-comma", edit(source, variants, "Ok, Created Bad"),
               error="expected an expression", syntax_error=True)
    yield Case("double-comma", edit(source, last, last + ","),
               error="expected an expression", syntax_error=True)
    yield Case("header-effect", edit(source, "-> Int needs Stdout, Stall", "-> Int"),
               error="send requires Stdout")
    yield Case("header-move", edit(source, "match move result", "discard move result;\n    match move result"),
               error="use of a moved result")


def waves():
    search = "use core::bytes::find;\nuse std::io::Stdout;\n"
    search += excerpt("byte-fields/src/lib.alu", "pub fn fieldEnd").removeprefix("pub ")
    search += excerpt("search/src/scanner.alu", "pub struct Pieces", "\n    }\n}")
    search += r"""
fn main() -> Int needs Stdout {
    let mut parts = pieces(b"ab\ncd");
    let Some(first) = parts.next() else { return 1; };
    discard Stdout.line(first);
    let Some(second) = parts.next() else { return 2; };
    discard Stdout.line(second);
    0
}
"""
    yield Case("search", search, b"ab\n\ncd\n")
    yield Case("search-inner", edit(search, "Option<Bytes> from self", "Option<Bytes from self>"),
               b"ab\n\ncd\n")
    yield Case("search-authority", edit(search, " needs Stdout", ""),
               error="Stdout.line requires Stdout")
    yield Case("search-pattern", edit(search, "Some(first)", "Some(mut first)"),
               error="let-else requires one immutable name", syntax_error=True)

    tasks = excerpt("tasks/src/lib.alu", "pub fn exitStatus") + """
fn main() -> Int {
    if exitStatus(255) == 255 && exitStatus(256) == 2 { 0 } else { 1 }
}
"""
    yield Case("tasks", tasks)
    yield Case("tasks-conversion", edit(tasks, "if status <= 255 { toInt(status) } else { 2 }", "toInt(status)"),
               error="cannot prove the `toInt` argument fits Int")

    csv = "use core::bytes::equal;\n" + (ROOT / "examples/document-records/src/csv.alu").read_text() + r"""
fn main() -> Int {
    let mut out = [b'!'; 5];
    match csvRow(10, b"", &mut out[0..4]) {
        Err(CsvError.Full) => {},
        Ok(_) => { return 1; },
    };
    if !equal(&out[0..5], b"!!!!!") { return 2; }
    let Ok(n) = csvRow(10, b"", &mut out) else { return 3; };
    if n == 5 && equal(&out[0..5], b"10,\r\n") { 0 } else { 4 }
}
"""
    yield Case("csv", csv)
    yield Case("csv-forward", edit(csv, "quotes]) else", "quotes])? else"),
               error="`?` forwards the error before let-else can match it")

    store = excerpt("store-log/src/decode.alu", "fn readShort") + """
fn main() -> Int { if readShort(b"AB") == 16706 { 0 } else { 1 } }
"""
    yield Case("store", store)
    yield Case("store-size", edit(store, 'b"AB"', 'b"A"'), error="cannot prove the required count bound")

    issue = "use core::fmt::formatInto;\n"
    issue += excerpt("issue-api/src/json.alu", "pub enum JsonError", " }")
    issue += excerpt("issue-api/src/json.alu", "fn number") + """
fn main() -> Int {
    let mut out = [b'!'; 1];
    match number(&mut out, 0, 42u64) {
        Err(JsonError.Full) => { if out[0] == b'!' { 0 } else { 1 } },
        Err(_) => 2,
        Ok(_) => 3,
    }
}
"""
    yield Case("issue", issue)
    yield Case("issue-forward", edit(issue,
               "let Ok(n) = formatInto(value, &mut out[at..out.len()]) else { return Err(JsonError.Full); };",
               "let n = formatInto(value, &mut out[at..out.len()])?;"), error="cannot propagate Full")

    version = excerpt("websocket/src/handshake.alu", "fn validVersion") + """
fn main() -> Int {
    if validVersion(b"25") && validVersion(b"255") && !validVersion(b"256") { 0 } else { 1 }
}
"""
    yield Case("websocket", version)
    yield Case("websocket-index", edit(version, "value.len() < 3", "value.len() < 2"),
               error="cannot prove the byte index is below the slice length")


def compare_report(path, reason, terminal, report):
    errors = report["diagnostics"]
    if report["version"] != 1 or bool(errors) != bool(reason):
        raise AssertionError(report)
    if reason and reason not in errors[0]["message"]:
        raise AssertionError(errors)
    data = path.read_bytes()
    mapped, elsewhere = diagnostics.translate(path.parent, path, data, errors, True)
    if elsewhere or len(mapped) != len(errors):
        raise AssertionError((elsewhere, mapped))
    for error, mark in zip(errors, mapped):
        related = mark.get("relatedInformation", [])
        if len(related) != len(error["related"]):
            raise AssertionError(mark)
        ranges = [mark["range"]] + [item["location"]["range"] for item in related]
        for label, region in zip([error, *error["related"]], ranges):
            start, end = label["start"], label["end"]
            offsets = [diagnostics.source_offset(data, region[key]) for key in ("start", "end")]
            if offsets != [start, end] or label["message"] not in terminal:
                raise AssertionError((label, region, terminal))
            line, col = region["start"]["line"], region["start"]["character"]
            print(f"  {label['message']} [{start},{end}) LSP {line}:{col} {data[start:end].decode()!r}")


def run_case(compiler, work, case):
    path = work / "main.alu"
    path.write_bytes(case.source.encode())
    env = {"PATH": os.environ["PATH"], "HOME": str(work), "TMPDIR": str(work), "XDG_CACHE_HOME": str(work),
               "CLANG_MODULE_CACHE_PATH": str(work / "clang"), "XCRUN_NO_CACHE": "1",
               "ZIG_GLOBAL_CACHE_DIR": str(work / "zig"), "ZIG_LOCAL_CACHE_DIR": str(work / "local")}

    def invoke(*args, status=0, reason=""):
        result = subprocess.run(args, cwd=work, env=env, input=b"", capture_output=True, timeout=120, check=False)
        if result.returncode != status or (reason and reason not in result.stderr.decode()):
            raise AssertionError(result)
        if not reason and result.stderr:
            raise AssertionError(result)
        return result

    status = 2 if case.error else 0
    check = invoke(compiler, "check", path.name, status=status, reason=case.error)
    saved = invoke(compiler, "check", "--json", path.name, status=int(bool(case.error)))
    build = invoke(compiler, "build", path.name, "-o", "app", status=status, reason=case.error)
    run = invoke(compiler, "run", path.name, status=status, reason=case.error)
    if check.stdout or build.stdout or run.stdout != case.stdout:
        raise AssertionError((check, build, run))
    if case.error:
        if (work / "app").exists() or not check.stderr == build.stderr == run.stderr:
            raise AssertionError((check, build, run))
        print(check.stderr.decode().rstrip())
    elif invoke("./app").stdout != case.stdout:
        raise AssertionError(f"native output differs from {case.stdout!r}")
    compare_report(path, case.error, check.stderr.decode(), json.loads(saved.stdout))
    generated = invoke(compiler, "dump-c", path.name).stdout if case.compare_c else None
    syntax_error = case.syntax_error
    invoke(compiler, "fmt", path.name, status=2 if syntax_error else 0,
           reason=case.error if syntax_error else "")
    before, after = case.source.encode(), path.read_bytes()
    if b"".join(before.split()) != b"".join(after.split()):
        raise AssertionError((before, after))
    if syntax_error and before != after:
        raise AssertionError("fmt rewrote invalid source")
    return generated


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    compiler = Path(sys.argv[1]).resolve(strict=True)
    cases = [*lists(), *spellings(), *waves()]
    headers = []
    for case in cases:
        print(case.name, case.error or f"stdout {case.stdout!r}", flush=True)
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parent) as work:
            generated = run_case(compiler, Path(work), case)
            if generated is not None:
                headers.append(generated)
    if len(headers) != 4 or not headers[0] or len(set(headers)) != 1:
        raise AssertionError("header spellings did not produce identical C")
    rejected = sum(bool(case.error) for case in cases)
    print(f"PASS {len(cases) - rejected} accepted, {rejected} rejected")


if __name__ == "__main__":
    main()
