# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "z3-solver==5.5.0.0"]
# ///
"""Infer length facts about splitAt, then check callers without the body."""

import z3
from disjoint_borrows import overlap
from refinement_borrows import MAX
from split_contracts import inputs, mid, n

left, right, i = z3.Ints("left_length right_length i")
# These templates only refer to inputs and observable result lengths.
candidates = {
    "left": left == mid,
    "nonempty": z3.Implies(mid > 0, left > 0),
    "right": right == n - mid,
}
reads = {
    "first": z3.Implies(mid > 0, 0 < left),
    "prefix": z3.Implies(i < mid, i < left),
    "suffix": z3.Implies(i < n - mid, i < right),
}
caller = z3.And(inputs, *(z3.And(v >= 0, v <= MAX) for v in (left, right, i)))


def proves(solver, facts, claim):
    return solver.check(facts, z3.Not(claim)) == z3.unsat


def infer(solver, a, b, c, d):
    safe = z3.And(
        0 <= a, a <= b, b <= n, 0 <= c, c <= d, d <= n, z3.Not(overlap(a, b, c, d))
    )
    if not proves(solver, inputs, safe):
        return None
    body = z3.And(inputs, left == b - a, right == d - c)
    return {key for key, fact in candidates.items() if proves(solver, body, fact)}


def accepted(solver, summary):
    facts = z3.And(caller, *(candidates[key] for key in summary))
    if solver.check(facts) != z3.sat:
        raise AssertionError("Inconsistent caller assumptions")
    return {key for key, claim in reads.items() if proves(solver, facts, claim)}


def main():
    solver = z3.Solver()
    zero = z3.IntVal(0)
    all_facts, all_reads = set(candidates), set(reads)
    # Model each body by the four endpoints it computes, before any summaries.
    trials = [
        ("usual", (zero, mid, mid, n), all_facts, all_reads),
        ("same split, rewritten", (zero, n - (n - mid), mid, n), all_facts, all_reads),
        ("last mid bytes first", (n - mid, n, zero, n - mid), all_facts, all_reads),
        (
            "cap first at one",
            (zero, z3.If(mid > 0, 1, 0), mid, n),
            {"nonempty", "right"},
            {"first", "suffix"},
        ),
        ("empty first", (zero, zero, mid, n), {"right"}, {"suffix"}),
        ("overlap", (zero, mid, zero, n), None, None),
    ]
    for name, endpoints, expected, expected_reads in trials:
        facts = infer(solver, *endpoints)
        allowed = None if facts is None else accepted(solver, facts)
        if facts != expected or allowed != expected_reads:
            raise AssertionError((name, facts, allowed))
        if facts is None:
            print(name, "reject body")
        else:
            print(name, "facts", sorted(facts), "reads", sorted(allowed))

    # Without the conditional template, an unchanged safe read loses its proof.
    capped = infer(solver, zero, z3.If(mid > 0, 1, 0), mid, n)
    without = accepted(solver, capped - {"nonempty"})
    if without != {"suffix"}:
        raise AssertionError(without)
    print("cap without conditional template", sorted(without))

    for signature, expected in [
        (set(), set()),
        ({"left"}, {"first", "prefix"}),
        ({"nonempty"}, {"first"}),
        ({"left", "right"}, all_reads),
    ]:
        allowed = accepted(solver, signature)
        if allowed != expected:
            raise AssertionError((signature, allowed))
        print("declared", sorted(signature), "reads", sorted(allowed))


if __name__ == "__main__":
    main()
