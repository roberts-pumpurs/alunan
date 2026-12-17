"""Track the visible destination and every sibling through each publication failure."""
from pathlib import Path
import subprocess
import sys
import tempfile

linked, observed = sys.argv[1:]


def execute(code, grants, *, fault=None, trace="", name="state", data="fresh"):
    env = grants.copy()
    if fault is not None:
        env["FAIL_PUBLISH"] = fault
    result = subprocess.run([observed if fault is not None else linked, name, data],
                            env=env, capture_output=True, timeout=5)
    assert (result.returncode, result.stderr) == (code, trace.encode()), (fault, result)


with tempfile.TemporaryDirectory() as work:
    root = Path(work) / "managed"
    root.mkdir()
    dest = root / "state"
    dest.write_bytes(b"old")
    grants = {f"ALUNAN_DIR_{op}": f"managed:{root}" for op in ("CREATE", "RENAME", "SYNC")}
    for key in grants:
        execute(2, {k: v for k, v in grants.items() if k != key})
        execute(2, {**grants, key: f"managed:{work}"})
    for name in ("", ".", "../state", "/state", "dir/state", ".alunan-tmp-1"):
        execute(3, grants, name=name)
    assert dest.read_bytes() == b"old" and list(root.iterdir()) == [dest]
    execute(0, grants, data="")
    assert dest.read_bytes() == b""
    execute(0, grants)
    assert dest.read_bytes() == b"fresh"

    for fault, code, trace, published, left in [
        ("", 0, "OWWWSCPDR", True, None),
        ("write", 5, "OWWWCUR", False, None),
        ("zero", 5, "OWWWCUR", False, None),
        ("write unlink", 6, "OWWWCUR", False, b"fr"),
        ("write unlink fileclose dirclose", 7, "OWWWCUR", False, b"fr"),
        ("filesync", 8, "OWWWSCUR", False, None),
        ("fileclose", 9, "OWWWSCUR", False, None),
        ("refuse", 10, "OWWWSCPUR", False, None),
        ("ambiguous", 11, "OWWWSCPR", True, b"other"),
        ("dirsync", 12, "OWWWSCPDR", True, None),
        ("dirclose", 14, "OWWWSCPDR", True, None),
        ("dirsync dirclose", 13, "OWWWSCPDR", True, None),
    ]:
        dest.write_bytes(b"old")
        execute(code, grants, fault=fault, trace=trace)
        expected = {"state": b"fresh" if published else b"old"}
        if left is not None:
            expected[".alunan-tmp-0"] = left
        assert {p.name: p.read_bytes() for p in root.iterdir()} == expected, fault
        (root / ".alunan-tmp-0").unlink(missing_ok=True)

    for i in range(10):
        (root / f".alunan-tmp-{i}").write_bytes(b"occupied")
    execute(4, grants, fault="", trace="O" * 10 + "R")
    assert len(list(root.iterdir())) == 11
    assert all(p.read_bytes() == b"occupied" for p in root.glob(".alunan-tmp-*"))
    (root / ".alunan-tmp-1").unlink()
    execute(0, grants, fault="", trace="OOWWWSCPDR")
    assert (root / ".alunan-tmp-0").read_bytes() == b"occupied"
