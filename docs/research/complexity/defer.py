# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "interegular==0.3.3"]
# ///
"""Try a function-level defer in grep. Track one unshadowed owner, pending."""

from textwrap import dedent, indent

from audit import GRAMMAR, PILOT, functions, strict
from cleanup import check
from lark import Tree

parser = strict(
    GRAMMAR
    + """
%extend statement: "defer" expr -> defer
                 | "errdefer" expr -> errdefer
%extend atom: "validateChunk" "(" expr ")" "?" -> may_panic
            | "checkPattern" "(" expr ")" "?" -> may_raise
            | "abort" "(" ")" -> abort
%override ?unary: ("!" | "&" "mut"?) unary | postfix | "move" unary -> transfer
"""
)

release = "Buffer.free(move pending, alloc)"
start = "    let result = attempt -> Result<Bool, SearchError> {\n"
end = f"    }}\n\n    {release}\n    return move result"
before, body = PILOT.split(start)
work, after = body.split(end)
deferred = before + f"    defer {release}\n" + indent(dedent(work), "    ") + after


def analyze(source):
    search = functions(parser.parse(source))["search"]
    scheduled = False
    for stmt in search.children[-1].children:
        if not isinstance(stmt, Tree):
            continue
        if scheduled:
            for move in stmt.find_data("transfer"):
                if move.children == ["pending"]:
                    return "move after defer"
            for assignment in stmt.find_data("assign"):
                if assignment.children[0] == "pending":
                    return "overwrite after defer"
        if stmt.data == "defer":
            if not any(
                move.children == ["pending"] for move in stmt.find_data("transfer")
            ):
                raise ValueError("Expected a scheduled move of pending")
            scheduled = True
    return check(search)


def probe(name, source, expected):
    actual = analyze(source)
    print(name, actual)
    if actual != expected:
        raise AssertionError(f"{name}: expected {expected}")


def on_eof(statement):
    return deferred.replace("break", statement)


probe("original attempt", PILOT, {("return", 1)})
probe(
    "errdefer alone misses success",
    deferred.replace(f"defer {release}", f"errdefer {release}"),
    {("next", 0), ("error", 1)},
)
done = {("next", 1), ("error", 1)}
probe("implicit success and propagated errors", deferred, done)
probe("early return", on_eof("return Ok(false)"), {("return", 1), ("error", 1)})
probe("panic", on_eof("validateChunk(pending.bytes())?\nbreak"), done | {("panic", 1)})
probe("raise", on_eof("checkPattern(pending.bytes())?\nbreak"), done | {("raise", 1)})
probe("abort", on_eof("abort()"), {("abort", 0), ("error", 1)})
probe(
    "inner error never leaves the function",
    on_eof("""discard attempt -> Result<Bool, ReadError> {
        discard Input.read(&mut chunk)?
        Ok(true)
    }
    abort()"""),
    {("abort", 0), ("error", 1)},
)
probe(
    "second defer",
    deferred.replace(f"defer {release}", f"defer {release}\ndefer {release}"),
    "move after defer",
)
probe("move to helper", on_eof("send(move pending)"), "move after defer")
probe("move into result", on_eof("return Ok(move pending)"), "move after defer")
probe("manual release", on_eof(release), "move after defer")
probe("overwrite", on_eof("pending = Buffer.empty()"), "overwrite after defer")
