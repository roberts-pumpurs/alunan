# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "interegular==0.3.3"]
# ///
"""Compare parsed bound expressions for the grep pilot and ADR 0042."""

import re
from pathlib import Path

from lark import Lark, Token, Tree

HERE = Path(__file__).resolve().parent
GRAMMAR = (
    (HERE / "complexity/pilot.lark").read_text()
    + """
%extend alias: "type" NAME "(" binding ("," binding)* ")" "=" refinement -> value_alias
%extend named: NAME "(" expr ("," expr)* ")" -> applied
"""
)
PARSER = Lark(
    GRAMMAR,
    parser="lalr",
    lexer="basic",
    strict=True,
    keep_all_tokens=True,
    maybe_placeholders=False,
)
ALIAS_ADR = (HERE.parent / "adr/0043-refinement-aliases.md").read_text()
ALIASES = "".join(re.findall(r"^type .*\n", ALIAS_ADR, re.MULTILINE))


def resolve(expr, names):
    if isinstance(expr, Token):
        return names.get(expr, expr) if expr.type == "NAME" else expr
    return Tree(expr.data, [resolve(child, names) for child in expr.children])


def condition(refinement, parameters):
    _, binder, _, base, _, body, _ = refinement.children
    assert base.children == ["usize"]
    # The internal name cannot occur in the source. Keep each argument in
    # the caller's scope, even when it has the same spelling as the binder.
    return resolve(body, {**parameters, binder: Token("NAME", "$value")})


def compare(source, edits, aliases=ALIASES):
    original = PARSER.parse(source)
    for old, new in edits:
        assert source.count(old) == 1
        source = source.replace(old, new)
    proposed = PARSER.parse(aliases + source)
    definitions = {d.children[1]: d for d in proposed.find_data("value_alias")}
    for use in proposed.find_data("applied"):
        name = use.children[0]
        decl = definitions[name]
        params = [b.children[0] for b in decl.find_data("binding")]
        args = use.children[2:-1:2]
        bindings = dict(zip(params, args, strict=True))
        use.data = "condition"
        use.children = [condition(decl.children[-1], bindings)]
    proposed.children = [
        c for c in proposed.children if c != "\n" and c.data != "value_alias"
    ]
    original.children = [c for c in original.children if c != "\n"]
    for node in original.find_data("refinement"):
        if node.children[3].children == ["usize"]:
            node.data = "condition"
            node.children = [condition(node, {})]
    return proposed == original


if __name__ == "__main__":
    for example in re.findall(r"```text\n(.*?)```", ALIAS_ADR, re.DOTALL):
        PARSER.parse(example)
    pilot = (HERE / "complexity/grep-before-semicolons.txt").read_text()
    adr = (HERE.parent / "adr/0042-reusable-indices.md").read_text()
    helpers = re.search(r"```text\n(.*?)```", adr, re.DOTALL)[1]
    read = [("{ n: usize | n <= into.len() }", "AtMost(into.len())")]
    indices = [
        ("{ j: usize | j < bytes.len() }", "IndexBelow(bytes.len())"),
        ("{ i: usize | i == raw && i < limit }", "CheckedIndex(raw, limit)"),
    ]
    assert compare(pilot, read)
    assert compare(helpers, indices)
    print("Input.read, byteAt and checkIndex match their inline contracts")
    collision = "fn f(n: usize, x: { j: usize | j <= n }) -> usize { x }\n"
    assert compare(collision, [("{ j: usize | j <= n }", "AtMost(n)")])
    print("AtMost(n) preserves the caller's n")
    assert not compare(pilot, read, ALIASES.replace("n <=", "n <"))
    assert not compare(helpers, indices, ALIASES.replace("i == raw && ", ""))
    print("Detected a strict read bound and a missing index equality")
