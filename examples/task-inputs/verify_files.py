"""Run python3 -B examples/task-inputs/verify_files.py PATH_TO_ALUNAN."""

import hashlib
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/files"


def observe(binary, grants, kind, path, data=None, *, status=None, trace=b""):
    result = subprocess.run(
        [binary, kind, path],
        cwd=CALLER,
        env=grants,
        capture_output=True,
        check=False,
        timeout=60,
    )
    if status is None:
        status = 1 if data is None else 0
    digest = b"" if data is None else hashlib.sha256(data).digest()
    if (result.returncode, result.stdout, result.stderr) != (status, digest, trace):
        raise AssertionError(f"expected {(status, digest, trace)}, got {result}")


def check_files(binary, grants, project):
    (project / "src").mkdir()
    path = project / "src/input"
    for data in (b"", b"\0\xff\x80", bytes(range(256)) * 32768 + b"tail"):
        path.write_bytes(data)
        observe(binary, grants, "file", "src/input", data)

    (project / "alias").symlink_to("src/input")
    (project / "linked").symlink_to("src", target_is_directory=True)
    for name in (
        "",
        "missing",
        "src",
        str(path),
        "src//input",
        "src/./input",
        "src/../src/input",
        "../tools/compiler",
        "alias",
        "linked/input",
    ):
        observe(binary, grants, "file", name)


def check_tools(binary, grants, tools):
    for data in (b"compiler v1", b"compiler v2"):
        (tools / "compiler").write_bytes(data)
        observe(binary, grants, "tool", "compiler", data)
    (tools / "A_B-9").write_bytes(b"\0\xff")
    observe(binary, grants, "tool", "A_B-9", b"\0\xff")
    (tools / ("x" * 64)).write_bytes(b"limit")
    observe(binary, grants, "tool", "x" * 64, b"limit")
    (tools / "linked").symlink_to("compiler")
    (tools / "bin").mkdir()
    for name in ("bin/compiler", "compiler.exe", "c c", "café", "x" * 65):
        (tools / name).write_bytes(b"invalid tool")
        observe(binary, grants, "tool", name)
    for name in ("", "missing", "linked", "../project/compiler"):
        observe(binary, grants, "tool", name)


def check_cleanup(compiler, work, grants, data):
    code = subprocess.check_output([compiler, "dump-c", "--locked"], cwd=CALLER)
    binary = work / "faults"
    subprocess.run(
        [
            "cc",
            "-std=c11",
            "-O2",
            "-include",
            CALLER / "faults.c",
            "-x",
            "c",
            "-",
            "-o",
            binary,
        ],
        input=code,
        check=True,
    )
    observe(binary, grants, "file", "compiler", data, trace=b"closed\n")
    for fault in ("FAIL_READ", "FAIL_CLOSE"):
        observe(binary, {**grants, fault: "1"}, "file", "compiler", trace=b"closed\n")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as temp:
        work = Path(temp)
        binary = work / "observe"
        subprocess.run(
            [compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True
        )
        project = work / "project"
        tools = work / "tools"
        project.mkdir()
        tools.mkdir()
        grants = {
            "ALUNAN_DIR_READ_Project": f"managed:{project}",
            "ALUNAN_DIR_READ_Tools": f"managed:{tools}",
        }
        data = b"project file with the same name"
        (project / "compiler").write_bytes(data)
        observe(binary, grants, "tool", "compiler")
        check_tools(binary, grants, tools)
        observe(binary, grants, "file", "compiler", data)
        check_files(binary, grants, project)
        for kind, policy in (("file", "Project"), ("tool", "Tools")):
            denied = grants.copy()
            del denied[f"ALUNAN_DIR_READ_{policy}"]
            observe(binary, denied, kind, "compiler", status=2)
        check_cleanup(compiler, work, grants, data)
        print("File and tool digests matched hashlib. Grants and cleanup passed.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
