# /// script
# requires-python = ">=3.11"
# dependencies = ["z3-solver==5.5.0.0"]
# ///
"""Check each prefix body and use against one declared length guarantee."""

import z3

size, n, length = z3.Ints("buffer_length n result_length")
inputs = z3.And(0 <= n, n <= size, size < 2**64)
call = z3.And(inputs, n == 4, 0 <= length, length < 2**64)


def check(solver, body_length, promise, use):
    obligations = [
        ("return", z3.And(inputs, length == body_length), promise),
        ("caller", z3.And(call, promise), use),
    ]
    for location, facts, required in obligations:
        result = solver.check(facts, z3.Not(required))
        if result == z3.unknown:
            return f"unproved {location}"
        if result == z3.sat:
            return f"reject {location}"
    return "pass"


def main():
    exact = length == n
    read = 3 < length
    cases = [
        (n, exact, read, "pass"),
        (0, exact, read, "reject return"),
        (n, length <= n, read, "reject caller"),
        (size, n <= length, read, "pass"),
        (size, n <= length, length == 4, "reject caller"),
    ]
    for body, promise, use, expected in cases:
        actual = check(z3.Solver(), body, promise, use)
        if actual != expected:
            raise AssertionError((body, promise, use, expected, actual))
        print(f"return {body}, promise {promise}, need {use}: {actual}")

    limited = z3.Solver()
    limited.set(rlimit=1)
    if check(limited, n, exact, read) != "unproved return":
        raise AssertionError("Expected an inconclusive proof")


if __name__ == "__main__":
    main()
