"""Run python3 -B examples/search/verify_order.py PATH_TO_RECURSIVE."""

import errno
import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import TIMEOUT, compare, tree_grants


def populate(root, names):
    files = []
    for name in names:
        path = root / os.fsdecode(name)
        path.parent.mkdir(parents=True, exist_ok=True)
        try:
            path.write_bytes(b"miss\nhit first\nhit last")
        except OSError as error:
            if error.errno != errno.EILSEQ or name not in (b"raw-\x80", b"raw-\xff"):
                raise
            continue
        files.append(name)
    (root / "link").symlink_to("a/f")
    (root / "dir-link").symlink_to("a")
    os.mkfifo(root / "pipe")
    return files


def check(binary, root, files):
    result = subprocess.run(
        [binary, "hit"], env=tree_grants(root), capture_output=True, timeout=TIMEOUT,
        check=False,
    )
    if result.stderr:
        raise AssertionError(f"{root}: unexpected stderr {result.stderr!r}")
    expected = b"".join(
        b"./" + name + suffix
        for name in sorted(files, key=lambda path: path.split(b"/"))
        for suffix in (b":2:hit first\n", b":3:hit last\n")
    )
    compare(root, (0, expected), result.returncode, result.stdout)


def main(binary):
    names = [
        b"z",
        b"a-",
        b"a/f",
        b"a/f-",
        b"a/b-/z",
        b"a/b/z",
        b"a/b/.hidden",
        b".hidden",
        b".dir/" + b"child/" * 32 + b"file",
        b"raw-z",
        b"raw-\xc2\xa3",
        b"raw-\x80",
        b"raw-\xff",
    ]
    with TemporaryDirectory() as work:
        for index, order in enumerate((names, reversed(names))):
            root = Path(work).resolve() / str(index)
            root.mkdir()
            files = populate(root, order)
            check(binary, root, files)
    print(f"Path order passed for {len(files)} files in both creation orders.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]).resolve(strict=True))
