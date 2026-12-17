"""Run python3 -B examples/search/verify_stream.py PATH_TO_RECURSIVE."""

import os
import resource
import signal
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from verify import TIMEOUT, compare, paused_writer


def grants(root):
    return {
        f"ALUNAN_DIR_{action}": f"managed:{root}"
        for action in ("LIST", "INSPECT", "DESCEND", "READ_SearchRoot")
    }


def check(binary, env, args, expected):
    result = subprocess.run(
        [binary, *args],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=TIMEOUT,
    )
    if result.returncode != 2 and result.stderr:
        raise AssertionError(f"unexpected stderr {result.stderr!r}")
    compare(f"{args} {env} {result.stderr!r}", expected, result.returncode, result.stdout)


def check_inputs(binary, root):
    root.mkdir()
    env = grants(root)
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
    for args in ([], [""], ["a\nb"], ["hit", "extra"]):
        check(binary, env, args, (2, b""))
    for key in env:
        incomplete = env.copy()
        del incomplete[key]
        check(binary, incomplete, ["hit"], (2, b""))
    if os.geteuid() != 0:
        file.chmod(0)
        check(binary, env, ["hit"], (2, b""))


def limit_descriptors():
    _, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    resource.setrlimit(resource.RLIMIT_NOFILE, (32, hard))


def check_close(binary, root):
    root.mkdir()
    for i in range(96):
        (root / str(i)).write_bytes(b"hit")
    result = subprocess.run(
        [binary, "hit"],
        env=grants(root),
        capture_output=True,
        timeout=TIMEOUT,
        preexec_fn=limit_descriptors,
    )
    expected = sorted(b"./%d:1:hit\n" % i for i in range(96))
    lines = sorted(result.stdout.splitlines(keepends=True))
    compare(
        "descriptor limit", (0, b"".join(expected)), result.returncode, b"".join(lines)
    )


def check_pipe(binary, root):
    root.mkdir()
    env = grants(root)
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

    # The open file stays readable. Opening the next listed name must fail.
    (root / "next").write_bytes(line * count)
    with paused_writer(command, env) as child:
        (root / "many").unlink()
        (root / "next").unlink()
        output, _ = child.communicate(timeout=TIMEOUT)
        if output.startswith(b"./next:"):
            expected = expected.replace(b"./many:", b"./next:")
        compare("file vanished after a match", (2, expected), child.returncode, output)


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
