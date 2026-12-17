"""Run python3 -B examples/search/verify_stream.py PATH_TO_RECURSIVE."""

import os
import resource
import signal
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import TIMEOUT, compare, paused_writer, tree_grants


def check(binary, env, args, expected):
    result = subprocess.run(
        [binary, *args],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=TIMEOUT,
        check=False,
    )
    if result.returncode != 2 and result.stderr:
        raise AssertionError(f"unexpected stderr {result.stderr!r}")
    compare(f"{args} {env} {result.stderr!r}", expected, result.returncode, result.stdout)


def check_inputs(binary, root):
    root.mkdir()
    env = tree_grants(root)
    check(binary, env, ["hit"], (1, b""))
    nested = root / ".hidden" / "child"
    nested.mkdir(parents=True)
    file = nested / "-data"
    line = b"x" * 8186 + b"hit\0\xff\r\n"
    file.write_bytes(b"skip\n" + line + b"last hit")
    (root / "link").symlink_to(file)
    prefix = b"./.hidden/child/-data:"
    expected = prefix + b"2:" + line + prefix + b"3:last hit\n"
    check(binary, env, ["hit"], (0, expected))
    check(binary, env, ["absent"], (1, b""))
    path = b"./.hidden/child/-data"
    def record(number, data):
        return b'{"path_hex":"%s","line_number":%d,"line_hex":"%s"}\n' % (
            path.hex().encode(), number, data.hex().encode()
        )

    check(binary, env, ["--json", "hit"], (0, record(2, line[:-1]) + record(3, b"last hit")))
    colored = b"\x1b[35m" + path + b"\x1b[0m:\x1b[32m"
    check(binary, env, ["--color", "hit"], (
        0, colored + b"2\x1b[0m:" + line + colored + b"3\x1b[0m:last hit\n"
    ))
    check(binary, env, ["--json", "--color", "hit"], (2, b""))
    check(binary, env, ["--", "--color"], (1, b""))
    for args in ([], [""], ["a\nb"], ["hit", "extra"]):
        check(binary, env, args, (2, b""))
    for key in env:
        incomplete = env.copy()
        del incomplete[key]
        check(binary, incomplete, ["hit"], (2, b""))
        check(binary, {**env, key: str(root)}, ["hit"], (2, b""))
    if os.geteuid() != 0:
        file.chmod(0)
        check(binary, env, ["hit"], (2, b""))


def limit_descriptors():
    _, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    resource.setrlimit(resource.RLIMIT_NOFILE, (32, hard))


def check_close(binary, root):
    root.mkdir()
    names = [str(i) for i in range(96)]
    for name in names:
        (root / name).write_bytes(b"hit")
    result = subprocess.run(
        [binary, "hit"],
        env=tree_grants(root),
        capture_output=True,
        timeout=TIMEOUT,
        preexec_fn=limit_descriptors,
        check=False,
    )
    expected = b"".join(f"./{name}:1:hit\n".encode() for name in sorted(names))
    compare("descriptor limit", (0, expected), result.returncode, result.stdout)


def check_pipe(binary, root):
    root.mkdir()
    env = tree_grants(root)
    command = [binary, "hit"]
    line = b"hit" + b"x" * 1020 + b"\n"
    count = 2048
    (root / "many").write_bytes(line * count)
    expected = b"".join(b"./many:%d:" % n + line for n in range(1, count + 1))
    with paused_writer(command, env) as child:
        output, _ = child.communicate(timeout=TIMEOUT)
        compare("slow reader", (0, expected), child.returncode, output)
    with paused_writer(command, env) as child:
        child.stdout.close()
        status = child.wait(timeout=TIMEOUT)
        if status != 2:
            raise AssertionError(f"expected exit 2 after broken pipe, got {status}")
    with paused_writer(command, env) as child:
        child.send_signal(signal.SIGINT)
        output, _ = child.communicate(timeout=TIMEOUT)
        if not 0 < len(output) < len(expected):
            raise AssertionError(
                f"SIGINT returned {child.returncode} after {len(output)} bytes"
            )
        compare("SIGINT", (2, expected[: len(output)]), child.returncode, output)

    (root / "next").write_bytes(line * count)
    with paused_writer(command, env) as child:
        (root / "next").unlink()
        output, _ = child.communicate(timeout=TIMEOUT)
        compare("file vanished after a match", (2, expected), child.returncode, output)

    last = b"hit" + b"x" * 1048576
    (root / "many").write_bytes(last)
    with paused_writer(command, env) as child:
        child.send_signal(signal.SIGINT)
        output, _ = child.communicate(timeout=TIMEOUT)
        expected = b"./many:1:" + last + b"\n"
        compare("SIGINT at EOF", (2, expected[: len(output)]), child.returncode, output)


def main(binary):
    with TemporaryDirectory() as work:
        root = Path(work).resolve()
        check_inputs(binary, root / "inputs")
        check_close(binary, root / "files")
        check_pipe(binary, root / "pipe")
    print("Recursive stream checks passed.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]).resolve(strict=True))
