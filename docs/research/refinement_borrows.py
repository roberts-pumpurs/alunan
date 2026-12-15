# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "z3-solver==5.5.0.0"]
# ///
"""One live view, two distinct buffers and a conditional clear before the read."""

import argparse
from statistics import median
from time import perf_counter

import z3
from indexing import COMPARE, PARSER
from lark import Token, Tree

MAX = 2**64 - 1
# Each expression supplies a guard in the same fixed fragment.
FRAGMENT = """fn probe() -> Unit {{
    let line = if {choice} {{ left.bytes() }} else {{ right.bytes() }}
    {change}
    if {guard} {{ {target}.clear() }}
    inspect(line)
}}
"""


def expression(node, env):
    if isinstance(node, Token):
        return env[str(node)]
    match node.data, node.children:
        case "unary", ["!", value]:
            return z3.Not(expression(value, env))
        case "comparison", [a, op, b]:
            return COMPARE[op](expression(a, env), expression(b, env))
        case "expr", terms if all(op == "&&" for op in terms[1::2]):
            return z3.And(*(expression(term, env) for term in terms[::2]))
        case _:
            raise ValueError(node)


def conflict(choice, target, guard, change=""):
    source = FRAGMENT.format(choice=choice, target=target, guard=guard, change=change)
    fn = next(PARSER.parse(source).find_data("function"))
    body = [s for s in fn.children[-1].children if isinstance(s, Tree)]
    selection, *updates, write, _ = body
    nums = z3.Ints("index mid next lower")
    env = {str(n): n for n in nums}
    env.update(takeLeft=z3.Bool("takeLeft"), other=z3.Bool("other"))
    selected = expression(selection.children[-1].children[1], env)
    borrowed = selected if target == "left" else z3.Not(selected)
    for stmt in updates:
        match stmt.data, stmt.children:
            case "assign", ["index", "=", "next"]:
                env["index"] = env["next"]
            case _:
                raise ValueError(stmt)
    clearing = expression(write.children[1], env)

    # These are the only immutable Boolean inputs in the fragment.
    # Check their identities and polarities before querying the solver.
    def literal(value):
        positive = True
        while z3.is_not(value):
            value = value.arg(0)
            positive = not positive
        for name in ("takeLeft", "other"):
            if value.eq(env[name]):
                return name, positive
        return None

    if flag := literal(borrowed):
        name, positive = flag
        if literal(clearing) == (name, not positive):
            return None
    bounds = [z3.And(n >= 0, n <= MAX) for n in nums]
    return z3.And(*bounds, borrowed, clearing)


def check(solver, query):
    if query is None:
        return "boolean", ""
    result = solver.check(query)
    if result == z3.unsat:
        return "proved", ""
    if result == z3.sat:
        return "conflict", str(solver.model())
    return "inconclusive", solver.reason_unknown()


def cases():
    yield "same flag", ("takeLeft", "right", "takeLeft"), "boolean"
    yield "opposite arm", ("takeLeft", "left", "!takeLeft"), "boolean"
    yield "negated choice", ("!takeLeft", "right", "!takeLeft"), "boolean"
    yield "wrong buffer", ("takeLeft", "left", "takeLeft"), "conflict"
    yield "unrelated flag", ("takeLeft", "right", "other"), "conflict"
    yield "saved flag", ("takeLeft", "right", "takeLeft", "index = next"), "boolean"
    yield "complement", ("index < mid", "left", "mid <= index"), "proved"
    yield "equality overlaps", ("index <= mid", "left", "mid <= index"), "conflict"
    yield (
        "transitive",
        ("index < mid", "left", "mid <= lower && lower <= index"),
        "proved",
    )
    yield "missing link", ("index < mid", "left", "lower <= index"), "conflict"
    yield (
        "new index",
        ("index < mid", "left", "mid <= index", "index = next"),
        "conflict",
    )
    yield (
        "same text, new value",
        ("index < mid", "right", "index < mid", "index = next"),
        "conflict",
    )


def benchmark(queries):
    # Reuse one solver per batch. Use a fresh midpoint at each site.
    mid = z3.Int("mid")
    sites = []
    for i in range(1000):
        query, expected = queries[i % len(queries)]
        sites.append((z3.substitute(query, (mid, z3.Int(f"mid_{i}"))), expected))
    for count in (1, 100, 1000):
        times = []
        for _ in range(11):
            solver = z3.Solver()
            start = perf_counter()
            for query, expected in sites[:count]:
                actual, _ = check(solver, query)
                if actual != expected:
                    raise AssertionError(actual)
            times.append((perf_counter() - start) * 1000)
        print(f"n={count}, median {median(times):.3f} ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bench", action="store_true")
    args = parser.parse_args()
    solver = z3.Solver()
    queries = []
    for label, inputs, expected in cases():
        query = conflict(*inputs)
        actual, witness = check(solver, query)
        print(label, actual, witness)
        if actual != expected:
            raise AssertionError(label)
        if expected == "proved":
            queries.append((query, expected))
    limited = z3.Solver()
    limited.set(rlimit=1)
    result, _ = check(limited, conflict("index < mid", "left", "mid <= index"))
    print("exhausted budget", result)
    if result != "inconclusive":
        raise AssertionError(result)
    if args.bench:
        benchmark(queries)
