"""Child of the native task runner, launched in a temporary directory."""

import os
import signal
import sys
from pathlib import Path

name, status = sys.argv[1:]
with open("launches", "a") as log:
    print(name, file=log)

if name == "wait":
    signal.alarm(30)
    Path("pid.tmp").write_text(str(os.getpid()))
    Path("pid.tmp").rename("pid")
    signal.pause()
elif name in ("full", "stdout", "stderr", "both"):
    sys.stdout.buffer.write(b"\x00o" * 8192)
    sys.stderr.buffer.write(b"\xffe" * 8192)
    for _ in range(512):
        if name in ("stdout", "both"):
            sys.stdout.buffer.write(b"O" * 4096)
        if name in ("stderr", "both"):
            sys.stderr.buffer.write(b"E" * 4096)
else:
    sys.stdout.buffer.write(name.encode() + b"\x00")
    sys.stderr.buffer.write(name.encode() + b"\xff")

sys.exit(int(status))
