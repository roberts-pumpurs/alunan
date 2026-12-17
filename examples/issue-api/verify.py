"""Check the importing caller's JSON, output bounds and request errors in both engines."""

import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
MAX = 2**63 - 1
ISSUE_ID = 6_000_000_000_000_000_039
EVENT_ID = 7_000_000_000_000_000_051
POST = ("POST", "/issues", "", "true")
PUT = ("PUT", f"/issues/{ISSUE_ID}", f'"{MAX - 1}"', "false")


def accepted():
    for title in ("", 'end"\\/\n\r\t', "a\0b", "Rīga 東京 🚀", "🚀" * 256,
                  "".join(map(chr, range(128))), "\0" * 1024):
        yield POST, title.encode(), {"id": 41, "version": 1, "title": title, "open": True}
        yield PUT, title.encode(), {"id": ISSUE_ID, "version": MAX, "title": title,
                                        "open": False, "eventId": EVENT_ID}
    yield ("GET", "/issues/83", "", ""), b"", {"id": 83, "version": 17, "title": "saved", "open": False}


def rejected():
    yield ("post", "/issues", "", "true"), b"", 10
    yield ("GET", "/issues", "", ""), b"", 11
    yield ("POST", "/issues/1", "", "false"), b"", 11
    for value in ("0", "01", "-1", "1/2", "1?x", str(MAX + 1), "9" * 80):
        yield ("GET", f"/issues/{value}", "", ""), b"", 12
    yield ("PUT", "/issues/1", "", "true"), b"", 13
    for tag in ('1', '*', 'W/"1"', '"1","2"', '"01"', '"0"', '""', '"1', f'"{MAX + 1}"'):
        yield ("PUT", "/issues/1", tag, "true"), b"", 14
    yield ("POST", "/issues", "", ""), b"", 20
    for flag in ("True", "0"):
        yield ("POST", "/issues", "", flag), b"", 15
    yield ("GET", "/issues/1", "", ""), b"title", 16
    yield ("POST", "/issues", '"1"', "true"), b"", 16
    for args in (POST, PUT):
        yield args, b"x" * 1025, 17
        for title in (b"\xff", b"\xc0\x80", b"\xed\xa0\x80", b"x" * 1022 + b"\xf0\x9f"):
            yield args, title, 18


def run(engine, args, body, status):
    result = subprocess.run([*engine, *args], cwd=CALLER, input=body,
                            capture_output=True, check=False, timeout=30)
    if result.returncode != status or result.stderr or (status and result.stdout):
        raise AssertionError((engine, args[:4], body[:40], status, result))
    return result.stdout


def main(compiler):
    compare = [compiler, "run", "--locked", "--bin", "compare", "--"]
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "caller"
        subprocess.run([compiler, "build", "--locked", "--bin", "caller", "-o", binary],
                       cwd=CALLER, check=True)
        for count, (args, body, expected) in enumerate(accepted(), 1):
            wire = run([binary], args, body, 0)
            fields = json.loads(wire.decode(), object_pairs_hook=list)
            if (not wire.startswith(b"{") or not wire.endswith(b"}")
                    or len(fields) != len(expected) or dict(fields) != expected
                    or any(type(value) is not type(expected[key]) for key, value in fields)):
                raise AssertionError((expected, wire))
            run(compare, (*args, wire), body, 0)
            for engine in ([binary], compare):
                run(engine, (*args, wire[:-1]), body, 19)
        for denials, (args, body, status) in enumerate(rejected(), 1):
            run([binary], args, body, status)
            run(compare, (*args, b""), body, status)
    print(f"Both engines passed {count} JSON comparisons, {count} short buffers and {denials} denials.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
