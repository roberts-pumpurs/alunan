"""Keep a writable attachment in the launcher while Alunan reads a subrange."""

import ctypes
import subprocess
import sys

command, observed = sys.argv[1:]
libc = ctypes.CDLL(None, use_errno=True)
libc.shmat.restype = ctypes.c_void_p
libc.shmdt.argtypes = [ctypes.c_void_p]
inspect = "ALUNAN_SHARED_INSPECT"
attach = "ALUNAN_SHARED_ATTACH"
read = "ALUNAN_SHARED_READ"


def run(env, status, trace=b"", exe=observed):
    result = subprocess.run([exe], env=env, capture_output=True, timeout=5)
    assert (result.returncode, result.stderr) == (status, trace), (env, result)


segment = libc.shmget(0, 8, 0o600)  # IPC_PRIVATE
assert segment >= 0, ctypes.get_errno()
try:
    base = libc.shmat(segment, None, 0)
    assert base != ctypes.c_void_p(-1).value, ctypes.get_errno()
    source = f"sysv:{segment}"
    grants = {inspect: source, attach: source, read: f"{source}:2:3"}
    ctypes.memmove(base, b"--ab\xff---", 8)
    run(grants, 0, exe=command)
    run({**grants, read: f"{source}:2:2"}, 6, exe=command)
    run({**grants, read: f"{source}:6:3"}, 2, exe=command)
    run(grants, 0, b"ad")
    run({**grants, "CANCEL_SHARED": "1"}, 3, b"ad")
    run({**grants, "FAIL_INSPECT": "1"}, 2, b"ad")
    run({**grants, "FAIL_DETACH": "1"}, 2, b"ad")
    run({**grants, read: f"{source}:2:2"}, 6, b"ad")
    run({**grants, read: f"{source}:2:4"}, 7, b"ad")
    for key in grants:
        run({k: v for k, v in grants.items() if k != key}, 2)
        run({**grants, key: grants[key].replace(source, f"sysv:{segment + 1}")}, 2)
    for invalid in ["fd:3", "sysv:-1", "sysv:2147483648", "sysv:1x"]:
        run({inspect: invalid, attach: invalid, read: f"{invalid}:2:3"}, 2)
    for bad in ["2:3:write", "2:0", "-1:2", "+2:3", "2:18446744073709551616"]:
        run({**grants, read: f"{source}:{bad}"}, 2)
    for outside in ["8:1", "6:3", "18446744073709551615:2", "2:18446744073709551615"]:
        run({**grants, read: f"{source}:{outside}"}, 2, b"ad")
    assert ctypes.string_at(base, 8) == b"--ab\xff---"
    run({**grants, "REMOVE_SHARED": "1"}, 0, b"ad")
    segment = None
    assert libc.shmdt(base) == 0
    run(grants, 2, exe=command)
finally:
    if segment is not None:
        assert libc.shmctl(segment, 0, None) == 0  # IPC_RMID
