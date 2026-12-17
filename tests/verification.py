"""Run the reviewed WebSocket proof on macOS with Lean 4.36.0 installed by elan."""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "examples/websocket"
ALUNAN = ROOT / "target/debug/alunan"


def verify(work):
    shutil.copytree(APP / "src", work / "src")
    # Only the required server claim brings this module into a client build.
    server = work / "src/bin/server.alu"
    server.write_text(server.read_text() + "\nmod extra;\n")
    module = work / "src/bin/extra/mod.alu"
    module.parent.mkdir()
    module.write_text("pub fn flag(x: Bool) -> Bool { x == x }")
    client = work / "src/bin/client.alu"
    client.write_text(client.read_text() + "\nfn same(n: u8) -> Bool { n == n }\n")
    shutil.copytree(
        APP / "verify", work / "verify", ignore=shutil.ignore_patterns(".lake")
    )
    manifest = work / "alunan.toml"
    original = (APP / "alunan.toml").read_text()
    manifest.write_text(original + "\n" + (APP / "verification.toml").read_text())

    def run(*args, status=0, trust="", **env):
        proc = subprocess.run(
            [ALUNAN, *args],
            cwd=work,
            text=True,
            capture_output=True,
            check=False,
            env={**os.environ, "ALUNAN_VERIFY_TRUST": trust, **env},
        )
        if proc.returncode != status:
            raise AssertionError(
                f"{args} returned {proc.returncode}, expected {status}\n"
                f"{proc.stdout}{proc.stderr}"
            )
        return proc

    def lock():
        # This test controls every file in this private copy, including mutations.
        package, name, token = run("verify", "lock").stdout.split()
        assert (package, name) == ("websocket", "version") and len(token) == 64
        return token

    def evidence(*args, trust, status=0):
        report = json.loads(
            run(
                "verify", *args, "--locked", "--json", status=status, trust=trust
            ).stdout
        )
        assert report["version"] == 1 and report["package"] == "websocket"
        assert report["claim"] == "version" and report["evidence"] == "kernel"
        assert report["outcome"] == ["established", "open", "error"][status]
        assert ("audit" in report) == (status == 0)
        return report

    graph_args = ("verify", "graph", "version", "--level", "evidence", "--locked")

    def graph(trust, status=0):
        result = run(*graph_args, "--json", status=status, trust=trust)
        view = json.loads(result.stdout)
        assert view["version"] == 1 and view["level"] == "evidence"
        assert not view["truncated"]
        ids = [node["id"] for node in view["nodes"]]
        assert ids == sorted(set(ids))
        assert all(e["from"] in ids and e["to"] in ids for e in view["edges"])
        if status:
            assert all(e["link"] == "unlinked" for e in view["edges"])
            assert "missing proof:Version.rejectLongVersion" in ids
        return view

    extracted = run("verify", "extract", "version", ELAN_HOME=work / "missing").stdout
    assert (
        extracted
        == run(
            "dump-lean", "--bin", "server", "--item", "handshake.alu::validVersion"
        ).stdout
    )
    for action in ("check", "lint"):
        assert "stale" in run(action, "--locked", status=2).stderr
    token = lock()
    assert "untrusted proof" in evidence(trust="", status=2)["diagnostic"]
    assert (
        "requires leanprover"
        in run(
            "check", "--locked", status=2, trust=token, ELAN_HOME=work / "missing"
        ).stderr
    )
    cold = evidence("explain", "version", trust=token)
    assert cold["audit"]["theorem"] == "Version.rejectLongVersion"
    assert (
        cold["audit"]["statement"] == "Specification.rejectLongVersion Subject.program"
    )
    assert cold["assumptions"] == cold["bounds"] == []
    assert evidence(trust=token) == cold
    assert graph("", 2)["evidence"]["outcome"] == "error"
    view = graph(token)
    assert view["evidence"] == cold
    theorem = "theorem:Version.rejectLongVersion"
    spec = "definition:Specification.rejectLongVersion"
    assert any(
        e["from"] == theorem and e["relation"] == "signature" and e["to"] == spec
        for e in view["edges"]
    )
    assert any(
        e["from"] == spec
        and ["Alunan.V3.Program.run", "Alunan"] in e.get("references", [])
        for e in view["edges"]
    )
    assert {
        e["to"]
        for e in view["edges"]
        if e["from"] == theorem and e["relation"] == "transitive axiom"
    } == {"axiom:" + ax for ax in cold["audit"]["axioms"]}
    assert run(*graph_args, trust=token).stdout.startswith("flowchart TD\n")
    print("Locked proof matched the extracted server graph and repeated suite result")

    source = work / "src/handshake.alu"
    text = source.read_text()
    source.write_text(
        "// moved definition\n"
        + text
        + "\nmod extra { pub fn flag() -> Bool { true } }\n"
    )
    moved = evidence("prove", "version", trust=token)
    assert moved["sites"] != cold["sites"]
    assert moved["subject_digest"] == cold["subject_digest"]
    relocated = graph(token)
    assert relocated["evidence"] == moved
    assert relocated["nodes"] == view["nodes"] and relocated["edges"] == view["edges"]
    source.write_text(text)
    args = ("--locked", "--bin", "client")
    host = {"ALUNAN_CONNECT": "127.0.0.1:12345"}
    binary = work / "target" / cold["target"] / "websocket/client"
    assert "warning[alunan/" not in run("check", *args, trust=token).stderr
    warning = "warning[alunan/self_comparison]"
    selected = run("lint", *args, trust=token).stderr
    assert selected.count(warning) == 1 and "src/bin/client.alu:" in selected, selected
    workspace = run("lint", "--workspace", "--locked", trust=token).stderr
    assert workspace.count(warning) == 2 and selected in workspace, workspace
    assert "src/bin/extra/mod.alu:" in workspace, workspace
    assert not binary.exists() and not binary.with_name("server").exists()
    print("Only selected roots reported warnings after the required proof passed")
    run("build", *args, trust=token)
    assert binary.exists() and not binary.with_name("server").exists()
    assert "Usage: client" in run("run", *args, trust=token, status=2, **host).stderr
    print("Client selection checked the server claim and only installed the client")

    proof = work / "verify/Version.lean"
    alias = work / "proof-alias"
    alias.hardlink_to(proof)
    project = work / "proof-dir"
    project.symlink_to(proof.parent, target_is_directory=True)
    server_alias = work / "server-alias"
    server_alias.hardlink_to(module)
    for path in (proof, alias, project / "client", server_alias):
        before = path.read_bytes() if path.exists() else None
        error = run("build", *args, "-o", path, status=2, trust=token).stderr
        assert "cannot replace" in error, error
        assert (path.read_bytes() if path.exists() else None) == before
    print("The checked proof and its project survived conflicting client outputs")

    installed = binary.stat()
    source.write_text(text.replace("value.len() > 3", "value.len() > 4"))
    for action in ("check", "lint", "build", "run"):
        err = run(action, *args, trust=token, status=1, **host).stderr
        assert "version open" in err and "Usage: client" not in err, err
        assert "warning[alunan/" not in err, err
        assert binary.stat() == installed
    assert graph(token, 1)["evidence"]["outcome"] == "open"
    source.write_text(text)
    print("Changed limit blocked warnings, installation and execution")

    proof = work / "verify/Version.lean"
    good = proof.read_text()
    helper = work / "verify/Helper.lean"
    helper.write_text("import Specification\n")
    proof.write_text(good.replace("import Specification", "import Helper"))
    assert "stale" in evidence(trust=token, status=2)["diagnostic"]
    updated = lock()
    assert "untrusted" in evidence(trust=token, status=2)["diagnostic"]
    assert evidence(trust=updated)["audit"] == cold["audit"]
    helper.write_text(
        good.replace("Version.rejectLongVersion", "Aux.long")
        + "\ntheorem Aux.unused : True := trivial\n"
    )
    proof.write_text(
        "import Helper\ntheorem Version.rejectLongVersion : "
        "Specification.rejectLongVersion Subject.program := Aux.long\n"
    )
    assert graph(updated, 2)["evidence"]["outcome"] == "error"
    updated = lock()
    expanded = graph(updated)
    nodes = {n["id"]: n for n in expanded["nodes"]}
    assert "theorem:Aux.unused" not in nodes
    assert nodes["theorem:Aux.long"]["module"] == "Helper"
    assert any(
        e["from"] == theorem
        and e["to"] == "theorem:Aux.long"
        and e["relation"] == "proof"
        for e in expanded["edges"]
    )
    assert all(
        e["to"] != "theorem:Aux.long" for e in expanded["edges"] if e["from"] == spec
    )
    assert graph(updated) == expanded
    print(
        "The proof graph follows checked terms across namespaces and omits unused helpers"
    )
    helper.write_text("import Specification\n-- changed\n")
    assert "stale" in evidence(trust=updated, status=2)["diagnostic"]

    proof.write_text(
        "import Specification\nimport Subject\n"
        "theorem Version.rejectLongVersion : True := trivial\n"
    )
    wrong = evidence(trust=lock(), status=1)
    assert "Specification.rejectLongVersion" in wrong["diagnostic"]
    # The theorem above has no axioms and matches this specification by reduction.
    specification = work / "verify/Specification.lean"
    saved = specification.read_text()
    specification.write_text(
        "import Alunan\n"
        "axiom hidden : Prop\n"
        "def ignorePremise (_ : Prop) : Prop := True\n"
        "def Specification.rejectLongVersion (_ : Alunan.V3.Program) : Prop := ignorePremise hidden\n"
    )
    hidden = lock()
    assert (
        "forbidden axiom hidden"
        in run("check", "--locked", status=1, trust=hidden).stderr
    )
    assert "forbidden axiom hidden" in graph(hidden, 1)["evidence"]["diagnostic"]
    specification.write_text(saved)
    print(
        "Both check and graph rejected a forbidden axiom used only by the specification"
    )
    proof.write_text(good.split(":= by")[0] + ":= by sorry\n")
    assert "forbidden axiom sorryAx" in evidence(trust=lock(), status=1)["diagnostic"]
    print(
        "Proof imports invalidated trust, and unrelated or unfinished theorems failed"
    )

    second = (
        (APP / "verification.toml")
        .read_text()
        .replace("[verify.version]", "[verify.extra]")
    )
    manifest.write_text(manifest.read_text() + "\n" + second)
    approvals = {
        name: token
        for _, name, token in (
            line.split() for line in run("verify", "lock").stdout.splitlines()
        )
    }
    suite = run("verify", "--locked", "--json", status=2, trust=approvals["version"])
    outcomes = {
        r["claim"]: r["outcome"] for r in map(json.loads, suite.stdout.splitlines())
    }
    assert outcomes == {"version": "open", "extra": "error"}
    print("Both failed claims reported and the higher status returned")

    manifest.write_text(original)
    assert "stale" in run("check", "--locked", status=2).stderr
    run("verify", "lock", ELAN_HOME=work / "missing")
    run("check", "--locked", ELAN_HOME=work / "missing")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        verify(Path(directory))
