"""Use the same pinned Veil installation as tests/finite.py."""

import json
import shutil
import tempfile
from pathlib import Path

from finite import APP, VERIFY, Package


def actions(trace):
    return [step["edge"]["event"]["action"] for step in trace["steps"]]


def websocket(work):
    shutil.copytree(APP / "src", work / "src")
    shutil.copy(APP / "alunan.toml", work)
    return Package(work, APP / "model", APP / "progress.toml")


def required_delivery(work):
    pkg = websocket(work)
    pkg.select("endless")
    failure = pkg.run("check", "--locked", status=1)
    assert "violated on finite model" in failure.stderr
    assert "Safety Fragments.sameType established" in failure.stderr
    assert "always eventually not FragmentCases.pending: violated" in failure.stderr
    pkg.select("eventuallyFinal")
    pkg.run("check", "--locked")
    print("Package check required progress as well as safety")


def delivery(work):
    pkg = websocket(work)
    pkg.manifest.write_text(
        pkg.header
        + "\n"
        + (APP / "fragments.toml").read_text()
        + 'progress = "FragmentCases.pending"\n'
    )
    assert "separate model claim" in pkg.run("verify", "lock", status=2).stderr
    pkg.select("endless")
    failure = pkg.explore("violated", 1)
    trace = failure["trace"]
    assert failure["progress"]["safety"] == "established"
    assert actions(trace) == ["StartText", "Continue"] and trace["cycle_start"] == 1
    assert pkg.replay_json(1)["trace"] == trace
    print("Replayed a never-ending message")
    proof = pkg.graph("evidence", 1)
    assert proof["evidence"] == failure
    assert [e["to"] for e in proof["edges"] if e["relation"] == "cycle entry"] == [
        "occurrence:2"
    ]
    graph = pkg.graph("trace", 1)
    assert [n["pending"] for n in graph["nodes"]] == [False, True, True]
    assert graph["nodes"][-1]["state"] == graph["nodes"][1]["state"]
    drawing = pkg.run(
        "verify", "graph", pkg.claim, "--level", "trace", "--locked", status=1
    )
    assert "n2 -. repeat .-> n1" in drawing.stdout
    for start in [0, 2]:
        trace["cycle_start"] = start
        pkg.trace.write_text(json.dumps(failure))
        assert "cycle must close" in pkg.replay(2).stderr
    trace["cycle_start"] = 1
    failure["progress"]["weak_fair"] = ["Fragments.Label.Finish"]
    pkg.trace.write_text(json.dumps(failure))
    assert "does not reproduce" in pkg.replay(2).stderr
    print("Rejected changed cycle boundaries and fairness")
    pkg.select("eventuallyFinal")
    success = pkg.explore("established", 0)
    assert success["progress"]["result"]["product_states"] == 13
    assert len(success["progress"]["weak_fair"]) == 1
    proof = pkg.graph("evidence")
    assert [
        n["label"] for n in proof["nodes"] if n["kind"] == "weak fairness"
    ] == success["progress"]["weak_fair"]
    assert "cycle_start" not in success["trace"]
    print("Delivery requires eventual Finish")
    model = work / "model/FragmentCases.lean"
    model.write_text(model.read_text().replace(":= s.active != .Idle", ":= false"))
    pkg.select("eventuallyFinal")
    assert "enters and clears" in pkg.explore("open", 1)["diagnostic"]
    print("Rejected a vacuous progress witness")


def settlement(work):
    (work / "src").mkdir()
    (work / "src/main.alu").write_text("fn main() -> Unit {}")
    (work / "alunan.toml").write_text('[package]\nname="protocol"\nversion="1.0.0"\n')
    pkg = Package(work, VERIFY / "protocol", VERIFY / "progress.toml")
    pkg.select("fair")
    graph = pkg.graph("protocol")
    proof = graph["evidence"]
    assert proof["outcome"] == "established"
    assert (proof["states"], proof["transitions"]) == (1832, 8253)
    assert proof["progress"]["result"]["product_states"] == 1845
    fair = set(proof["progress"]["weak_fair"])
    # Removing any one premise admits an infinite Postpone loop at a state
    # where that action alone is both enabled and subject to fairness.
    enabled = {n["id"]: set() for n in graph["nodes"] if n["pending"]}
    for edge in graph["edges"]:
        if edge["from"] in enabled:
            enabled[edge["from"]].add(edge["label"])
    assert all("Retry.Label.Postpone" in labels for labels in enabled.values())
    sole = [labels & fair for labels in enabled.values() if len(labels & fair) == 1]
    assert set.union(*sole) == fair and len(fair) == 16
    print("All 16 fairness assumptions have a reachable starvation witness")
    for case, loop in [
        ("delayed", "Postpone"),
        ("noProvider", "Postpone"),
        ("spinning", "RetryLocal"),
    ]:
        pkg.select(case)
        record = pkg.explore("violated", 1)
        assert record["progress"]["safety"] == "established"
        trace = record["trace"]
        path = actions(trace)
        assert path[trace["cycle_start"] :] == [loop], path
        if case == "noProvider":
            assert "Send" in path and not any(
                "Commit" in label for label in record["progress"]["weak_fair"]
            )
            assert pkg.replay_json(1)["trace"] == trace
        print(case, path)
    pkg.select("limited")
    cutoff = pkg.explore("unknown", 2)
    assert not cutoff["completed"] and "progress" not in cutoff
    print("A cutoff supplies no temporal verdict")


if __name__ == "__main__":
    for test in (required_delivery, delivery, settlement):
        with tempfile.TemporaryDirectory() as directory:
            test(Path(directory))
