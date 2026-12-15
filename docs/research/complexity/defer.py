# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "interegular==0.3.3"]
# ///
"""Test lexical defer in grep and small blocks. Track one unshadowed name, pending."""

from audit import GRAMMAR, PILOT, functions, strict
from cleanup import step
from lark import Tree

parser = strict(
    GRAMMAR
    + """
%extend atom: "validateChunk" "(" expr ")" "?" -> may_panic
            | "checkPattern" "(" expr ")" "?" -> may_raise
            | "abort" "(" ")" -> abort
"""
)

release = "Buffer.free(move pending, alloc)"


def conflicting_move(block):
    scheduled = False
    for stmt in block.children:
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


def analyze(source):
    body = functions(parser.parse(source))["search"].children[-1]
    for block in body.find_data("block"):
        conflict = conflicting_move(block)
        if conflict:
            return conflict
    return step(body, 0)


def probe(name, source, expected):
    actual = analyze(source)
    print(name, actual)
    if actual != expected:
        raise AssertionError(f"{name}: expected {expected}")


def on_eof(statement):
    return PILOT.replace("break", statement)


done = {("next", 1), ("error", 1)}
probe("implicit success and propagated errors", PILOT, done)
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
    PILOT.replace(f"defer {release}", f"defer {release}\ndefer {release}"),
    "move after defer",
)
probe("move to helper", on_eof("send(move pending)"), "move after defer")
probe("move into result", on_eof("return Ok(move pending)"), "move after defer")
probe("manual release", on_eof(release), "move after defer")
probe("overwrite", on_eof("pending = Buffer.empty()"), "overwrite after defer")


def scoped(name, body, expected):
    source = f"""fn search<A>(n: usize, alloc: &mut Allocator<A>) -> Unit needs Free<A>, Abort {{
    {body}
    abort()
}}
"""
    probe(name, source, expected)


# Abort after the block distinguishes a release at its closing brace from
# one incorrectly delayed until function exit.
local = f"let pending = Buffer.empty()\ndefer {release}"
scoped(
    "branch taken or skipped", f"if n > 0 {{\n{local}\n}}", {("abort", 0), ("abort", 1)}
)
scoped("break exits loop body", f"loop {{\n{local}\nbreak\n}}", {("abort", 1)})
scoped(
    "break before declaration skips cleanup",
    f"loop {{\nif n == 0 {{ break }}\n{local}\nbreak\n}}",
    {("abort", 0), ("abort", 1)},
)
scoped(
    "fresh owner per iteration",
    f"let mut i = 0\nwhile i < n {{\n{local}\ni += 1\n}}",
    {("abort", 0), ("abort", 1), ("abort", 2)},
)
scoped(
    "nested move", f"if n > 0 {{\n{local}\nsend(move pending)\n}}", "move after defer"
)
