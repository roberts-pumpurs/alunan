"""Finite model of one buffer. Explore both outcomes of each branch.
An outcome is (control transfer, release count). Two means two or more.
Only propagated errors, raises and panics trigger errdefer in this model.
No return value inspection, alias tracking, cancellation or divergence checks.
"""

from lark import Tree


def sequence(nodes, count):
    states = {("next", count)}
    for i, node in enumerate(nodes):
        if isinstance(node, Tree) and node.data in ("defer", "errdefer"):
            # Only paths reaching this declaration acquire the release.
            exits = set()
            for kind, n in states:
                if kind != "next":
                    exits.add((kind, n))
                    continue
                for exit_kind, after in sequence(nodes[i + 1 :], n):
                    if exit_kind != "abort" and (
                        node.data == "defer" or exit_kind in ("error", "panic", "raise")
                    ):
                        [(result, after)] = step(node.children[0], after)
                        if result != "next":
                            raise ValueError("Expected an infallible buffer release")
                    exits.add((exit_kind, after))
            return exits
        states = {
            out
            for exit_kind, n in states
            for out in (step(node, n) if exit_kind == "next" else {(exit_kind, n)})
        }
    return states


def loop(body, count, can_stop):
    pending, visited, exits = {count}, set(), set()
    while pending:
        n = pending.pop()
        visited.add(n)
        if can_stop:
            exits.add(("next", n))
        for kind, after in step(body, n):
            if kind == "next":
                if after not in visited:
                    pending.add(after)
            else:
                exits.add(("next" if kind == "break" else kind, after))
    return exits


def step(node, count):
    if not isinstance(node, Tree):
        return {("next", count)}
    op, args = node.data, node.children
    if op == "branch":
        outcomes = set()
        for kind, n in step(args[0], count):
            if kind != "next":
                outcomes.add((kind, n))
                continue
            outcomes.update(step(args[1], n))
            outcomes.update(step(args[2], n) if len(args) == 3 else {("next", n)})
        return outcomes
    if op in ("forever", "while_loop"):
        # The pilot's while condition is a plain integer comparison.
        if op == "while_loop" and (
            not isinstance(args[0], Tree)
            or args[0].data != "comparison"
            or any(isinstance(c, Tree) for c in args[0].children)
        ):
            raise ValueError("Expected the pilot's simple while condition")
        return loop(args[-1], count, op == "while_loop")
    if op == "break_stmt":
        return {("break", count)}
    if op == "abort":
        return {("abort", count)}
    if op == "match_expr":
        raise ValueError("The search model has no match arms")
    if (
        op == "call"
        and isinstance(args[0], Tree)
        and args[0].data == "member"
        and args[0].children == ["Buffer", "free"]
    ):
        # The defer experiment preserves explicit moves in its syntax tree.
        if args[1:] not in (
            ["pending", "alloc"],
            [Tree("transfer", ["pending"]), "alloc"],
        ):
            raise ValueError("Expected the single pilot buffer")
        return {("next", min(count + 1, 2))}

    outcomes = sequence(args, count)
    if op in ("may_panic", "may_raise"):
        failure = "panic" if op == "may_panic" else "raise"
        return outcomes | {(failure, n) for kind, n in outcomes if kind == "next"}
    if op == "catch_and_propagate":
        return {("error" if kind == "panic" else kind, n) for kind, n in outcomes}
    if op == "propagate":
        return outcomes | {("error", n) for kind, n in outcomes if kind == "next"}
    if op == "attempt":
        return {("next" if kind == "error" else kind, n) for kind, n in outcomes}
    if op == "return_stmt":
        return {("return" if kind == "next" else kind, n) for kind, n in outcomes}
    return outcomes


def check(search):
    body = search.children[-1]
    for i, statement in enumerate(body.children):
        if (
            isinstance(statement, Tree)
            and statement.data == "bind"
            and statement.children[0] == "pending"
        ):
            return sequence(body.children[i + 1 :], 0)
    raise ValueError("Expected the pilot's pending binding")
