# /// script
# requires-python = ">=3.11"
# dependencies = ["lark==1.3.1", "interegular==0.3.3"]
# ///
"""Compare two readings of ? for a call that can raise and return Err."""

from __future__ import annotations

from dataclasses import dataclass

from audit import GRAMMAR, strict

parser = strict(
    GRAMMAR
    + """
%extend expr: "handle" expr "with" "Catch" "<" NAME ">" -> catch
""",
    "expr",
)


@dataclass(frozen=True)
class Result:
    ok: str | Result
    error: str


@dataclass(frozen=True)
class Paths:
    value: str | Result
    pending: str | None = None
    forwarded: str | None = None
    returned: tuple[str, ...] = ()


calls = {
    "read": Paths(Result("Bytes", "ReadError")),
    "check": Paths("Unit", "PatternError"),
    "mixed": Paths(Result("Bytes", "ReadError"), "PatternError"),
    "same": Paths(Result("Bytes", "E"), "E"),
}


def infer(node, *, allow_mixed):
    if node.data == "call":
        (name,) = node.children
        return calls[name]
    inner = infer(node.children[0], allow_mixed=allow_mixed)
    if node.data == "catch":
        error = str(node.children[1])
        if inner.pending != error:
            raise ValueError("no matching raise")
        return Paths(Result(inner.value, error))
    if node.data != "propagate":
        raise ValueError("outside the experiment")
    if inner.pending:
        if isinstance(inner.value, Result) and not allow_mixed:
            raise ValueError("catch the raise first")
        return Paths(inner.value, forwarded=inner.pending)
    if isinstance(inner.value, Result):
        return Paths(
            inner.value.ok,
            forwarded=inner.forwarded,
            returned=inner.returned + (inner.value.error,),
        )
    raise ValueError("nothing to propagate")


def probe(source, expected, *, allow_mixed=False):
    tree = parser.parse(source)
    try:
        actual = infer(tree, allow_mixed=allow_mixed)
        if actual.pending:
            raise ValueError("missing ? or catch")
    except ValueError as error:
        actual = str(error)
    print(source, actual)
    if actual != expected:
        raise AssertionError(f"expected {expected}")


if __name__ == "__main__":
    probe("read()", calls["read"])
    probe("read()?", Paths("Bytes", returned=("ReadError",)))
    probe("check()", "missing ? or catch")
    probe("check()?", Paths("Unit", forwarded="PatternError"))
    probe("check()??", "nothing to propagate")
    probe("handle check() with Catch<ReadError>", "no matching raise")
    probe("mixed()?", "catch the raise first")
    probe("mixed()??", "catch the raise first")
    probe(
        "mixed()?",
        Paths(calls["mixed"].value, forwarded="PatternError"),
        allow_mixed=True,
    )
    probe(
        "mixed()??",
        Paths("Bytes", forwarded="PatternError", returned=("ReadError",)),
        allow_mixed=True,
    )
    caught = "(handle mixed() with Catch<PatternError>)"
    probe(caught, Paths(Result(calls["mixed"].value, "PatternError")))
    probe(caught + "?", Paths(calls["mixed"].value, returned=("PatternError",)))
    probe(caught + "??", Paths("Bytes", returned=("PatternError", "ReadError")))
    probe("handle same() with Catch<E>", Paths(Result(Result("Bytes", "E"), "E")))
