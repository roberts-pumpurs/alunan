# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "interegular==0.3.3"]
# ///
"""Try different catch sites in grep. Model only validateChunk as fallible via Panic."""

from audit import GRAMMAR, PILOT, functions, strict
from cleanup import check

# The combined form turns only a caught panic into a local Result error.
parser = strict(
    GRAMMAR
    + """
%extend atom: validator "?" -> forward_panic
            | "(" "handle" validator "with" "CatchPanic" ")" "?" -> catch_and_propagate
validator: "validateChunk" "(" expr ")" -> may_panic
"""
)

read = "let n = Input.read(&mut chunk)?"
release = "Buffer.free(move pending, alloc)"
validate = "validateChunk(&chunk[0..n])"
caught = f"(handle {validate} with CatchPanic)?"
ordinary = {("next", 1), ("error", 1)}


def probe(name, anchor, replacement, expected):
    if PILOT.count(anchor) != 1:
        raise ValueError(f"Expected one occurrence of {anchor}")
    source = PILOT.replace(anchor, replacement)
    search = functions(parser.parse(source))["search"]
    actual = check(search)
    print(name, sorted(actual))
    if actual != expected:
        raise AssertionError(f"{name}: expected {expected}")


probe(
    "caller catches after read", read, f"{read}\n{validate}?", ordinary | {("panic", 1)}
)
probe("local catch after read", read, f"{read}\n{caught}", ordinary)
registration = f"defer {release}"
probe(
    "panic before defer",
    registration,
    f"validateChunk(pending.bytes())?\n{registration}",
    ordinary | {("panic", 0)},
)
probe(
    "caught error before defer",
    registration,
    f"(handle validateChunk(pending.bytes()) with CatchPanic)?\n{registration}",
    ordinary | {("error", 0)},
)


def scheduled(name, body, expected):
    source = f"""fn build<A>(alloc: &mut Allocator<A>)
    -> Result<Buffer<A>, OutOfMemory | PanicInfo> needs Alloc<A>, Free<A>, Panic {{
    let pending = makeBuffer(alloc)?
    errdefer {release}
    {body}
    return Ok(move pending)
}}
"""
    actual = check(functions(parser.parse(source))["build"])
    print(name, sorted(actual))
    if actual != expected:
        raise AssertionError(f"{name}: expected {expected}")


transfer = {("return", 0)}
validate = "validateChunk(pending.bytes())"
caught = f"(handle {validate} with CatchPanic)?"
scheduled("caught, propagated", caught, transfer | {("error", 1)})
scheduled("forwarded panic", f"{validate}?", transfer | {("panic", 1)})
scheduled(
    "local error",
    f"discard attempt -> Result<Bool, PanicInfo> {{\n{caught}\nOk(true)\n}}",
    transfer,
)
scheduled("double free", f"{release}\n{validate}?", {("return", 1), ("panic", 2)})
