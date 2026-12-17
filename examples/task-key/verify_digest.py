"""Run python3 -B examples/task-key/verify_digest.py PATH_TO_ALUNAN."""

import hashlib
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/digest"


def compare(binary, expected, size, **source):
    result = subprocess.run(
        [binary], cwd=CALLER, capture_output=True, check=True, timeout=60, **source
    )
    if result.stdout != expected or result.stderr:
        raise AssertionError(f"{size} bytes, expected {expected}, got {result}")


def main(compiler):
    subprocess.run(
        [compiler, "test", "--locked", "--filter", "sha256"], cwd=PACKAGE, check=True
    )
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "digest"
        subprocess.run(
            [compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True
        )
        cases = [b"", b"abc", b"\0\xff\x80"]
        cases.extend(bytes(range(n)) for n in (55, 56, 63, 64, 65, 119, 120, 127, 128, 129, 256))
        for data in cases:
            compare(binary, hashlib.sha256(data).digest(), len(data), input=data)
        print(f"{len(cases)} native digests matched hashlib")

        block = bytes(range(256)) * 256
        digest = hashlib.sha256()
        with (Path(work) / "large.bin").open("w+b") as stream:
            for _ in range(128):
                stream.write(block)
                digest.update(block)
            size = stream.tell()
            stream.seek(0)
            compare(binary, digest.digest(), size, stdin=stream)
        print(f"Native digest matched hashlib for a {size}-byte file")

        with compiler.open("rb") as stream:
            expected = hashlib.file_digest(stream, "sha256").digest()
            stream.seek(0)
            compare(binary, expected, compiler.stat().st_size, stdin=stream)
        print("Native digest matched hashlib for the compiler executable")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
