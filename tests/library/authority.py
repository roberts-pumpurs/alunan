"""Run authority.alu with an optional second name for 127.0.0.1."""
import select
import socket
import subprocess
import sys

with (
    socket.create_server(("127.0.0.1", 0)) as peer,
    socket.create_server(("127.0.0.1", 0)) as other,
):
    port = peer.getsockname()[1]
    other_port = other.getsockname()[1]
    authority = f"localhost:{port}"
    endpoint = f"127.0.0.1:{port}"

    def check(request, status, resolve=authority, connect=endpoint):
        env = {}
        if resolve is not None:
            env["ALUNAN_RESOLVE"] = resolve
        if connect is not None:
            env["ALUNAN_CONNECT"] = connect
        result = subprocess.run(
            [sys.argv[1]], input=request.encode(), env=env, capture_output=True, timeout=10, check=False
        )
        assert result.returncode == status, (request, env, result)
        assert result.stdout == (b"visit\n" if status == 0 else b""), result
        if status == 0:
            peer.settimeout(5)
            with peer.accept()[0] as stream:
                stream.settimeout(5)
                with stream.makefile("rb") as data:
                    assert data.read() == f"GET / HTTP/1.1\r\nHost: {request}\r\n\r\n".encode()
        # The child has exited. Any extra connection is already queued.
        assert not select.select([peer, other], [], [], 0)[0], (request, env)

    check(authority, 0)
    check(authority, 0, resolve=f"localhost:00{port}")
    if len(sys.argv) > 2:
        alias = f"{sys.argv[2]}:{port}"
        check(alias, 0, resolve=alias)
        check(alias, 3)
    for request in [
        f"LOCALHOST:{port}",
        f"localhost.:{port}",
        endpoint,
        f"localhost:{other_port}",
        f"localhost:0{port}",
        f"localhost:+{port}",
        authority + "\0ignored",
        "localhost",
        "",
    ]:
        check(request, 3)
    check(authority, 3, connect=f"127.0.0.1:{other_port}")
    check(authority, 2, resolve=None)
    check(authority, 2, connect=None)
    check(authority, 2, resolve=endpoint)
