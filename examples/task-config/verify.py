"""Compare the interpreter and native manifest reader with Python 3.11+ tomllib."""

import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

import tomllib

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
HEADER = b'[tasks.x]\ntool = "build"\n'
ACCEPTED = [
    (PACKAGE / "tasks.toml").read_bytes(),
    b'[tasks.hello-world_2]\ntool="extra_9"',
    '''# UTF-8 before offsets ☀
[tasks.release]
args = [ # punctuation stays inside the string
    "", "a,]#b", "日本語", "a\tb", "--message=hello world", "",
]
deps = ["compile", "compile", "external"]
inputs = ["src/lib.alu", "a b", "a#b"]
outputs = ["out/app"]
env = ["A=", "_X2=a=b", "TITLE=Rīga"]
tool = "link" # after other fields
[tasks.compile]
tool = "build"
args = []
deps = ["release"]'''.replace("\n", "\r\n").encode(),
]
REJECTED = [
    b"",
    b"# nothing here",
    b'tool = "build"',
    b"[tasks.x]\nargs = []",
    b'[tasks.x]\ntool = ""',
    b'[tasks.x]\ntool = "sh -c"',
    b'[tasks.x]\ntool = ["build"]',
    b'[tasks.x]\ntool = 123',
    b'[tasks.x]\ntool = "unclosed',
    b'[tasks.x]\ntool = "build" extra',
    b'[tasks.x]\ntool = "a\\u0062"',
    b'[tasks.x]\ntool = \'build\'',
    b'[tasks."x"]\ntool = "build"',
    b'[[tasks.x]]\ntool = "build"',
    HEADER + b'args = ["""multiline"""]',
    HEADER + b'"args" = []',
    HEADER + HEADER,
    HEADER + b'tool = "other"',
    HEADER + b"args=[]\nargs=[]",
    HEADER + b'command = "run"',
    HEADER + b'args = "check"',
    HEADER + b'args = ["check", 1]',
    HEADER + b'args = ["a" "b"]',
    HEADER + b'args = ["a",,]',
    HEADER + b'args = ["a",',
    HEADER + b'args = ["a\\nb"]',
    HEADER + b'args = ["\x00"]',
    HEADER + b'args = ["\xff"]',
    HEADER + b'# bad comment \xc0\x80',
    HEADER + b'# bad line ending\r',
    HEADER + b'env = ["PATH"]',
    HEADER + b'env = ["=x"]',
    HEADER + b'deps = [""]',
    HEADER + b'deps = ["a b"]',
    HEADER + b'deps = ["a\\u0062"]',
    HEADER + b'[tasks.bad]\ninputs=[]',
]


def decode(data):
    return list(tomllib.loads(data.decode())["tasks"].items())


def arguments(tasks):
    for name, fields in tasks:
        yield from ("[", name, fields["tool"])
        for key in ("args", "deps", "inputs", "outputs", "env"):
            if key in fields:
                yield key
                for item in fields[key]:
                    yield from ("=", item)


def compare(compiler, binary, data, valid):
    expected = decode(data) if valid else []
    command = [compiler, "run", "--locked", "--bin", "compare", "--", *arguments(expected)]
    interpreted = subprocess.run(
        command, input=data, capture_output=True, cwd=CALLER, timeout=30, check=False
    )
    status = 0 if valid else 1
    if interpreted.returncode != status or interpreted.stdout or interpreted.stderr:
        raise AssertionError(f"interpreter on {data!r}: {interpreted}")

    native = subprocess.run(
        [binary], input=data, capture_output=True, cwd=CALLER, timeout=30, check=False
    )
    if valid:
        ok = not native.stderr and decode(native.stdout) == expected
    else:
        location = re.fullmatch(rb".+ at byte ([0-9]+)\n", native.stderr)
        ok = not native.stdout and location and int(location[1]) <= len(data)
    if native.returncode != status or not ok:
        raise AssertionError(f"native on {data!r}: {native}")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "inspect_tasks"
        subprocess.run(
            [compiler, "build", "--locked", "--bin", "inspect_tasks", "-o", binary],
            cwd=CALLER,
            check=True,
        )
        for data in ACCEPTED:
            compare(compiler, binary, data, True)
        for data in REJECTED:
            compare(compiler, binary, data, False)
        print(
            f"Both engines matched tomllib on {len(ACCEPTED)} manifests "
            f"and rejected {len(REJECTED)} invalid or unsupported inputs."
        )


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
