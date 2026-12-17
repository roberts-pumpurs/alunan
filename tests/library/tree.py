"""Compare recursive visits and separately granted file reads with the fixture tree."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

tree, tree_read = sys.argv[1:]


def run(command, env, status, *args):
    result = subprocess.run([command, *args], env=env, capture_output=True, timeout=10)
    assert result.returncode == status and not result.stderr, (status, result)
    return result.stdout


def supports_lookup():
    if sys.platform != "linux":
        return True
    import ctypes
    import errno

    # Both Linux targets use syscall 437. Some x86-64 emulators lack openat2.
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.syscall(437, -100, b".", bytes(24), 24)
    if fd < 0:
        assert ctypes.get_errno() == errno.ENOSYS, ctypes.get_errno()
        print("openat2 unavailable, checking that recursive reads fail closed")
        return False
    os.close(fd)
    return True


lookup = supports_lookup()


def check_tree(root, grants, read_grants):
    expected = {}
    files = {}
    for parent, directories, names in os.walk(root):
        for name in directories + names:
            path = Path(parent) / name
            relative = path.relative_to(root)
            key = os.fsencode(relative)
            if path.is_symlink():
                expected[key] = b"l"
            elif path.is_dir():
                expected[key] = b"d"
            elif path.is_file():
                expected[key] = b"f"
                files[key] = path.read_bytes()
            else:
                expected[key] = b"o"

    records = run(tree, grants, 0).split(b"\0")
    assert records.pop() == b""
    ancestors = [b""]
    for record in records:
        kind, path = record[:1], record[1:]
        assert expected.pop(path) == kind, record
        parent = os.path.dirname(path)
        assert parent in ancestors, (record, ancestors)
        while ancestors[-1] != parent:
            ancestors.pop()
        if kind == b"d":
            ancestors.append(path)
    assert not expected, expected

    if files and not lookup:
        assert not run(tree_read, read_grants, 1)
        return
    data = run(tree_read, read_grants, 0)
    while data:
        path, separator, data = data.partition(b"\0")
        content = files.pop(path)
        assert separator and data.startswith(content), path
        data = data[len(content):]
    assert not files, files.keys()


with tempfile.TemporaryDirectory() as work:
    root = Path(work) / "root"
    root.mkdir()
    grants = {
        f"ALUNAN_DIR_{action}": f"managed:{root}"
        for action in ("LIST", "INSPECT", "DESCEND")
    }
    read_grants = {**grants, "ALUNAN_DIR_READ_Repo": f"managed:{root}"}
    for key in grants:
        incomplete = grants.copy()
        del incomplete[key]
        assert not run(tree, incomplete, 2)
        assert not run(tree, {**grants, key: f"managed:{work}"}, 2)
    assert not run(tree_read, grants, 2)
    alias = Path(work) / "alias"
    alias.symlink_to(root)
    assert not run(tree, dict.fromkeys(grants, f"managed:{alias}"), 4)
    check_tree(root, grants, read_grants)

    child = root / "d"
    child.mkdir()
    assert run(tree, grants, 0, "tiny") == b"dd\0"
    exact = child / ("x" * 125)
    exact.touch()
    assert run(tree, grants, 3, "tiny") == b"dd\0"
    check_tree(root, grants, read_grants)
    longer = exact.rename(child / ("x" * 126))
    assert run(tree, grants, 3) == b"dd\0"
    assert run(tree, grants, 1, "stop") == b"dd\0"
    longer.unlink()

    if os.geteuid() != 0:
        child.chmod(0)
        try:
            assert run(tree, grants, 4) in (b"", b"dd\0")
        finally:
            child.chmod(0o700)
        locked = child / "locked"
        locked.touch(mode=0)
        try:
            assert not run(tree_read, read_grants, 1)
        finally:
            locked.unlink()

    deep = child
    for _ in range(40):
        deep /= "a"
        deep.mkdir()
    (deep / "binary.dat").write_bytes(bytes(range(256)) * 32 + b"tail")
    (deep / "back").symlink_to(root)
    (root / "link").symlink_to(deep)
    (root / "broken").symlink_to("missing")
    (root / "outside").symlink_to(work)
    (root / "empty").touch()
    (root / "binary.dat").write_bytes(b"root")
    (child / "binary.dat").write_bytes(b"child")
    (root / ".hidden").mkdir()
    (root / ".hidden" / "secret").write_bytes(b"hidden")
    (deep / ".file").touch()
    name = b"line\n\xff" if sys.platform == "linux" else b"line\nbreak"
    (child / os.fsdecode(name)).write_bytes(b"newline")
    os.mkfifo(child / "pipe")
    wide = root / "wide"
    wide.mkdir()
    for i in range(256):
        (wide / str(i)).write_bytes(str(i).encode())
    check_tree(root, grants, read_grants)
