import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


def checker(alunan):
    def check(source, *labels):
        path = Path("checker.alu")
        data = ("// café\n" + source).encode()
        path.write_bytes(data)

        def location(expression, message, after=""):
            token = expression.encode()
            prefix = after.encode()
            start = data.index(token, data.index(prefix) + len(prefix))
            return {"path": str(path), "start": start, "end": start + len(token), "message": message}

        diagnostics = []
        if labels:
            primary, *related = [location(*label) for label in labels]
            diagnostics.append(dict(primary, related=related))
        result = subprocess.run([alunan, "check", "--json", path], input=b"",
                                capture_output=True, timeout=120)
        if result.returncode != (1 if labels else 0) or result.stderr:
            raise AssertionError((source, result))
        report = json.loads(result.stdout)
        if report != {"version": 1, "diagnostics": diagnostics}:
            raise AssertionError((source, diagnostics, report))

    graph = (ROOT / "examples/task-graph/src/graph.alu").read_text()
    check(graph)

    edge = graph.index("fn edge(")
    signature = graph[edge:graph.index(" {", edge)]
    check(graph.replace("required(reference(data, i, 0))?", "reference(data, i, 0)?"),
          ("?", "cannot propagate Lookup here", "reference(data, i, 0)"),
          (signature, "this boundary returns Result<usize, GraphError> and cannot return Lookup"))

    check(graph.replace("match move result", "match result"),
          ("result", "use move to transfer a Result", "match "))
    check(graph.replace("Ok(move span)", "Ok(copy span)"))
    check(graph.replace("Ok(move span)", "Ok(span)"),
          ("span", "use move to transfer a struct or copy to duplicate a Copy value", "Ok(span) => Ok("))

    arm = "        Err(Lookup.Invalid(at)) => Err(GraphError.At(at, Problem.InvalidSpan)),\n"
    incomplete = graph.replace(arm, "")
    start = incomplete.index("match move result")
    match = incomplete[start:incomplete.index("}", start) + 1]
    check(incomplete, (match, "missing match arm for Err(Lookup.Invalid(_))"))

    step = (ROOT / "tests/programs/issue-step.alu").read_text()
    check(step)
    check(step.replace("match move step", "match step"),
          ("step", "transfer the enum with `move step` or inspect the enum with `match &step`", "match "))

    csv = (ROOT / "examples/document-records/src/csv.alu").read_text()
    check(csv)
    check(csv.replace("quotes]) else", "quotes])? else"),
          ("?", "`?` forwards the error before let-else can match it"))
    check(csv.replace("else { return Err(CsvError.Full); }", "else {}"),
          ("else {}", "let-else failure block must diverge, this path falls through"),
          ("Ok(digits)", "`digits` would be unbound"))
