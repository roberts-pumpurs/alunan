"""Interrupt the real proof writer, then compare clean and cached branch switches."""

import os
from pathlib import Path
import resource
import signal
import subprocess as sp
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
COMPILER = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "target/release/alunan"
FIXTURES = ROOT / "tests/programs"


def interrupt():
    # The kernel stops a regular file at 16 bytes. Pipes still carry diagnostics.
    resource.setrlimit(resource.RLIMIT_FSIZE, (16, 16))
    signal.signal(signal.SIGXFSZ, signal.SIG_DFL)


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    home = root / "home"
    home.mkdir()
    source = root / "scan.alu"

    def git(*args):
        sp.run(["git", "-c", "user.name=Alunan", "-c", "user.email=test@example.invalid",
                *args], cwd=root, env=dict(os.environ, HOME=str(home)), check=True, capture_output=True)

    def invoke(base, *args, limit=None, compiler=COMPILER):
        cmd, *rest = args
        result = sp.run([compiler, cmd, source, *rest], env=dict(os.environ, HOME=str(base)),
                        cwd=root, capture_output=True, preexec_fn=limit, timeout=30)
        return result.returncode, result.stdout, result.stderr

    def trace():
        status, out, err = invoke(home, "check", "--trace")
        assert status == 0 and not out, (status, out, err)
        return err

    def compare(valid):
        for verb, args in [("check", []), ("run", ["bark", "abc"]), ("build", ["-o", "scan"])]:
            with tempfile.TemporaryDirectory() as fresh:
                answers = []
                for base in (home, fresh):
                    answer = invoke(base, verb, *args)
                    answers.append(answer)
                    assert answer[0] == (0 if valid else 2), (verb, answer)
                    if valid and verb == "build":
                        sp.run([root / "scan", "bark", "abc"], check=True)
                        (root / "scan").unlink()
                    if not valid:
                        assert b"cannot prove the byte index" in answer[2]
                        assert not (root / "scan").exists()
                assert answers[0] == answers[1], (verb, answers)

    git("init", "-b", "guarded")
    source.write_bytes((FIXTURES / "guarded-byte.alu").read_bytes())
    git("add", source.name)
    git("commit", "-m", "guard the last byte")
    git("switch", "-c", "past-end")
    source.write_bytes((FIXTURES / "guarded-byte-past-end.alu").read_bytes())
    git("commit", "-am", "allow an index equal to the length")
    git("switch", "guarded")

    if len(sys.argv) > 2:
        older = Path(sys.argv[2]).resolve()
        prior = root / "upgrade"
        prior.mkdir()
        for compiler in (older, COMPILER):
            for event in (b"rerun arithmetic", b"reuse arithmetic"):
                status, _, err = invoke(prior, "check", "--trace", compiler=compiler)
                assert status == 0 and err.count(event) == 2, err
        print("compiler upgrade recomputed both proofs once")

    status, _, error = invoke(home, "check", "--trace", limit=interrupt)
    assert status == -signal.SIGXFSZ, (status, error)
    partial, = [f for f in home.rglob("*") if f.is_file() and f.stat().st_size == 16]
    directory = partial.parent
    directory.chmod(0o555)
    try:
        assert trace().count(b"could not save arithmetic") == 2
        compare(True)
    finally:
        directory.chmod(0o755)
    assert trace().count(b"rerun arithmetic") == 2
    assert trace().count(b"reuse arithmetic") == 2
    assert partial.stat().st_size == 16
    compare(True)
    git("switch", "past-end")
    compare(False)
    git("switch", "guarded")
    assert trace().count(b"reuse arithmetic") == 2
    compare(True)
    print("16-byte interrupted write, 2 recomputed proofs, 2 reused proofs, 12 clean comparisons")
