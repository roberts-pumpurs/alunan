"""Leave one standard descriptor free for the next socket."""

import os
import socket
import subprocess
import sys

with socket.socket() as listener:
    listener.bind(("127.0.0.1", 0))
    listener.listen()
    listener.settimeout(4)
    endpoint = f"127.0.0.1:{listener.getsockname()[1]}"
    for closed, expected, output, error in [
        ("", 0, b"output\n", b"error"),
        ("0", 10, b"output\n", b"error"),
        ("1", 11, b"", b"error"),
        ("2", 12, b"output\n", b""),
    ]:
        command = [sys.argv[1]]
        env = dict(os.environ, ALUNAN_CONNECT=endpoint)
        if "--before-main" in sys.argv:
            env["TEST_CLOSED_STREAMS"] = closed
        elif closed:
            redirect = "0<&-" if closed == "0" else closed + ">&-"
            command = ["sh", "-c", f'exec "$1" {redirect}', "caller", *command]
        with subprocess.Popen(
            command,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as child:
            try:
                with listener.accept()[0] as peer:
                    peer.settimeout(4)
                    peer.shutdown(socket.SHUT_WR)
                    assert peer.recv(1) == b"", closed
                assert child.communicate(timeout=4) == (output, error), closed
                assert child.returncode == expected, (closed, child.returncode)
            finally:
                if child.poll() is None:
                    child.kill()
print("Closed standard streams stayed separate from the connected socket")
