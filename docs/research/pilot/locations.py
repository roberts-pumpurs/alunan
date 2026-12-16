"""Compare the CLI's source locations before and after a compiler change."""

import os
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


def main(before, after):
    count = 0
    with TemporaryDirectory() as home:
        for folder in ["examples", "tests/programs"]:
            for path in sorted(Path(folder).glob("*.alu")):
                for command in ["check", "dump-ir", "dump-c"]:
                    outputs = []
                    for i, binary in enumerate([before, after]):
                        result = subprocess.run(
                            [binary, command, path],
                            env=dict(os.environ, HOME=f"{home}/{i}"),
                            capture_output=True, timeout=30,
                        )
                        if result.returncode not in (0, 2):
                            raise AssertionError((path, command, result))
                        outputs.append((result.returncode, result.stdout, result.stderr))
                    if outputs[0] != outputs[1]:
                        raise AssertionError((path, command, outputs))
                    count += 1
    print(count, "identical command results")


if __name__ == "__main__":
    main(*sys.argv[1:])
