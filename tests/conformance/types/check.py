from run import check


def diagnostics():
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
          ("edgeTarget", "callback `edgeTarget` does not match the parameter `read`"))
    check(planner.replace("first(rows, rowLimit)", "first(edges, rowLimit)"),
          ("rowLimit", "callback `rowLimit` does not match the parameter `read`"))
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
