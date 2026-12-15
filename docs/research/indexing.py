# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "z3-solver==5.5.0.0"]
# ///
"""Check arithmetic and byte indexing in grep. Use --termination for loop progress."""

import argparse
import operator
from pathlib import Path

import z3
from lark import Lark, Token, Tree

HERE = Path(__file__).resolve().parent
PILOT = (HERE / "complexity/grep-before-semicolons.txt").read_text()
PARSER = Lark(
    (HERE / "complexity/pilot.lark").read_text(),
    parser="lalr",
    keep_all_tokens=True,
    maybe_placeholders=False,
    propagate_positions=True,
)
COMPARE = {
    "<": operator.lt,
    "<=": operator.le,
    ">": operator.gt,
    "==": operator.eq,
    "!=": operator.ne,
}


class Matcher:
    def __init__(self, source, *, termination=False):
        self.source = source
        self.termination = termination
        self.fp = z3.Fixedpoint()
        self.fp.set(engine="spacer", timeout=5000)
        self.checks = []

    def variable(self):
        value = z3.FreshInt()
        self.fp.declare_var(value)
        return value

    def fits(self, value, env):
        return z3.And(0 <= value, value <= env["MAX"])

    def require(self, node, path, condition):
        failed = z3.Bool(f"failure_{len(self.checks)}")
        self.fp.register_relation(failed.decl())
        self.fp.rule(failed, z3.And(path, z3.Not(condition)))
        self.checks.append((node, failed))

    def expression(self, node, env, path):
        if isinstance(node, Token):
            return z3.IntVal(node) if node.type == "NUMBER" else env[str(node)]
        match node.data, node.children:
            case "call", [Tree("member", [name, ".", "len"]), "(", ")"]:
                return env[f"{name}.len"]
            case "index", [name, "[", index, "]"]:
                i = self.expression(index, env, path)
                self.require(node, path, z3.And(0 <= i, i < env[f"{name}.len"]))
                # Independent unknown values let either byte comparison outcome occur.
                return self.variable()
            case "expr", [left, "&&", right]:
                a = self.expression(left, env, path)
                return z3.And(a, self.expression(right, env, z3.And(path, a)))
            case "comparison", [left, op, right]:
                return COMPARE[op](
                    self.expression(left, env, path), self.expression(right, env, path)
                )
            case "sum", [left, op, right]:
                a = self.expression(left, env, path)
                b = self.expression(right, env, path)
                value = {"+": operator.add, "-": operator.sub}[op](a, b)
                self.require(node, path, self.fits(value, env))
                return value
            case _:
                raise ValueError(node)

    def block(self, block, env, path):
        for stmt in block.children:
            if not isinstance(stmt, Tree):
                continue
            match stmt.data, stmt.children:
                case "bind", ["let", "mut", name, "=", "0"]:
                    env[str(name)] = z3.IntVal(0)
                case "assign", [name, "+=", amount]:
                    value = env[name] + self.expression(amount, env, path)
                    self.require(stmt, path, self.fits(value, env))
                    env[str(name)] = value
                case "branch", ["if", cond, body]:
                    test = self.expression(cond, env, path)
                    rest = self.block(body, env.copy(), z3.And(path, test))
                    if not z3.is_false(rest):
                        raise ValueError("Expected an early return")
                    path = z3.And(path, z3.Not(test))
                case "return_stmt", ["return", Tree("boolean", _)]:
                    return z3.BoolVal(False)
                case "while_loop", ["while", cond, body]:
                    # The loop head is reachable on entry and after each iteration.
                    names = list(env)
                    head = z3.Function(
                        f"loop_{stmt.meta.start_pos}",
                        *[z3.IntSort() for _ in names],
                        z3.BoolSort(),
                    )
                    self.fp.register_relation(head)
                    self.fp.rule(head(*env.values()), path)
                    env.update({k: self.variable() for k in names})
                    here = head(*env.values())
                    test = self.expression(cond, env, here)
                    after = env.copy()
                    if self.termination:
                        guard = cond.children[0] if cond.data == "expr" else cond
                        counter, op, _ = guard.children
                        if op not in ("<", "<=") or counter not in env:
                            raise ValueError(guard)
                        # Pass the entry value through any nested loop relation.
                        entry = f"$entry_{stmt.meta.start_pos}"
                        after[entry] = env[counter]
                    back = self.block(body, after, z3.And(here, test))
                    if self.termination:
                        advanced = z3.And(
                            after[entry] < after[counter],
                            self.fits(after[counter], after),
                        )
                        self.require(cond, back, advanced)
                    self.fp.rule(head(*(after[k] for k in names)), back)
                    path = z3.And(here, z3.Not(test))
                case "boolean", _:
                    pass
                case _:
                    raise ValueError(stmt)
        return path

    def check(self):
        tree = PARSER.parse(self.source)
        (matcher,) = [
            fn
            for fn in tree.find_data("function")
            if fn.children[0].children[1] == "matches"
        ]
        env = {name: self.variable() for name in ("line.len", "pattern.len", "MAX")}
        # MAX stays fixed across iterations. All source literals must fit.
        inputs = z3.And(
            env["MAX"] >= 2,
            self.fits(env["line.len"], env),
            self.fits(env["pattern.len"], env),
        )
        self.block(matcher.children[-1], env, inputs)
        for stmt, failed in self.checks:
            try:
                result = self.fp.query(failed)
            except z3.Z3Exception as error:
                raise RuntimeError(
                    f"Inconclusive at line {stmt.meta.line}: {error}"
                ) from error
            if result == z3.sat:
                loc = stmt.meta
                return self.source[loc.start_pos : loc.end_pos]
            if result != z3.unsat:
                raise RuntimeError(self.fp.reason_unknown())
        return None


