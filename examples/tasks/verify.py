"""Check the serial task plan against Python 3.11+ tomllib and graphlib."""

import subprocess
import sys
from graphlib import TopologicalSorter
from pathlib import Path
from tempfile import TemporaryDirectory

import tomllib

PACKAGE = Path(__file__).resolve().parent
MANIFEST = PACKAGE.parent / "task-config" / "tasks.toml"


def schedule(data):
    tasks = tomllib.loads(data.decode())["tasks"]
    sorter = TopologicalSorter({name: task.get("deps", []) for name, task in tasks.items()})
    sorter.prepare()
    ready = set()
    order = []
    while sorter.is_active():
        ready.update(sorter.get_ready())
        name = next(name for name in tasks if name in ready)
        ready.remove(name)
        order.append(name)
        sorter.done(name)
    return order


def cases():
    data = MANIFEST.read_bytes()
    order = schedule(data)
    if order != ["check", "format", "lint", "test"]:
        raise AssertionError(f"unexpected order for {MANIFEST}: {order}")
    yield data, order, 0, b""

    data = b'''[tasks.package]
tool = "archive"
deps = ["compile", "docs"]
[tasks.compile]
tool = "compiler"
deps = ["generate"]
[tasks.generate]
tool = "codegen"
[tasks.docs]
tool = "manual"
[tasks.clean]
tool = "cleanup"
'''
    yield data, schedule(data), 0, b""

    ready = '# Rīga\n[tasks.ready]\ntool = "build"\n'.encode()
    prefix = ready + b'[tasks.next]\ntool = "build"\n'
    for suffix, message, marker in [
        (b'deps = ["bad name"]', "invalid dependency name", b"bad name"),
        (b'deps = ["ready"', "invalid syntax", None),
        (b'deps = ["ready", "ready"]', "duplicate dependency", b"ready"),
        (b'deps = ["absent"]', "unknown dependency", b"absent"),
        (b'deps = ["end"]\n[tasks.end]\ntool = "build"\ndeps = ["next"]', "dependency cycle", b"next"),
    ]:
        data = prefix + suffix
        offset = len(data) if marker is None else data.rindex(marker)
        yield data, [], 1, f"{message} at byte {offset}\n".encode()

    yield ready.ljust(16384), ["ready"], 0, b""
    yield ready.ljust(16385), [], 2, b"cannot read manifest within 16384 bytes\n"


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "tasks"
        subprocess.run(
            [compiler, "build", "--locked", "--bin", "tasks", "-o", binary],
            cwd=PACKAGE, check=True,
        )
        for count, (data, order, status, error) in enumerate(cases(), 1):
            output = b"".join(name.encode() + b"\n" for name in order)
            compare = [compiler, "run", "--locked", "--bin", "compare", "--", *order]
            for command, stdout, stderr in [(compare, b"", b""), ([binary], output, error)]:
                result = subprocess.run(
                    command, input=data, capture_output=True, cwd=PACKAGE, timeout=30, check=False
                )
                if (result.returncode, result.stdout, result.stderr) != (status, stdout, stderr):
                    raise AssertionError(
                        f"case {count} expected {(status, stdout, stderr)!r}, got {result}"
                    )
        print(f"Both engines passed {count} task planning cases.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
