# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "z3-solver==5.5.0.0"]
# ///
"""Compare splitAt length promises or the grep pilot's named effects."""

import argparse
import subprocess

import z3
from indexing import HERE, PARSER, PILOT
from lark import Token, Tree
from refinement_inference import caller, candidates, left, mid, n, reads


def compare_lengths(solver, old, new):
    # Can either signature admit a result the other rules out?
    lost = solver.check(caller, new, z3.Not(old))
    gained = solver.check(caller, old, z3.Not(new))
    if z3.unknown in (lost, gained):
        return "unknown"
    if lost == z3.sat:
        return "incomparable" if gained == z3.sat else "weaker"
    return "stronger" if gained == z3.sat else "equivalent"


def check_reads(solver, promise):
    return {
        name: solver.check(caller, promise, z3.Not(claim))
        for name, claim in reads.items()
    }


def length_trials():
    exact, nonempty = candidates["left"], candidates["nonempty"]
    minimum = mid <= left
    solver = z3.Solver()
    for edit, old, new, expected, failures in [
        ("add implied fact", exact, z3.And(exact, nonempty), "equivalent", set()),
        ("allow longer", exact, minimum, "weaker", set()),
        ("restore equality", minimum, exact, "stronger", set()),
        ("promise only nonempty if mid > 0", exact, nonempty, "weaker", {"prefix"}),
        (
            "switch sides",
            exact,
            candidates["right"],
            "incomparable",
            {"first", "prefix"},
        ),
    ]:
        relation = compare_lengths(solver, old, new)
        before, after = check_reads(solver, old), check_reads(solver, new)
        if z3.unknown in (*before.values(), *after.values()):
            raise AssertionError("Inconclusive caller check")
        broken = {
            key for key in reads if before[key] == z3.unsat and after[key] == z3.sat
        }
        if (relation, broken) != (expected, failures):
            raise AssertionError((relation, broken))
        print(f"{edit}: {relation}, lost reads:", ", ".join(sorted(broken)) or "none")

    # A writer that needs exactly mid bytes loses its proof on the same edit.
    example = z3.And(caller, n == 4, mid == 2, left == 3)
    if (
        solver.check(example, exact) != z3.unsat
        or solver.check(example, minimum) != z3.sat
    ):
        raise AssertionError("Expected the longer result only under the new contract")
    print("allow longer: splitAt may now return 3 bytes on the left at mid = 2")

    solver.set(rlimit=1)
    if compare_lengths(solver, exact, minimum) != "unknown":
        raise AssertionError("Expected an inconclusive comparison")
    print("unknown (work limit)")


def effects(source):
    result = {}
    for fn in PARSER.parse(source).find_data("function"):
        signature, *needs, _body = fn.children
        name = str(signature.children[1])
        result[name] = {
            "".join(item.scan_values(lambda t: isinstance(t, Token)))
            for item in needs
            if isinstance(item, Tree) and item.data == "named"
        }
    return result


def revision(ref):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=HERE, text=True)

    commit = git("rev-parse", "--verify", "--end-of-options", ref + "^{commit}").strip()
    return git("show", commit + ":examples/grep.alu")


def compare_effects(old, new):
    before, after = effects(old), effects(new)
    changes = []
    for name in sorted(before.keys() | after.keys()):
        if name not in before or name not in after:
            changes.append(f"{name} " + ("added" if name in after else "removed"))
            continue
        added = ["+" + effect for effect in sorted(after[name] - before[name])]
        removed = ["-" + effect for effect in sorted(before[name] - after[name])]
        if added or removed:
            changes.append(" ".join([name, *added, *removed]))
    return changes


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "base", nargs="?", help="Git revision for grep. Omit for length trials."
    )
    parser.add_argument(
        "head", nargs="?", help="Second revision. Defaults to saved grep.alu."
    )
    args = parser.parse_args()
    if args.base:
        changes = compare_effects(
            revision(args.base), revision(args.head) if args.head else PILOT
        )
        print("\n".join(changes) or "No named effect changes.")
    else:
        length_trials()
