"""Check the launch contract on the linked command and count waits on its instrumented twin."""
import os
from pathlib import Path
import signal
import subprocess as sp
import sys
import tempfile
import time

command, instrumented, probe = [Path(arg).resolve() for arg in sys.argv[1:]]
with tempfile.TemporaryDirectory() as work:
    os.chdir(work)
    for name in ("signal-me", "cancel-me", "exit 37", "exit127"):
        Path(name).symlink_to(probe)
    with open(os.devnull) as stream:
        os.dup2(stream.fileno(), 77)
    for program, waited in [(command, b""), (instrumented, b"reaped")]:
        def launch(path, **kw):
            env = {"PRIVATE": "parent"}
            if path:
                env["ALUNAN_SPAWN"] = path
            return sp.Popen([program], env=env, pass_fds=(77,), stderr=sp.PIPE, **kw)

        for path, code in [
            (None, 2), ("relative", 2), (Path.cwd() / "absent", 3),
            (Path.cwd() / "exit127", 9), (Path.cwd() / "exit 37", 0),
            (Path.cwd() / "signal-me", 5),
        ]:
            with launch(path) as child:
                _, err = child.communicate(timeout=10)
                assert child.returncode == code, (program, path, child.returncode, err)
                # On Linux, even a failed exec leaves a child to reap.
                started = code in (0, 5, 9) or code == 3 and sys.platform == "linux"
                assert err == (waited if started else b""), err

        def block_shutdown():
            signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGTERM})

        with launch(probe, preexec_fn=block_shutdown) as child:
            assert child.wait(timeout=10) == 2

        def close_input_output():
            os.close(0)
            os.close(1)

        with launch(probe, preexec_fn=close_input_output) as child:
            _, err = child.communicate(timeout=10)
            assert (child.returncode, err) == (0, waited), (child.returncode, err)

        def auto_reap():
            signal.signal(signal.SIGCHLD, signal.SIG_IGN)

        with launch(probe, preexec_fn=auto_reap) as child:
            assert child.wait(timeout=10) == 2

        for sig in (signal.SIGTERM, signal.SIGINT):
            ready = Path("ready")
            ready.unlink(missing_ok=True)
            with launch(Path.cwd() / "cancel-me") as child:
                until = time.monotonic() + 5
                while not ready.exists() or not ready.stat().st_size:
                    assert child.poll() is None and time.monotonic() < until, program
                    time.sleep(.01)
                pid = int(ready.read_text())
                child.send_signal(sig)
                _, err = child.communicate(timeout=5)
                assert (child.returncode, err) == (7, waited), (child.returncode, err)
                try:
                    os.kill(pid, 0)
                except ProcessLookupError:
                    pass
                else:
                    raise AssertionError(f"unreaped child {pid}")
    os.close(77)
