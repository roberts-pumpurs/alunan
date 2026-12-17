"""Check the locked byte_fields caller and compare both engines with Python bytes."""

import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent


def literal(data):
    return 'b"' + "".join(f"\\x{byte:02x}" for byte in data) + '"'


def comparisons():
    for data, delimiter, starts in (
        (b"", b",", [0]),
        (b",a,,bc,", b",", [0, 1, 3, 4, 7]),
        (b"\t\n\v\f\r ", b",", [0, 3, 6]),
        (b"\t\x08a\x0e ", b",", [0, 2, 4]),
        (b" \t\xff \x00\xc2\xa0\r\n", b"\x00", [0, 2, 5, 8]),
        (bytes(range(256)), b"\xff", [0, 128, 255, 256]),
    ):
        raw = literal(data)
        byte = f"{delimiter[0]}u8"
        yield f"trimAsciiStart({raw}) == {len(data) - len(data.lstrip())}"
        yield f"equal(trimAscii({raw}), {literal(data.strip())})"
        for start in starts:
            suffix = data[start:]
            field = suffix.partition(delimiter)[0]
            yield f"fieldEnd({raw}, {start}, {byte}) == {start + len(field)}"
            yield f"equal(splitField({literal(suffix)}, {byte}), {literal(field)})"
            yield f"trimAsciiEnd({raw}, {start}) == {start + len(suffix.rstrip())}"


def run_both(compiler, caller, binary, checks=()):
    subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=caller, check=True)
    for command in ([compiler, "run", "--locked"], [binary]):
        result = subprocess.run(command, cwd=caller, capture_output=True)
        if result.returncode or result.stdout or result.stderr:
            if 1 <= result.returncode <= len(checks):
                raise AssertionError((checks[result.returncode - 1], result))
            raise AssertionError(result)


def rejected(check, caller, diagnostic):
    result = subprocess.run(check, cwd=caller, capture_output=True, text=True)
    if result.returncode != 2 or diagnostic not in result.stderr:
        raise AssertionError((diagnostic, result))


def main(compiler):
    with TemporaryDirectory() as work:
        library = Path(work) / "byte-fields"
        caller = library / "tests/caller"
        for source, target in ((PACKAGE, library), (PACKAGE / "tests/caller", caller)):
            shutil.copytree(source / "src", target / "src")
            for name in ("alunan.toml", "alunan.lock"):
                shutil.copyfile(source / name, target / name)

        check = [compiler, "check", "--locked"]
        subprocess.run(check, cwd=library, check=True)
        subprocess.run(check, cwd=caller, check=True)
        report = subprocess.check_output(
            [compiler, "explain", "--host", "--locked"], cwd=caller, text=True
        )
        if any(line.startswith(("request ", "provider ")) for line in report.splitlines()):
            raise AssertionError(report)
        run_both(compiler, caller, Path(work) / "native")

        main_file = caller / "src/main.alu"
        checks = list(comparisons())
        main_file.write_text(
            "use byte_fields::{fieldEnd, splitField, trimAscii, trimAsciiStart, trimAsciiEnd};\n"
            "use core::bytes::equal;\nfn main() -> Int {\n"
            + "".join(f"    if !({expr}) {{ return {i}; }}\n" for i, expr in enumerate(checks, 1))
            + "    0\n}\n"
        )
        run_both(compiler, caller, Path(work) / "compare", checks)

        for call in ('fieldEnd(b"x", 2, 0u8)', 'trimAsciiEnd(b"x", 2)'):
            main_file.write_text(f"fn main() -> Int {{ let n = byte_fields::{call}; 0 }}")
            rejected(check, caller, "cannot prove the required count bound")
        for call in ("splitField(&buf[0..1], 0u8)", "trimAscii(&buf[0..1])"):
            main_file.write_text(
                "fn main() -> Int { let mut buf = [1u8; 1];\n"
                f"let view = byte_fields::{call};\n"
                "buf[0] = 2u8; if view.len() != 1 { return 1; } 0 }"
            )
            rejected(check, caller, "invalidate borrowed bytes")

        shutil.copyfile(PACKAGE / "tests/caller/src/main.alu", main_file)
        lock = caller / "alunan.lock"
        lock.unlink()
        rejected(check, caller, "alunan.lock is missing or stale under --locked")
        shutil.copyfile(PACKAGE / "tests/caller/alunan.lock", lock)
        (library / "alunan.toml").unlink()
        rejected(check, caller, "dependencies.byte_fields")

    print(f"The locked caller and {len(checks)} Python comparisons passed in both engines.")
    print("Locked checks rejected invalid starts, conflicting writes and missing package files.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
