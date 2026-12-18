import json
from pathlib import Path

from conformance.run import ALUNAN, invoke


def check(source, *labels):
    data = f"// café\n{source}\n".encode()
    Path("case.alu").write_bytes(data)

    def location(token, message, after=""):
        token = token.encode()
        prefix = after.encode()
        start = data.index(token, data.index(prefix) + len(prefix))
        return dict(path="case.alu", start=start, end=start + len(token), message=message)

    expected = []
    if labels:
        primary, *related = [location(*label) for label in labels]
        expected.append(dict(primary, related=related))
    output = invoke(ALUNAN, "check", "--json", "case.alu", status=1 if labels else 0)
    if json.loads(output) != {"version": 1, "diagnostics": expected}:
        raise AssertionError((source, expected, output))


def diagnostics():
    writer = (Path(__file__).resolve().parents[3] / "examples/issue-api/src/json.alu").read_text()
    check(writer)
    call = "writeJson(id, version, title, open, "
    local = writer.replace(call + "0,", "let noEvent = 0;\n    " + call + "noEvent,")
    check(local, ("noEvent", "expected u64, found usize", call))
    check(local.replace("let noEvent =", "let noEvent: u64 ="))
    check(local.replace("let noEvent = 0;", "let noEvent = 0u64;"))

    planner = """struct Edge implements Copy { target: usize, at: usize }
struct Range implements Copy { first: usize, limit: usize }

fn first<T: Copy>(items: &[T], read: fn(T) -> usize) -> usize {
    if items.len() > 0 { return read(items[0]); }
    0
}

fn plan(edges: &[Edge], rows: &[Range]) -> Bool {
    let end = first(rows, rowLimit);
    first(edges, edgeTarget) < end
}

fn edgeTarget(edge: Edge) -> usize { edge.target }
fn rowLimit(row: Range) -> usize { row.limit }

fn sample() -> Bool {
    let edges = &[Edge { target: 3, at: 5 }];
    plan(edges, &[Range { first: 1, limit: 4 }])
}"""
    check(planner)
    check(planner.replace("rows: &[Range]", "rows"), ("rows", "expected `:`"))
    check(planner.replace("first(rows, rowLimit)", "first(rows, edgeTarget)"),
          ("edgeTarget", "callback `edgeTarget` does not match the parameter `read`"),
          ("fn edgeTarget(edge: Edge) -> usize", "callback declared here"))
    check(planner.replace("first(rows, rowLimit)", "first(edges, rowLimit)"),
          ("rowLimit", "callback `rowLimit` does not match the parameter `read`"),
          ("fn rowLimit(row: Range) -> usize", "callback declared here"))
    check(planner.replace("items[0]", "items[0u8]"), ("0u8", "expected usize, found u8"))
    edge = "Edge { target: 1, at: 4 }"
    check(planner.replace("Range { first: 1, limit: 4 }", edge),
          (edge, "expected Range, found Edge"))
    check(planner.replace("limit: 4", "limit: false"), ("false", "expected usize, found Bool"))

    accessor = """struct Hit<T> { line: usize, value: T }
fn value<T>(hit: Hit<T>) -> T { hit.value }
"""
    check(accessor + "fn index() -> u64 { value(Hit { line: 1, value: 7 }) }")
    annotated = accessor + """fn index() -> u64 {
    let hit: Hit<u64> = Hit { line: 1, value: 7 };
    value(move hit)
}"""
    check(annotated)
    inferred = annotated.replace(": Hit<u64>", "")
    check(inferred, ("move hit", "expected Hit<u64>, found Hit<usize>"))
    check(inferred.replace("-> u64", "-> usize"))
