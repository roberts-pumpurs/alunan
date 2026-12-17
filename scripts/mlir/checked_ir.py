"""Read one graph for the ABI selected by object.py."""

HEADER = "alunan-ir 1 target aarch64-apple-darwin word-bits 64"


def darwin_arm64_graph(dump):
    header, _, graph = dump.partition("\n")
    if header != HEADER:
        raise ValueError(f"expected {HEADER!r}, got {header!r}")
    if graph.startswith("alunan-ir ") or "\nalunan-ir " in graph:
        raise ValueError("expected a single checked graph")
    return graph
