"""Run after preparing the pinned libraries with lake build Retry in verification/protocol."""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "examples/websocket"
VERIFY = ROOT / "verification"
ALUNAN = ROOT / "target/debug/alunan"


class Package:
    def __init__(self, work, project, declaration):
        self.work = work
        self.manifest = work / "alunan.toml"
        self.header = self.manifest.read_text()
        self.declaration = declaration.read_text()
        self.trust = ""
        shutil.copytree(
            project, work / project.name, ignore=shutil.ignore_patterns(".lake")
        )
        self.trace = work / "trace.json"

    def run(self, *args, status=0, **env):
        proc = subprocess.run(
            [ALUNAN, *args],
            cwd=self.work,
            text=True,
            capture_output=True,
            check=False,
            env={
                **os.environ,
                "ALUNAN_VERIFY_TRUST": self.trust,
                "ALUNAN_VEIL_PACKAGES": VERIFY / "protocol/.lake/packages",
                **env,
            },
        )
        if proc.returncode != status:
            raise AssertionError(
                f"{args} returned {proc.returncode}, expected {status}\n"
                f"{proc.stdout}{proc.stderr}"
            )
        return proc

    def select(self, check, prop=None):
        text = self.declaration.replace("twoWorkers", check).replace(
            "interleaved", check
        )
        if prop:
            text = text.replace("Fragments.sameType", prop)
        self.manifest.write_text(self.header + "\n" + text)
        # Approve only the reviewed inputs in these private fixture directories.
        _, self.claim, self.trust = self.run("verify", "lock").stdout.split()

    def explore(self, outcome, status):
        result = self.run(
            "verify", "explore", self.claim, "--locked", "--json", status=status
        )
        record = json.loads(result.stdout)
        assert record["version"] == 1 and record["claim"] == self.claim
        assert record["evidence"] == "finite" and record["outcome"] == outcome, record
        assert len(record["dependencies"]["libraries"]) == 12
        self.trace.write_text(result.stdout)
        return record

    def graph(self, level, status=0):
        result = self.run(
            "verify",
            "graph",
            self.claim,
            "--level",
            level,
            "--locked",
            "--json",
            status=status,
        )
        view = json.loads(result.stdout)
        assert view["level"] == level and view["version"] == 1 and not view["truncated"]
        assert all(e["link"] == "unlinked" for e in view["edges"])
        return view

    def replay(self, status=0):
        return self.run("verify", "replay", self.trace, "--locked", status=status)


def fragments(work):
    shutil.copytree(APP / "src", work / "src")
    shutil.copy(APP / "alunan.toml", work)
    pkg = Package(work, APP / "model", APP / "fragments.toml")
    pkg.select("interleaved")
    assert (
        "untrusted"
        in pkg.run("check", "--locked", status=2, ALUNAN_VERIFY_TRUST="").stderr
    )
    assert (
        "missing Veil"
        in pkg.run(
            "check", "--locked", status=2, ALUNAN_VEIL_PACKAGES=work / "missing"
        ).stderr
    )
    record = pkg.explore("established", 0)
    assert record["coverage_intent"] == "server::frames.alu::receive"
    assert record["completed"] and (record["states"], record["transitions"]) == (9, 14)
    assert "deliver Text" in pkg.replay().stdout
    protocol = pkg.graph("protocol")
    assert protocol["evidence"] == record
    assert len(protocol["nodes"]) == 9 and len(protocol["edges"]) == 14
    assert any(
        e["from"] == e["to"] and e["event"]["action"] == "Continue"
        for e in protocol["edges"]
    )
    trace = pkg.graph("trace")
    assert [e["event"]["action"] for e in trace["edges"]] == [
        "StartText",
        "Ping",
        "Continue",
        "Finish",
    ]
    assert trace["nodes"][2]["state"] == trace["nodes"][3]["state"]
    assert trace["nodes"][2]["id"] != trace["nodes"][3]["id"]
    assert trace["nodes"][-1]["terminal"]
    source = work / "src/frames.alu"
    text = source.read_text()
    source.write_text("// moved\n" + text)
    assert "stale model trace" in pkg.replay(status=2).stderr
    source.write_text(text)
    print("WebSocket model preserved the first opcode, replay rejected stale source")

    binary = work / "client"
    pkg.run("build", "--bin", "client", "--locked", "-o", binary)
    old = binary.stat()
    pkg.select("clobbered")
    assert "stale model trace" in pkg.replay(status=2).stderr
    bad = pkg.explore("violated", 1)
    assert "deliver Binary" in bad["trace"]["steps"][-1]["edge"]["event"]["effect"]
    for cmd in [
        ["check"],
        ["run", "--bin", "client"],
        ["build", "--bin", "client", "-o", binary],
    ]:
        failure = pkg.run(*cmd, "--locked", status=1)
        assert "violated on finite model" in failure.stderr and binary.stat() == old
    print("Corrupted fragment state blocked package check, run and installation")

    pkg.select("interleaved", "Fragments.finished")
    wrong = pkg.explore("error", 2)
    assert "wrong property" in wrong["diagnostic"] and not wrong["completed"]
    print("Rejected a different property from the same model")


def retry(work):
    (work / "src").mkdir()
    (work / "src/main.alu").write_text("fn main() -> Unit {}")
    (work / "alunan.toml").write_text('[package]\nname="protocol"\nversion="1.0.0"\n')
    pkg = Package(work, VERIFY / "protocol", VERIFY / "retry.toml")
    pkg.select("freshKeyRetry")
    duplicate = pkg.explore("violated", 1)
    assert duplicate["completed"] and (
        duplicate["states"],
        duplicate["transitions"],
    ) == (2117, 7420)
    replayed = pkg.replay(1)
    assert "replayed" in replayed.stderr
    for s in ["charge 1 with A", "lost acknowledgement", "charge 2 with B"]:
        assert s in replayed.stdout
    trace = pkg.graph("trace", 1)
    events = trace["edges"]
    assert [edge["event"] for edge in events] == [
        step["edge"]["event"] for step in duplicate["trace"]["steps"]
    ]
    assert [e["occurrence"] for e in events if e["event"]["action"] == "Commit"] == [
        4,
        11,
    ]
    assert [e["event"]["input"] for e in events if e["event"]["action"] == "Send"] == [
        "1",
        "2",
    ]
    print("Replayed both charges and the lost acknowledgement")
    steps = duplicate["trace"]["steps"]
    steps[0]["edge"]["label"] = "Retry.Label.Acknowledge 2"
    pkg.trace.write_text(json.dumps(duplicate))
    assert "step 1:" in pkg.replay(2).stderr
    print("Rejected a reply before its request at the first disabled transition")

    for check, outcome, status, states in [
        ("twoWorkers", "established", 0, 1832),
        ("missingDedup", "violated", 1, 2028),
        ("missingSuccess", "open", 1, 1568),
        ("limited", "unknown", 2, 0),
    ]:
        pkg.select(check)
        record = pkg.explore(outcome, status)
        assert record["states"] == states and record["completed"] == (states > 0)
        print(check, outcome, states)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        fragments(Path(directory))
    with tempfile.TemporaryDirectory() as directory:
        retry(Path(directory))