def cases():
    guard = "i < pattern.len()"
    access = "line[start + i] == pattern[i]"
    yield "original", PILOT, None
    for label, old, new, expected in [
        (
            "remove length guard",
            "if pattern.len() > line.len() {\n        return false\n    }",
            "",
            "line.len() - pattern.len()",
        ),
        (
            "add before comparing",
            "start <= line.len() - pattern.len()",
            "start + pattern.len() <= line.len()",
            "start + pattern.len()",
        ),
        ("allow one past", guard, "i <= pattern.len()", "line[start + i]"),
        (
            "read before guard",
            f"{guard} && {access}",
            f"{access} && {guard}",
            "line[start + i]",
        ),
        (
            "remove successful return",
            "if i == pattern.len() {\n            return true\n        }",
            "",
            "start += 1",
        ),
        ("advance two", "start += 1", "start += 2", "start += 2"),
        ("skip final offset", "start <= line.len()", "start < line.len()", None),
    ]:
        if PILOT.count(old) != 1:
            raise ValueError(f"Expected one occurrence of {old!r}")
        yield label, PILOT.replace(old, new), expected


def progress_cases():
    yield "original", PILOT, None
    for counter, guard in [
        ("i", "i < pattern.len() && line[start + i] == pattern[i]"),
        ("start", "start <= line.len() - pattern.len()"),
    ]:
        edit = PILOT.replace(f"{counter} += 1", f"{counter} += 0")
        # A stalled counter must still pass the original safety checks.
        if Matcher(edit).check() is not None:
            raise RuntimeError(f"Unexpected unsafe operation for {counter}")
        yield f"stall {counter}", edit, guard


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--termination", action="store_true")
    termination = parser.parse_args().termination
    trials = progress_cases() if termination else cases()
    count = 8 if termination else 6
    for label, source, expected in trials:
        model = Matcher(source, termination=termination)
        result = model.check()
        if result != expected or len(model.checks) != count:
            raise RuntimeError((label, result, len(model.checks)))
        print(f"{label}: {result or f'proved all {count} obligations'}")
