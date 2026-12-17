"""Check the two-level directory visitor, including races after enumeration."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

command, observed = sys.argv[1:]


def walk(code, *args, env=None, fault=None, released=b""):
    launch = dict(grants if env is None else env)
    if fault is not None:
        launch["FAIL_WALK"] = fault
    result = subprocess.run(
        [observed if fault is not None else command, *args],
        env=launch,
        capture_output=True,
        timeout=5,
        check=False,
    )
    assert result.returncode == code, (code, fault, result)
    assert result.stderr == released, result
    assert code < 2 or not result.stdout, result
    if not result.stdout:
        return []
    assert result.stdout.endswith(b"\0")
    return sorted(result.stdout[:-1].split(b"\0"))


with tempfile.TemporaryDirectory() as work:
    root = Path(work) / "root"
    root.mkdir()
    grants = {
        f"ALUNAN_DIR_{action}": f"managed:{root}"
        for action in ("LIST", "INSPECT", "DESCEND")
    }
    for grant in grants:
        incomplete = grants.copy()
        del incomplete[grant]
        walk(2, env=incomplete)
        walk(2, env={**grants, grant: f"managed:{work}"})
    assert walk(0) == []
    alias = Path(work) / "alias"
    alias.symlink_to(root)
    walk(4, env=dict.fromkeys(grants, f"managed:{alias}"))

    child = root / "child"
    child.mkdir()
    assert walk(0, fault="vanish", released=b"r") == [b"vchild"]
    child.mkdir()
    walk(4, fault="swap", released=b"r")
    assert child.is_symlink()
    child.unlink()
    child.mkdir()
    (child / "deleted").touch()
    assert walk(0, fault="delete", released=b"cr") == [b"dchild", b"vchild/deleted"]
    assert not (child / "deleted").exists()

    exact = child / ("x" * 113)
    exact.touch()
    assert walk(0) == [b"dchild", b"fchild/" + b"x" * 113]
    for reason, status in [
        ("cursor", 4),
        ("inspect", 5),
        ("close", 6),
        ("cursor close", 7),
        ("inspect close", 8),
    ]:
        walk(status, fault=reason, released=b"cr")
    exact.rename(child / ("x" * 114))
    walk(3, fault="", released=b"cr")
    walk(9, fault="close", released=b"cr")
    (child / ("x" * 114)).unlink()
    (child / "deep").mkdir()
    (child / "deep" / "hidden").touch()
    (child / "back").symlink_to(root)
    (root / "link").symlink_to(child)
    name = b"a\n\xff" if sys.platform == "linux" else b"a\nb"
    (child / os.fsdecode(name)).touch()
    os.mkfifo(root / "pipe")
    expected = sorted(
        [
            b"dchild",
            b"dchild/deep",
            b"lchild/back",
            b"llink",
            b"fchild/" + name,
            b"opipe",
        ]
    )
    assert walk(0, fault="", released=b"cr") == expected
    stopped = walk(1, "stop", fault="", released=b"cr")
    assert len(stopped) == 1 and stopped[0] in expected
