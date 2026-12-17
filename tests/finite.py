"""Run after preparing the pinned libraries with lake build Retry in verification/protocol."""

import json
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

from stream_replay import compare_native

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
        text = re.sub(r'(?m)^check = ".*"$', f'check = "{check}"', self.declaration)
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
        if level == "evidence":
            assert all(e["link"] in ("conditional", "unlinked") for e in view["edges"])
        else:
            assert all(e["link"] == "unlinked" for e in view["edges"])
        return view

    def replay(self, status=0):
        return self.run("verify", "replay", self.trace, "--locked", status=status)

    def replay_json(self, status=0):
        result = self.run(
            "verify", "replay", self.trace, "--locked", "--json", status=status
        )
        return json.loads(result.stdout)


def read_operation(phase):
    return "NetReceive.readUntilBefore" if phase == 0 else "NetReceive.readBefore"


def check_interruptions(runs, phases, schedules):
    observed = []
    for run in runs:
        assert run["outcome"] == "matched", run["diagnostic"]
        fault = run["interruption"]
        events = run["events"]
        assert all(e["operation"] != "NetReceive.read" for e in events)
        if fault is None:
            # Upgrade, one fragmented message, then the peer's close.
            # Continuations and pings must not renew the read deadline.
            finish = len(phases) - 1
            assert [e["phase"] for e in events if e["operation"] == "NetReceive.deadline"] == [0, 1, finish]
            assert [e["phase"] for e in events if e["operation"] == "NetReceive.wait"] == [1, finish]
            assert all("stop" not in e for e in events)
            continue
        index = fault["phase"]
        cause = fault["stop"]
        observed.append((run["schedule"], index, cause, fault["after"]))
        (failed,) = (e for e in events if "stop" in e)
        assert failed["phase"] == index and failed["stop"] == cause
        assert failed["transferred"] == 0
        before = events[: failed["occurrence"] - 1]
        after = events[failed["occurrence"] :]
        assert all(e["phase"] == index for e in after)
        writing = cause in ("cancelWrite", "writeZero", "timeoutWrite")
        operation = "NetSend.writeBefore" if writing else read_operation(index)
        assert failed["operation"] == (
            "NetReceive.wait" if cause == "cancelWait" else operation
        )
        accepted = sum(
            e["transferred"]
            for e in before
            if e["phase"] == index and e["operation"] == operation
        )
        assert accepted == fault["after"]
        if index and cause in ("cancelWait", "cancelRead"):
            assert after[0]["operation"] == "NetSend.deadline"
            assert all(e["operation"] == "NetSend.writeBefore" for e in after[1:])
            assert sum(e["transferred"] for e in after) == 4
        else:
            assert not after, (fault, after)
    assert observed == [
        (schedule, i, fault["stop"], fault["after"])
        for schedule in schedules
        for i, phase in enumerate(phases)
        for fault in phase["interruptions"]
    ]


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
    assert record["coverage_intent"] == "server::server.alu::connection"
    assert record["completed"] and (record["states"], record["transitions"]) == (9, 14)
    assert "concrete" not in record
    replayed = pkg.replay_json()
    assert replayed["outcome"] == "established" and replayed["evidence"] == "replay"
    runs = [r for r in replayed["concrete"] if r["interruption"] is None]
    assert [r["schedule"] for r in runs] == record["stream"]["schedules"]
    steps = record["trace"]["steps"]
    phases = [
        record["stream"]["setup"],
        *(step["edge"]["wire"] for step in steps),
        record["stream"]["finish"],
    ]
    cases = [(phases, replayed["concrete"])]
    for path in replayed["additional_paths"]:
        cases.append(
            (
                [
                    record["stream"]["setup"],
                    *(step["edge"]["wire"] for step in path["trace"]["steps"]),
                    record["stream"]["finish"],
                ],
                path["concrete"],
            )
        )
    assert sum(len(results) for _, results in cases) == 258
    for exchanges, results in cases:
        assert [r["schedule"] for r in results if r["interruption"] is None] == record[
            "stream"
        ]["schedules"]
        check_interruptions(results, exchanges, record["stream"]["schedules"])
    assert bytes(phases[2]["output"]) == b"\x8a\x01?"
    assert bytes(phases[4]["output"]) == b"\x81\x02ab"
    for run in runs:
        assert run["outcome"] == "matched", run["diagnostic"]
        events = run["events"]
        assert events[0]["operation"] == "NetReceive.deadline"
        assert [e["occurrence"] for e in events] == list(range(1, len(events) + 1))
        for index, phase in enumerate(phases):
            requests = [e for e in events if e["phase"] == index]
            assert sum(e["operation"] == "NetSend.deadline" for e in requests) == bool(phase["output"])
            for op, key, limit in [
                (read_operation(index), "input", "read"),
                ("NetSend.writeBefore", "output", "write"),
            ]:
                transfers = [e for e in requests if e["operation"] == op]
                assert sum(e["transferred"] for e in transfers) == len(phase[key])
                assert all(
                    0 < e["transferred"] <= min(e["requested"], run["schedule"][limit])
                    for e in transfers
                )
                if op == "NetReceive.readUntilBefore":
                    data = bytes(phase[key])
                    for event in transfers:
                        chunk = data[:min(event["requested"], run["schedule"]["read"])]
                        end = chunk.find(b"\n")
                        count = len(chunk) if end < 0 else end + 1
                        assert event["transferred"] == count
                        data = data[count:]
                    assert not data
    assert len(runs[0]["events"]) < len(runs[1]["events"]) < len(runs[2]["events"])
    print(
        "Replayed upgrade, pong, fragmented echo and close with partial transfers",
        [len(r["events"]) for r in runs],
    )
    source = pkg.run("dump-c", "--locked", "--bin", "server").stdout
    compare_native(work, source, cases)
    proof = pkg.graph("evidence")
    assert proof["evidence"] == record and "concrete" not in record
    assert any(
        e["relation"] == "missing refinement"
        and e["link"] == "unlinked"
        and e["to"] == "implementation:" + record["coverage_intent"]
        for e in proof["edges"]
    )
    protocol = pkg.graph("protocol")
    assert protocol["evidence"] == record
    assert len(protocol["nodes"]) == 9 and len(protocol["edges"]) == 14
    assert any(
        e["from"] == e["to"] and e["event"]["action"] == "Continue"
        for e in protocol["edges"]
    )
    edges = {(e["from"], e["label"]): e for e in protocol["edges"]}
    covered = set()
    for path in [replayed, *replayed["additional_paths"]]:
        state = 0
        for step in path["trace"]["steps"]:
            assert step["source"] == state
            key = (state, step["edge"]["label"])
            edge = edges[key]
            assert edge["wire"] == step["edge"]["wire"]
            assert edge["to"] == step["edge"]["destination"]
            covered.add(key)
            state = edge["to"]
        assert protocol["nodes"][state]["terminal"]
    assert covered == edges.keys()
    print(
        "All 14 reachable transitions exercised, including repeated pings in both message types"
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

    steps[1]["edge"]["wire"]["output"][0] ^= 1
    pkg.trace.write_text(json.dumps(record))
    assert "step 2: observation mismatch" in pkg.replay(2).stderr
    server = work / "src/bin/server.alu"
    original = server.read_text()
    server.write_text(
        "use websocket::binaryMessage;\n"
        + original.replace(
            "let frame = message.frame();",
            "let wrong = binaryMessage(message.data()); let frame = wrong.frame();",
        )
    )
    pkg.explore("established", 0)
    mismatch = pkg.replay_json(1)
    assert mismatch["outcome"] == "established"
    for run in mismatch["concrete"]:
        fault = run["interruption"]
        if fault and (
            fault["phase"] < 4 or fault["phase"] == 4 and fault["stop"] == "cancelRead"
        ):
            assert run["outcome"] == "matched"
            continue
        assert run["outcome"] == "mismatch"
        assert (
            "step 4" in run["diagnostic"]
            and "expected 0x81, got 0x82" in run["diagnostic"]
        )
        assert "sendAll.alu" in run["events"][-1]["site"]
    server.write_text(original)
    print("Rejected edited pong and located incorrect echo in the Alunan handler")

    binary = work / "client"
    pkg.run("build", "--bin", "client", "--locked", "-o", binary)
    old = binary.stat()
    # The required witness only sends text. The other paths must still
    # reject this server when building a client in the same package.
    server.write_text(
        "use websocket::textMessage;\n"
        + original.replace(
            "let frame = message.frame();",
            """let wrong = match textMessage(message.data()) {
                Ok(text) => move text,
                Err(_) => { return Err(DeliveryError.Rejected); },
            };
            let frame = wrong.frame();""",
        )
    )
    result = json.loads(pkg.run("verify", "--locked", "--json", status=1).stdout)
    assert result["outcome"] == "established"
    assert all(r["outcome"] == "matched" for r in result["concrete"])
    for path in result["additional_paths"]:
        binary_start = (
            path["trace"]["steps"][0]["edge"]["event"]["action"] == "StartBinary"
        )
        for run in path["concrete"]:
            if run["interruption"] is None:
                if binary_start:
                    assert "expected 0x82, got 0x81" in run["diagnostic"]
                else:
                    assert run["outcome"] == "matched"
    for cmd in [
        ["check"],
        ["run", "--bin", "client"],
        ["build", "--bin", "client", "-o", binary],
    ]:
        failure = pkg.run(*cmd, "--locked", status=1)
        assert "StartBinary -> Continue -> Finish" in failure.stderr
        assert "expected 0x82, got 0x81" in failure.stderr
        assert binary.stat() == old
    server.write_text(original)
    print(
        "Binary replay blocked the always-text server despite a matching text witness"
    )
    pkg.select("clobbered")
    assert "stale model trace" in pkg.replay(status=2).stderr
    bad = pkg.explore("violated", 1)
    assert "deliver Binary" in bad["trace"]["steps"][-1]["edge"]["event"]["effect"]
    divergent = pkg.replay_json(1)
    assert divergent["outcome"] == "violated"
    assert all(
        "expected 0x82, got 0x81" in r["diagnostic"]
        for r in divergent["concrete"]
        if r["interruption"] is None
    )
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

    # The independent-session proof must also constrain the model's wire encoder.
    cases = work / "model/FragmentCases.lean"
    cases.write_text(cases.read_text().replace("then 129 else 130", "then 129 else 129"))
    pkg.select("interleaved")
    failure = pkg.run("check", "--locked", status=2)
    assert "FragmentCases.lean:" in failure.stderr and "unsolved goals" in failure.stderr
    assert "0 states, 0 transitions" in failure.stderr
    print("Lean rejected a text opcode for a binary reply before exploration")


def shutdown(work):
    shutil.copytree(APP / "src", work / "src")
    shutil.copy(APP / "alunan.toml", work)
    pkg = Package(work, APP / "model", APP / "fragments.toml")
    pkg.select("interleaved")
    binary = work / "client"
    pkg.run("build", "--bin", "client", "--locked", "-o", binary)
    old = binary.stat()
    server = work / "src/bin/server.alu"
    original = server.read_text()
    before, deliver = original.split("fn deliver", 1)
    server.write_text(
        "use websocket::CloseCode;\n"
        + before
        + "fn deliver"
        + deliver.replace(
            "frame.sendServer(stream).mapErr(DeliveryError.Forward)",
            """match frame.sendServer(stream) {
                Ok(_) => Ok(()),
                Err(cause) => {
                    let close = CloseCode.Normal.frame();
                    discard close.sendServer(stream);
                    Err(DeliveryError.Forward(move cause))
                },
            }""",
            1,
        )
    )
    for cmd in [
        ["check"],
        ["run", "--bin", "client"],
        ["build", "--bin", "client", "-o", binary],
    ]:
        failure = pkg.run(*cmd, "--locked", status=1)
        assert "established on finite model" in failure.stderr
        assert "matched 204 of 258 runs" in failure.stderr
        assert "write after terminal write failure" in failure.stderr
        assert binary.stat() == old
    print("A close after a partial echo blocked check, client launch and installation")
    server.write_text(original)
    frames = work / "src/frames.alu"
    original = frames.read_text()
    frames.write_text(
        original.replace(
            "session.fail(stream, CloseCode.GoingAway);",
            "session.fail(stream, CloseCode.Normal);",
        )
    )
    result = json.loads(pkg.run("verify", "--locked", "--json", status=1).stdout)
    assert result["outcome"] == "established"
    mismatches = [
        r
        for path in [result, *result["additional_paths"]]
        for r in path["concrete"]
        if r["outcome"] == "mismatch"
    ]
    assert len(mismatches) == 54
    for run in mismatches:
        assert run["interruption"]["stop"] in ("cancelRead", "cancelWait")
        assert "expected 0xe9, got 0xe8" in run["diagnostic"]
    print("Caught a wrong shutdown code after cancelled reads and waits")
    frames.write_text(
        original.replace("session.fail(stream, CloseCode.GoingAway);", "")
    )
    explained = pkg.run("verify", "explain", pkg.claim, "--locked", status=1)
    assert "returned before finishing the exchange" in explained.stderr
    print("Caught an omitted shutdown close")


def stream_limits(work):
    shutil.copytree(APP / "src", work / "src")
    shutil.copy(APP / "alunan.toml", work)
    pkg = Package(work, APP / "model", APP / "fragments.toml")
    pkg.manifest.write_text(
        pkg.header
        + "\n"
        + pkg.declaration.replace("server.alu::connection", "server.alu::main")
    )
    assert (
        "TCP replay requires fn(&TcpStream)"
        in pkg.run("verify", "lock", status=2).stderr
    )
    server = work / "src/bin/server.alu"
    original = server.read_text()
    pkg.manifest.write_text(pkg.header + "\n" + pkg.declaration)
    header, connection = original.split("fn connection", 1)
    server.write_text(
        "use std::io::Stdout;\n"
        + header
        + "fn connection"
        + connection.replace("needs ", "needs Stdout, ")
    )
    assert "TCP replay allows only" in pkg.run("verify", "lock", status=2).stderr
    server.write_text(
        original.replace(
            "    match acceptUpgrade",
            """    let mut i = 0;
    while i < 4097 { discard NetReceive.wait(stream); i += 1; }
    match acceptUpgrade""",
        )
    )
    pkg.select("interleaved")
    pkg.explore("established", 0)
    limited = pkg.replay_json(2)
    assert limited["outcome"] == "established"
    assert "262144 requests across paths" in limited["replay_diagnostic"]
    for run in limited["concrete"]:
        assert run["outcome"] == "unknown"
        assert len(run["events"]) == run["request_limit"] == 4096
    print(
        "Rejected a launch root and kept the model result at the stream request limit"
    )
    server.write_text(
        original.replace(
            "    match acceptUpgrade",
            """    let limit = match NetSend.deadline(stream, 0u32) {
        Ok(value) => move value, Err(_) => { return (); },
    };
    let mut buffer = [0u8; 1048576];
    let mut i = 0;
    while i < 8 {
        discard NetSend.writeBefore(stream, &limit, &buffer[0..1048576]);
        i += 1;
    }
    match acceptUpgrade""",
        )
    )
    limited = json.loads(pkg.run("verify", "--locked", "--json", status=2).stdout)
    assert limited["outcome"] == "established"
    for run in limited["concrete"]:
        assert run["outcome"] == "unknown"
        assert run["work"] >= 7 * 1048576
        assert len(run["events"]) < 9
        assert all(e["transferred"] == 0 for e in run["events"])
    print("Replay charged requested bytes even when no write completed")
    server.write_text(original)
    handshake = work / "src/handshake.alu"
    headers = handshake.read_text()
    handshake.write_text(headers.replace("deadline(stream, 10000u32)", "deadline(stream, 0u32)"))
    expired = json.loads(pkg.run("verify", "--locked", "--json", status=1).stdout)
    assert expired["outcome"] == "established"
    for run in expired["concrete"]:
        assert run["outcome"] == "mismatch"
        assert "returned before finishing the exchange" in run["diagnostic"]
        assert [(e["operation"], e["transferred"]) for e in run["events"]] == [
            ("NetReceive.deadline", 0),
            ("NetReceive.readUntilBefore", 0),
        ]
    print("Expired upgrade deadline stopped replay before the first byte")
    handshake.write_text(headers.replace("writeDeadline(stream, 10000u32)", "writeDeadline(stream, 0u32)"))
    expired = json.loads(pkg.run("verify", "--locked", "--json", status=1).stdout)
    assert expired["outcome"] == "established"
    for run in expired["concrete"]:
        fault = run["interruption"]
        if fault and fault["phase"] == 0 and fault["stop"] in ("timeoutRead", "cancelRead", "eof"):
            assert run["outcome"] == "matched"
            continue
        assert run["outcome"] == "mismatch"
        assert [(e["operation"], e["transferred"]) for e in run["events"][-2:]] == [
            ("NetSend.deadline", 0),
            ("NetSend.writeBefore", 0),
        ]
    print("Expired reply deadline stopped replay before the first write")
    handshake.write_text(headers)
    model = work / "model/Fragments.lean"
    cases = work / "model/FragmentCases.lean"
    # Safety still holds. The text witness can finish, but the binary
    # branch now permits only pings and nonfinal continuations.
    model.write_text(
        model.read_text().replace(
            "action Finish {\n  require active ≠ Idle",
            "action Finish {\n  require active = Text",
        )
    )
    cases.write_text(
        cases.read_text().replace(
            "| .Finish =>\n    guard (s.active != .Idle)",
            "| .Finish =>\n    guard (s.active == .Text)",
        )
    )
    pkg.select("interleaved")
    pkg.explore("established", 0)
    incomplete = pkg.replay_json(2)
    assert incomplete["outcome"] == "established"
    assert "no path to a terminal state" in incomplete["replay_diagnostic"]
    assert all(r["outcome"] == "matched" for r in incomplete["concrete"])
    assert "Incomplete TCP replay" in pkg.run("check", "--locked", status=2).stderr
    print("A nonterminating binary branch failed check despite a matching text witness")


def check_receipts(pkg, record):
    proof = pkg.graph("evidence")
    assert proof["evidence"] == record
    model = "model:" + record["subject_digest"]
    assert any(
        e["from"] == model
        and e["to"] == "assumption:Durable receipts"
        and e["link"] == "conditional"
        for e in proof["edges"]
    )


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
    proof = pkg.graph("evidence", 1)
    assert proof["evidence"] == duplicate
    sites = {e["from"]: e["to"] for e in proof["edges"] if e["relation"] == "site"}
    assert sites == {
        "occurrence:" + str(step["occurrence"]): "model site:"
        + step["edge"]["event"]["site"]
        for step in duplicate["trace"]["steps"]
    }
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
        if check == "twoWorkers":
            check_receipts(pkg, record)
        if check == "limited":
            proof = pkg.graph("evidence", 2)
            assert proof["evidence"] == record
            assert not any(n["kind"] == "occurrence" for n in proof["nodes"])
            assert all(
                e["link"] == "unlinked"
                for e in proof["edges"]
                if e["from"].startswith("claim:")
            )
        print(check, outcome, states)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        fragments(Path(directory))
    with tempfile.TemporaryDirectory() as directory:
        shutdown(Path(directory))
    with tempfile.TemporaryDirectory() as directory:
        stream_limits(Path(directory))
    with tempfile.TemporaryDirectory() as directory:
        retry(Path(directory))
