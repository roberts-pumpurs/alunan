"""Compare the issue exporter with Python json and csv in both Alunan engines."""

import csv
import io
import json
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
TITLE = b'[{"id":7,"open":true,"title":"'
OPEN = TITLE + b'first"}]'
UNICODE = TITLE + '🚀 Rīga 東京"}]'.encode()
FULL_BODY = OPEN.ljust(16384)
FULL_TITLE = "🚀".encode() * 256

# The caller reads at most 31 bytes. Place the split inside each encoding.
ACCEPTED = [
    b"[]",
    b' [{"title":"hidden","open":false,"id":2}]\n',
    (
        b'[{"title":"","id":0,"open":true}, {"open":false,"id":1,"title":"skip"},'
        b'{"open":true,"title":"last","id":18446744073709551615}]'
    ),
    UNICODE,
    TITLE + br'\uD83D\uDE80 R\u012Bga \u6771\u4eac"}]',
    br'[{"\u0069d":42,"op\u0065n":true,"titl\u0065":"\",\r\n\t\/\\\b\f\u0000"}]',
    TITLE + b'one,two"}]',
    TITLE + br'line\nbreak"}]',
    TITLE + FULL_TITLE + b'"}]',
    TITLE + br'\"' * 1024 + b'"}]',
    FULL_BODY,
]

# An offset equal to the body length denotes the end of input.
REJECTED = [
    (b"", 0),
    (b"{}", 0),
    (b"[] x", 3),
    (UNICODE + b"!", len(UNICODE)),
    (b"[", 1),
    (b"[{}]", 2),
    (b'[{"open":true,"title":"no id"}]', 29),
    (b'[{"id":1,"open":true}]', 20),
    (b'[{"id":1,"title":"no flag"}]', 26),
    (b'[{"id":1,"id":2,"title":"x","open":true}]', 9),
    (br'[{"id":1,"title":"x","titl\u0065":"y","open":true}]', 21),
    (b'[{"id":1,"title":"x","open":true,"other":0}]', 33),
    (b'[{"id":1,"title":null,"open":false}]', 17),
    (b'[{"id":1,"title":"x","open":1}]', 28),
    (b'[{"id":"1","title":"x","open":true}]', 7),
    (b'[{"id":-1,"title":"x","open":true}]', 7),
    (b'[{"id":01,"title":"x","open":true}]', 8),
    (b'[{"id":1.0,"title":"x","open":true}]', 8),
    (b'[{"id":18446744073709551616,"title":"x","open":true}]', 26),
    (TITLE + b'\xff"}]', len(TITLE)),
    (TITLE + b'\xc0\x80"}]', len(TITLE)),
    (TITLE + b'\xed\xa0\x80"}]', len(TITLE)),
    (TITLE + b'raw\nnewline"}]', len(TITLE) + 3),
    (TITLE + br'\uD800"}]', len(TITLE) + 6),
    (TITLE + br'\uDC00"}]', len(TITLE)),
    (TITLE + br'\uD800\u0041"}]', len(TITLE) + 6),
    (TITLE + br'\u00xz"}]', len(TITLE) + 4),
    (TITLE + br'\q"}]', len(TITLE) + 1),
    (TITLE + br'\uD83D\uDE', len(TITLE) + 10),
    (TITLE + b'\xf0\x9f', len(TITLE)),
    (OPEN[:-1], len(OPEN) - 1),
    (OPEN[:-1] + b",]", len(OPEN)),
    (OPEN[:-1] + b',{"title":"broken","open":false}]', 68),
    (TITLE + FULL_TITLE + b'x"}]', len(TITLE) + len(FULL_TITLE)),
    (FULL_BODY + b" ", len(FULL_BODY)),
]


def reference(data):
    output = io.StringIO(newline="")
    writer = csv.writer(output)
    writer.writerow(["id", "title"])
    for issue in json.loads(data):
        if issue["open"]:
            writer.writerow([issue["id"], issue["title"]])
    return output.getvalue().encode()


def compare(compiler, binary, data, offset=None):
    native = subprocess.run(
        [binary], input=data, capture_output=True, cwd=CALLER, timeout=30, check=False
    )
    if offset is None:
        expected = reference(data)
        if native.returncode != 0 or native.stdout != expected or native.stderr:
            raise AssertionError((data, expected, native))
    else:
        expected = str(offset).encode()
        error = b"error at byte " + expected + b"\n"
        if native.returncode != 2 or native.stdout or native.stderr != error:
            raise AssertionError((data, error, native))

    frame = len(expected).to_bytes(2, "big") + expected + data
    interpreted = subprocess.run(
        [compiler, "run", "--locked", "--bin", "compare"],
        input=frame,
        capture_output=True,
        cwd=CALLER,
        timeout=120,
        check=False,
    )
    if interpreted.returncode != 0 or interpreted.stdout or interpreted.stderr:
        raise AssertionError((data, expected, interpreted))


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        issue = Path(work) / "issue"
        subprocess.run(
            [compiler, "run", "--locked", "--bin", "issue"], cwd=CALLER, check=True
        )
        subprocess.run(
            [compiler, "build", "--locked", "--bin", "issue", "-o", issue],
            cwd=CALLER,
            check=True,
        )
        subprocess.run([issue], cwd=CALLER, check=True)
        binary = Path(work) / "caller"
        subprocess.run(
            [compiler, "build", "--locked", "--bin", "caller", "-o", binary],
            cwd=CALLER,
            check=True,
        )
        for data in ACCEPTED:
            compare(compiler, binary, data)
        for data, offset in REJECTED:
            compare(compiler, binary, data, offset)
    print(
        f"Both engines matched Python on {len(ACCEPTED)} issue arrays "
        f"and reported the expected offsets for {len(REJECTED)} rejected inputs."
    )


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
