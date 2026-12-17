"""Run python3 tests/issue-lints/verify.py /absolute/path/to/alunan."""

import os
import shutil
import subprocess
import sys
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
EXAMPLES = HERE.parents[1] / "examples"
RULE = "issues/discarded_result"
MESSAGE = "Handle the discarded Result. For a failed frame write, return false."
TRUST = "febf36756ef065d6042e69f2eff3565ec6c81a1b4d1a145c766e0121d041ed0d"
HANDLED = "let Ok(_head) = writeAll(head) else { return false; };"
DROPPED = "discard writeAll(head);"


def verify(alunan, work):
    for name in ("issues", "base64", "issue-api", "issue-auth", "issue-http",
                 "issue-live", "issue-service", "issue-storage"):
        shutil.copytree(EXAMPLES / name / "src", work / name / "src")
        for file in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(EXAMPLES / name / file, work / name / file)
    tracker = work / "issues"

    def run(*args, cwd=tracker, trust=False, code=0, error="", data=b""):
        env = dict(PATH=os.environ["PATH"], HOME=str(work), TMPDIR=str(work))
        if trust:
            env["ALUNAN_LINT_TRUST"] = TRUST
        if args[0] == "run":
            env["ALUNAN_TOOLS"] = "1"
        result = subprocess.run([alunan, *args], cwd=cwd, env=env, input=data,
                                capture_output=True)
        stderr = result.stderr.decode()
        if result.returncode != code or error not in stderr:
            raise AssertionError(f"{args} returned {result.returncode}, expected {code} {error}\n{stderr}")
        return result.stdout, stderr

    source = tracker / "src/main.alu"
    original = source.read_text()
    if original.count(HANDLED) != 1:
        raise AssertionError(f"expected one occurrence of {HANDLED}")
    changed = original.replace(HANDLED, DROPPED)
    lint = ("lint", "--locked")
    run(*lint)
    source.write_text(changed)
    run(*lint)
    run(*lint, trust=True, code=2, error="without lints/policy.toml")

    lints = tracker / "lints"
    shutil.copytree(HERE / "lints", lints)
    module = lints / f"{RULE}.wat"
    digest = sha256(module.read_bytes()).hexdigest()
    inspection = run("lint", "inspect")[0].decode()
    assert f"{RULE} deny version=1.0.0 abi=1 lints/{RULE}.wat sha256={digest}" in inspection
    assert f"trust ID: {TRUST}" in inspection
    run(*lint, code=2, error="missing ALUNAN_LINT_TRUST")

    source.write_text(original)
    run(*lint, trust=True)
    source.write_text(changed)
    _, report = run(*lint, trust=True, code=1, error=f"deny[{RULE}@1.0.0]: {MESSAGE}")
    assert report.count("deny[") == 1, report
    line = original.partition(HANDLED)[0].count("\n") + 1
    assert f"src/main.alu:{line}:5" in report and DROPPED in report, report
    assert source.read_text() == changed

    module.write_bytes(module.read_bytes() + b"\n")
    updated = sha256(module.read_bytes()).hexdigest()
    out, _ = run("lint", "inspect", code=2, error="expected sha256")
    assert updated in out.decode() and b"trust ID" not in out
    run(*lint, trust=True, code=2, error="expected sha256")
    policy = lints / "policy.toml"
    policy.write_text(policy.read_text().replace(digest, updated))
    run(*lint, trust=True, code=2, error="ALUNAN_LINT_TRUST mismatch")

    policy.write_text("invalid policy")
    run(*lint, code=2, error="policy.toml")
    run("check", "--locked")
    run("build", "--locked", "-o", work / "tracker")
    assert (work / "tracker").is_file()
    # One invalid request reaches frame without accessing storage. Keep credentials private.
    reply, _ = run("run", "--locked", data=b"issues/2\n\x00\x01\n")
    assert b"HTTP/1.1 400 Bad Request\r\n" in reply

    weather = shutil.copytree(EXAMPLES / "weather", work / "weather",
                              ignore=shutil.ignore_patterns("target"))
    run(*lint, "-p", "simulation", cwd=weather)
    print("The approved rule denied only the dropped frame header. Ordinary commands passed.")


if __name__ == "__main__":
    with TemporaryDirectory(dir=HERE) as directory:
        verify(Path(sys.argv[1]).resolve(), Path(directory))
