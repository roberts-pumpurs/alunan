# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "z3-solver==5.5.0.0"]
# ///
"""Two returned intervals in one input. Compare what a caller can prove."""

import z3
from disjoint_borrows import overlap
from refinement_borrows import MAX, check

n, mid = z3.Ints("n mid")
a, b, c, d = z3.Ints("a b c d")
inputs = z3.And(0 <= mid, mid <= n, n <= MAX)
bounds = z3.And(0 <= a, a <= b, b <= n, 0 <= c, c <= d, d <= n)
separate = z3.And(bounds, z3.Not(overlap(a, b, c, d)))
lengths = z3.And(b - a == mid, d - c == n - mid)
exact = z3.And(a == 0, b == mid, c == mid, d == n)


def verify(solver, name, assumptions, guarantee, expected="proved"):
    if solver.check(inputs, assumptions) != z3.sat:
        raise AssertionError(f"{name}: no feasible input")
    status, witness = check(solver, z3.And(inputs, assumptions, z3.Not(guarantee)))
    print(name, status, witness)
    if status != expected:
        raise AssertionError((name, expected, status))


def main():
    solver = z3.Solver()
    # The body supplies concrete endpoints. Check its promises for every input.
    verify(solver, "ordinary split", exact, z3.And(separate, lengths))
    rotated = z3.And(a == n - mid, b == n, c == 0, d == n - mid)
    verify(solver, "rotated split", rotated, z3.And(separate, lengths))
    verify(
        solver, "rotated order", z3.And(rotated, n == 6, mid == 2), exact, "conflict"
    )
    verify(
        solver,
        "duplicate first byte",
        z3.And(n == 2, mid == 1, a == 0, b == 1, c == 0, d == 1),
        separate,
        "conflict",
    )

    # Hide the body. The caller only knows the promises in each signature.
    sized = z3.And(separate, lengths)
    verify(
        solver,
        "first result may be empty",
        z3.And(separate, mid > 0),
        b > a,
        "conflict",
    )
    verify(solver, "read first byte", z3.And(sized, mid > 0), b > a)
    verify(solver, "lengths leave the order open", sized, exact, "conflict")
    verify(solver, "lengths plus order", z3.And(sized, b <= c), exact)
    # After the first view's last use, could the second still cover input[0]?
    free_first = z3.Not(overlap(z3.IntVal(0), z3.IntVal(1), c, d))
    verify(
        solver,
        "reuse byte zero by length",
        z3.And(sized, mid > 0),
        free_first,
        "conflict",
    )
    verify(solver, "reuse byte zero by position", z3.And(exact, mid > 0), free_first)
    verify(
        solver, "empty prefix", z3.And(exact, mid == 0, n > 0), free_first, "conflict"
    )


if __name__ == "__main__":
    main()
