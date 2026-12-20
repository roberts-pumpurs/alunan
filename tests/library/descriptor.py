"""Exercise the inherited grant and the owners installed by SCM_RIGHTS."""

import subprocess
import sys
import tempfile
from pathlib import Path

command, observed = sys.argv[1:]
keys = ["ALUNAN_HANDLE_EXPORT", "ALUNAN_HANDLE_IMPORT", "ALUNAN_HANDLE_READ"]


def run(expected, *, env=None, fault=None, other=None, closed=0, offset=0):
    source.seek(offset)
    launch = dict(grants if env is None else env)
    if fault is not None:
        launch["FAIL_TRANSFER"] = fault
    if other is not None:
        launch["OTHER_FD"] = str(other)
    result = subprocess.run(
        [command if fault is None else observed],
        pass_fds=fds,
        env=launch,
        capture_output=True,
        timeout=5,
    )
    assert result.returncode == expected, (fault, launch, result)
    assert result.stderr == b"c" * closed, (fault, result)
    assert source.tell() == offset + (3 if expected in (0, 9) else 0), (fault, result)


with tempfile.TemporaryDirectory() as work:
    file = Path(work) / "source"
    file.write_bytes(b"abcdef")
    foreign = Path(work) / "foreign"
    foreign.write_bytes(b"abc")
    with (
        file.open("rb") as source,
        file.open("ab") as append,
        file.open("r+b") as update,
        foreign.open("rb") as other,
    ):
        fds = (source.fileno(), append.fileno(), update.fileno(), other.fileno())
        grants = dict.fromkeys(keys, f"fd:{source.fileno()}")
        run(0)
        run(12, offset=6)
        for key in keys:
            incomplete = grants.copy()
            del incomplete[key]
            run(2, env=incomplete)
            run(2, env={**grants, key: f"fd:{other.fileno()}"})
            run(2, env=incomplete, fault="forbidden")
            run(2, env={**grants, key: f"fd:{other.fileno()}"}, fault="forbidden")
        for bad in ["fd:0", "fd:9999", "fd:3x"]:
            run(2, env=dict.fromkeys(keys, bad))
        run(0, fault="valid", closed=3)
        run(3, fault="pair")
        run(4, fault="send", closed=2)
        run(5, fault="receive", closed=2)
        run(7, fault="missing", closed=2)
        run(7, fault="foreign", other=other.fileno(), closed=3)
        for writable in (append, update):
            run(2, env=dict.fromkeys(keys, f"fd:{writable.fileno()}"), fault="forbidden")
            run(7, fault="foreign", other=writable.fileno(), closed=3)
        run(7, fault="extra", closed=4)
        run(7, fault="payload", closed=3)
        run(8, fault="read", closed=3)
        run(9, fault="close", closed=3)
        installed = 4 if sys.platform == "darwin" else 2
        run(6, fault="truncated", closed=2 + installed)
        run(10, fault="truncated close", closed=2 + installed)
        run(11, fault="read close", closed=3)
        run(13, fault="send close", closed=2)
        run(14, fault="receive close", closed=2)
        run(15, fault="extra close", closed=4)
        assert file.read_bytes() == b"abcdef"
