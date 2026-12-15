# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "z3-solver==5.5.0.0"]
# ///
"""Check direct views of one byte slice. Both views stay live until useBoth."""

from itertools import product

import z3
from indexing import PARSER
from lark import Tree
from refinement_borrows import MAX, check, expression

FRAGMENT = """fn probe() -> Unit {{
    if {guard} {{
        let a = {first}
        {update}
        let b = {second}
        useBoth(a, b)
    }}
}}
"""


def view(node, env):
    match node.data, node.children:
        case "unary", ["&", "mut", access]:
            mutable = True
        case "unary", ["&", access]:
            mutable = False
        case _:
            raise ValueError(node)
    match access.data, access.children:
        case "index", ["buffer", "[", i, "]"]:
            # Mathematical endpoint only. Bounds imply i + 1 fits on success.
            return mutable, env[i], env[i] + 1
        case "index", ["buffer", "[", start, "..", end, "]"]:
            return mutable, env[start], env[end]
        case _:
            raise ValueError(access)


def overlap(a, b, c, d):
    return (a < b) & (c < d) & (a < d) & (c < b)


def analyze(solver, guard, first, second, update=""):
    source = FRAGMENT.format(guard=guard, first=first, second=second, update=update)
    branch = next(PARSER.parse(source).find_data("branch"))
    values = z3.Ints("i j mid n")
    env = {str(v): v for v in values}
    env["0"] = z3.IntVal(0)
    path = z3.And(
        expression(branch.children[1], env), *(z3.And(v >= 0, v <= MAX) for v in values)
    )
    views = []
    for stmt in branch.children[2].children:
        if not isinstance(stmt, Tree):
            continue
        match stmt.data, stmt.children:
            case "bind", ["let", _, "=", borrow]:
                mutable, start, end = view(borrow, env)
                bad = z3.Or(start > end, end > env["n"])
                status, witness = check(solver, z3.And(path, bad))
                if status != "proved":
                    return "bounds" if status == "conflict" else status, witness
                views.append((mutable, start, end))
            case "assign", ["j", "=", "i"]:
                env["j"] = env["i"]
            case "call", ["useBoth", "(", "a", ",", "b", ")"]:
                (write_a, a, b), (write_b, c, d) = views
                if not (write_a or write_b):
                    return "shared", ""
                return check(solver, z3.And(path, overlap(a, b, c, d)))
            case _:
                raise ValueError(stmt)
    raise ValueError("Expected a final use of both views")


def cases():
    both = "i < n && j < n"
    distinct = both + " && i != j"
    a, b = "&mut buffer[i]", "&mut buffer[j]"
    yield "different indices", "proved", distinct, a, b
    yield "ordered indices", "proved", "i < j && j < n", a, b
    yield "missing inequality", "conflict", both, a, b
    yield "missing bound", "bounds", "i < n && i != j", a, b
    yield "index changed", "conflict", distinct, a, b, "j = i"
    yield "split", "proved", "mid <= n", "&mut buffer[0..mid]", "&mut buffer[mid..n]"
    yield "read prefix", "proved", "mid <= n", "&buffer[0..mid]", "&mut buffer[mid..n]"
    yield "one shared byte", "conflict", "i < mid && mid <= n", "&buffer[0..mid]", a
    yield "adjacent byte", "proved", "mid < n", "&buffer[0..mid]", "&mut buffer[mid]"
    yield "shared overlap", "shared", "mid < n", "&buffer[mid..n]", "&buffer[mid]"
    yield (
        "overlapping slices",
        "conflict",
        "i < j && j <= n",
        "&mut buffer[0..j]",
        "&mut buffer[i..n]",
    )
    yield "reversed range", "bounds", both, "&mut buffer[i..j]", "&mut buffer[j..n]"
    yield (
        "interior empty",
        "proved",
        "0 < mid && mid < n",
        "&mut buffer[0..n]",
        "&mut buffer[mid..mid]",
    )
    yield (
        "empty past end",
        "bounds",
        "n < mid",
        "&mut buffer[0..n]",
        "&mut buffer[mid..mid]",
    )
    yield (
        "empty at end",
        "proved",
        "mid <= n",
        "&mut buffer[mid..n]",
        "&mut buffer[n..n]",
    )


def check_intersection(solver):
    a, b, c, d = z3.Ints("a b c d")
    start = z3.If(a < c, c, a)
    end = z3.If(b < d, b, d)
    difference = overlap(a, b, c, d) != (start < end)
    status, witness = check(solver, z3.And(a <= b, c <= d, difference))
    if status != "proved":
        raise AssertionError((status, witness))
    print("formula agrees with nonempty intersection for all ordered endpoints")


def compare_byte_sets():
    count = 0
    for n in range(9):
        ranges = [range(i, j) for i in range(n + 1) for j in range(i, n + 1)]
        for x, y in product(ranges, repeat=2):
            if overlap(x.start, x.stop, y.start, y.stop) != bool(set(x) & set(y)):
                raise AssertionError((x, y))
            count += 1
    print(count, "ordered range pairs match their byte sets")


if __name__ == "__main__":
    solver = z3.Solver()
    for name, expected, *args in cases():
        actual, example = analyze(solver, *args)
        print(name, actual, example)
        if actual != expected:
            raise AssertionError((name, expected, actual))
    check_intersection(solver)
    compare_byte_sets()
