"""A listing consumes one cursor and returns complete names, including embedded newlines."""
from pathlib import Path
import subprocess
import sys
import tempfile

command, observed, visitor = sys.argv[1:]


def listing(grant, code, fault=None):
    env = {"ALUNAN_DIR_LIST": grant} if grant else {}
    if fault:
        env["FAIL_LIST"] = fault
    result = subprocess.run([observed if fault else command], env=env, capture_output=True, timeout=5)
    assert result.returncode == code, (grant, code, fault, result)
    assert result.stderr == (b"closed" if fault else b""), result
    assert not code or not result.stdout, result
    return result.stdout


with tempfile.TemporaryDirectory() as work:
    root = Path(work) / "root"
    grant = f"managed:{root}"
    for invalid in ("", str(root), "managed:relative", grant + "/"):
        listing(invalid, 2)
    listing(grant, 4)
    root.mkdir()
    assert listing(grant, 0) == b""
    link = Path(work) / "alias"
    link.symlink_to(root)
    listing(f"managed:{link}", 4)
    for reason, code in [("open", 4), ("read", 5), ("close", 6),
                         ("open close", 7), ("read close", 8)]:
        listing(grant, code, reason)
    (root / ".x").touch()
    (root / "dir").mkdir()
    (root / "dir" / "secret").touch()
    (root / "a\nb").touch()
    (root / "link").symlink_to(root / "dir")
    names = listing(grant, 0)
    assert len(names) == 16 and names.endswith(b"\0"), names
    assert sorted(names[:-1].split(b"\0")) == [b".x", b"a\nb", b"dir", b"link"], names
    env = {"ALUNAN_DIR_LIST": grant}
    complete = subprocess.run([visitor], env=env, capture_output=True, timeout=5, check=True)
    assert sorted(complete.stdout.split(b"\0")) == sorted(names.split(b"\0")), complete
    stopped = subprocess.run([visitor, "stop"], env=env, capture_output=True, timeout=5)
    assert stopped.returncode == 1 and stopped.stdout.endswith(b"\0"), stopped
    assert stopped.stdout[:-1] in names[:-1].split(b"\0"), stopped
    (root / "extra").touch()
    full = subprocess.run([visitor], env=env, capture_output=True, timeout=5)
    assert full.returncode == 3 and not full.stdout, full
    listing(grant, 3)
    listing(grant, 9, "close")
