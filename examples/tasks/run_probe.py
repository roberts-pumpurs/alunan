"""Child of the native task runner, launched in a temporary directory."""

import os
import signal
import sys
from pathlib import Path

name, status = sys.argv[1:]
with open("launches", "a") as log:
    print(name, file=log)

if name in ("wait", "wait2"):
    signal.alarm(30)
    pending = Path(name + ".tmp")
    pending.write_text(str(os.getpid()))
    pending.rename(name + ".pid")
    signal.pause()
elif name in ("early", "late"):
    signal.alarm(10)
    tag = name[0].encode()
    sys.stdout.buffer.write((b"\x00" + tag) * 8192)
    sys.stderr.buffer.write((b"\xff" + tag) * 8192)
    extra = {"stdout": sys.stdout, "stderr": sys.stderr}[os.environ["EXTRA"]]
    extra.buffer.write(b"!" * (2 * 1024 * 1024))
    sys.stdout.flush()
    sys.stderr.flush()
    if name == "early":
        os.open("peer", os.O_WRONLY)
        os._exit(int(status))
    peer = os.open("peer", os.O_RDONLY)
    if os.read(peer, 1):
        sys.exit("expected EOF")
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
