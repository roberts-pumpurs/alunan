# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "interegular==0.3.3"]
# ///
"""Syntax probes for the grep draft. Run with uv run --script audit.py."""

from collections import Counter
from pathlib import Path

from cleanup import check
from lark import Lark
from lark.exceptions import GrammarError, UnexpectedInput

HERE = Path(__file__).resolve().parent
PILOT = (HERE.parents[2] / "examples/grep.alu").read_text()
GRAMMAR = (HERE / "pilot.lark").read_text()


def strict(grammar, start="start"):
    return Lark(
        grammar,
        parser="lalr",
        lexer="basic",
        strict=True,
        start=start,
        propagate_positions=True,
        maybe_placeholders=False,
    )


def alternatives(grammar, start, source):
    parser = Lark(
        grammar, parser="earley", lexer="basic", ambiguity="explicit", start=start
    )
    return parser.parse(source)


def syntax_probes(parser):
    union = GRAMMAR.replace('NAME ":" base "|"', 'NAME ":" ty "|"')
    try:
        strict(union)
    except GrammarError as err:
        if "VBAR" not in str(err):
            raise
        print(str(err).splitlines()[0])
    else:
        raise AssertionError("Expected a conflict at the union separator")
    example = "type T = { v: A | B | valid(v) }\n"
    if list(alternatives(union, "start", example).find_data("_ambig")):
        raise AssertionError("Expected one parse of the inline union example")
    parser.parse("type U = A | B\ntype T = { v: U | valid(v) }\n")
    print("Named union base accepted")

    extension = '%extend atom: NAME parameters "(" expr ")" -> generic_call\n'
    witness = "send(f<T,U>(x))"
    parses = alternatives(GRAMMAR + extension, "expr", witness)
    if parses.data != "_ambig" or len(parses.children) != 2:
        raise AssertionError("Expected two readings of the generic call")
    print(witness, parses.pretty(), sep="\n")
    marked = extension.replace("NAME parameters", 'NAME "::" parameters')
    control = strict(GRAMMAR + marked, "expr")
    control.parse("send(f::<T,U>(x))")
    control.parse("send(f < T, U > (x))")
    print("Marked generic call and two comparisons accepted separately")

    for bad in [
        "let n = attempt { Ok(1) }",
        "let n = Input.read(&mut chunk",
        "let x =",
    ]:
        try:
            parser.parse(f"fn test() -> Unit {{ {bad} }}\n")
        except UnexpectedInput:
            continue
        raise AssertionError(f"Unexpectedly accepted {bad}")


def functions(tree):
    return {f.children[0].children[0].value: f for f in tree.find_data("function")}


def inventory(parser, tree):
    words = Counter(
        t.value for t in parser.lex(PILOT) if t.type != "NAME" and t.value.isalpha()
    )
    print(
        f"{len(parser.rules)} expanded productions, "
        f"{len({r.origin.name for r in parser.rules})} nonterminals"
    )
    print(f"{len(words)} syntax words:", " ".join(sorted(words)))
    print("Declarations:", dict(Counter(str(t.data) for t in tree.children)))
    print("function     effects   ?  indexes/slices   loops   ? lines")
    for name, fn in functions(tree).items():
        body = fn.children[-1]
        nodes = Counter(t.data for t in body.iter_subtrees())
        print(
            f"{name:12} {len(fn.children) - 2:7} {nodes['propagate']:3}"
            f" {nodes['index']:15} {nodes['while_loop'] + nodes['forever']:7}"
            f"   {sorted(t.meta.line for t in body.find_data('propagate'))}"
        )


def cleanup_probes(parser):
    free = "Buffer.free(move pending, alloc)"
    scheduled = f"defer {free}"
    unscheduled = PILOT.replace(scheduled, "")
    cases = [
        ("pilot", PILOT, {("next", 1), ("error", 1)}),
        (
            "free only at the end",
            unscheduled.replace("Ok(found)", f"{free}\n    Ok(found)"),
            {("next", 1), ("error", 0)},
        ),
        (
            "error-only release",
            PILOT.replace(scheduled, f"errdefer {free}"),
            {("next", 0), ("error", 1)},
        ),
        (
            "release per read",
            unscheduled.replace("loop {", f"loop {{\n        {scheduled}"),
            {("next", 1), ("next", 2), ("error", 1), ("error", 2)},
        ),
        ("missing free", unscheduled, {("next", 0), ("error", 0)}),
        (
            "double free",
            PILOT.replace(scheduled, f"{scheduled}\n    {scheduled}"),
            {("next", 2), ("error", 2)},
        ),
    ]
    for name, source, expected in cases:
        search = functions(parser.parse(source))["search"]
        actual = check(search)
        print(name, sorted(actual))
        if actual != expected:
            raise AssertionError(f"{name}: expected {expected}")


if __name__ == "__main__":
    parser = strict(GRAMMAR)
    tree = parser.parse(PILOT)
    inventory(parser, tree)
    syntax_probes(parser)
    cleanup_probes(parser)
