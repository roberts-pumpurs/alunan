"""Time eight million host checks per native process, including startup."""

import argparse
import json
import resource
import subprocess
import tempfile
import time
from pathlib import Path

HOSTS = [
    "[::1]",
    "[:::1]",
    "[2001:db8::1]:443",
    "[2001:db8::1::2]",
    "[ffff:abcd:1234:0:1:2:3:4]",
    "[ffff:abcd:1234:0:1:2:3]",
    "[::ffff:192.0.2.255]",
    "[::ffff:192.0.2.256]",
]


def cpu_ns():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((usage.ru_utime + usage.ru_stime) * 1e9)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    source = Path(__file__).with_suffix(".alu")
    with tempfile.TemporaryDirectory() as work:
        binaries = []
        for side, compiler in vars(args).items():
            binary = Path(work) / side
            subprocess.run(
                [compiler.resolve(), "build", source, "-o", binary], check=True
            )
            binaries.append(binary)

        for number in range(1, 6):
            for binary in binaries:
                cpu = cpu_ns()
                start = time.monotonic_ns()
                subprocess.run([binary, *HOSTS], check=True)
                wall = time.monotonic_ns() - start
                sample = {
                    "round": number,
                    "side": binary.name,
                    "wall_ns": wall,
                    "cpu_ns": cpu_ns() - cpu,
                }
                print(json.dumps(sample))
            binaries.reverse()


if __name__ == "__main__":
    main()
