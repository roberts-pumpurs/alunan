"""Follow the checked request bound through the installed handler refinement."""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from lean import ALUNAN, LIB, ROOT


def request_bound(work):
    (work / "alunan.toml").write_text("""[package]
name = "report"
version = "1.0.0"

[verify.requests]
kind = "lean"
root = "report::installed"
project = "verify"
spec = "ReportAction.atMostOnce"
proof = "Refinement.oneRequest"
""")
    (work / "src").mkdir()
    definitions = (ROOT / "examples/line.alu").read_text().split("fn main<", 1)[0]
    (work / "src/main.alu").write_text(
        definitions + (LIB / "handlers.alu.in").read_text()
    )
    project = work / "verify"
    project.mkdir()
    for name in ["lake-manifest.json", "lakefile.toml", "lean-toolchain"]:
        shutil.copy(ROOT / "examples/websocket/verify" / name, project)
    for name in [
        "Occurrence",
        "MatchModel",
        "Matcher",
        "Installed",
        "ReportAction",
        "Refinement",
    ]:
        shutil.copy(LIB / f"{name}.lean", project)
    (project / "MatcherTarget.lean").write_text("""import Subject
namespace Matcher
abbrev index := 3
abbrev body := (Subject.program.lookup index).get (by decide +kernel)
end Matcher
""")

    def graph(status):
        _, _, trust = subprocess.check_output(
            [ALUNAN, "verify", "lock"], cwd=work, text=True
        ).split()
        result = subprocess.run(
            [
                ALUNAN,
                "verify",
                "graph",
                "requests",
                "--level",
                "evidence",
                "--locked",
                "--json",
            ],
            cwd=work,
            text=True,
            capture_output=True,
            check=False,
            env={**os.environ, "ALUNAN_VERIFY_TRUST": trust},
        )
        assert result.returncode == status, result.stderr + result.stdout[-3000:]
        return json.loads(result.stdout)

    view = graph(0)
    edges = {(e["from"], e["relation"], e["to"]) for e in view["edges"]}
    assert (
        "theorem:Refinement.oneRequest",
        "proof",
        "theorem:Refinement.reportRefines",
    ) in edges
    assert (
        "theorem:Refinement.oneRequest",
        "proof",
        "theorem:ReportAction.transfer",
    ) in edges
    assert (
        "theorem:ReportAction.transfer",
        "signature",
        "definition:ReportAction.refines",
    ) in edges
    assert (
        "theorem:ReportAction.transfer",
        "proof",
        "theorem:ReportAction.singleRequest",
    ) in edges
    assert (
        "theorem:Refinement.reportRefines",
        "proof",
        "theorem:Installation.installedCorrect",
    ) in edges
    print("Traced the request bound through the model lemma and the installed handlers")
    proof = project / "Refinement.lean"
    text = proof.read_text().replace("theorem reportRefines", "theorem removed")
    proof.write_text(text)
    gap = graph(1)
    assert "reportRefines" in gap["evidence"]["diagnostic"]
    assert all(e["link"] == "unlinked" for e in gap["edges"])
    print("Removing the refinement left the request bound open")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        request_bound(Path(directory))
