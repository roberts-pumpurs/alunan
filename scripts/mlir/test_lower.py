"""Run python3 -B scripts/mlir/test_lower.py < checked.dump on the full codec dump."""

import sys
from pathlib import Path

from compare import verify_helper
from lower import NAME, lower


def reject(dump):
    try:
        lower(dump)
    except ValueError:
        return
    raise AssertionError("lowered an unsupported graph")


def test_target(dump):
    header, _, graph = dump.partition("\n")
    reject(graph)
    reject(header + "\n" + dump)
    reject(dump.replace("word-bits 64", "word-bits 32", 1))
    reject(dump.replace("aarch64-apple-darwin", "aarch64-unknown-linux-gnu", 1))
    reject(dump.replace("alunan-ir 1", "alunan-ir 2", 1))


def test_graph(dump):
    prefix, start, body = dump.partition("fn zzAluLib_core_bytes_xorCycle#")
    assert start
    body, end, suffix = body.partition("\nfn ")
    changes = [
        ("v1 key: Bytes", "v1 key: [u8]"),
        ("v2: usize = 0", "v2: usize = 1"),
        ("v4: usize = 0", "v4: usize = 1"),
        ("v6 < v7", "v6 <= v7"),
        ("v1.len()", "v0.len()"),
        ("v9 == v10", "v9 != v10"),
        ("then b4 else b5", "then b3 else b5"),
        ("v12: usize = 0", "v12: usize = 1"),
        ("v0[v14]", "v0[v5]"),
        ("v1[v16]", "v1[v14]"),
        ("bitXor(v15, v17)", "bitOr(v15, v17)"),
        ("v0[v13] = v18", "v1[v13] = v18"),
        ("v5 + v20", "v5 + v12"),
        ("v3 + v21", "v3 + v2"),
        ("b5:\n", "b5:\n  return ()  @src/library/bytes.alu:54:9\n"),
        ("b3:\n", "b3:\n  p0 = Entropy\n"),
        ("b4:\n", "b4:\n  v22: Unit = v0[v3] = v15  @src/library/bytes.alu:53:9\n"),
    ]
    for before, after in changes:
        assert body.count(before) == 1, before
        reject(prefix + start + body.replace(before, after) + end + suffix)
    reject(prefix + start + body.rstrip().rsplit("\n", 1)[0] + end + suffix)
    reject(dump + "\n" + start + body)
    reject(prefix + end + suffix)


def test_call(dump):
    literal = r'b"7\xfa!="'
    assert dump.count(literal) == 1
    for other in ['b""', 'b"1"', 'b"123"', 'b"12345"', "slice v23[v139..v140]"]:
        reject(dump.replace(literal, other))
    target = "call zzAluLib_core_bytes_xorCycle#"
    reject(dump.replace(target, target + "9"))
    call, = [line for line in dump.splitlines() if target in line]
    reject(dump.replace(call, call + "\n" + call))
    reject(dump.replace(call, call.split("(")[0] + "(v0, v0)  @tests/library/codecs.alu:53:5"))
    mlir = lower(dump)
    assert "func.func @alunan_xor4(" in mlir
    assert lower(dump.replace(literal, 'b"abcd"')) == mlir


def test_paired_helper(dump):
    other = dump.replace(f"{NAME}#", f"{NAME}#1")
    verify_helper(dump, other)
    changed = other.replace("bitXor(v15, v17)", "bitOr(v15, v17)")
    try:
        verify_helper(dump, changed)
    except ValueError:
        return
    raise AssertionError("different checked loop accepted for paired timing")


def test_locations(dump):
    mlir = lower(dump)
    for op, new in [
        ("call zzAluLib_core_bytes_xorCycle#", "tests/library/codecs.alu:275:5"),
        ("if v11 then b4 else b5", "src/library/bytes.alu:300:12"),
        ("v15: u8 = v0[v14]", "src/library/bytes.alu:301:26"),
        ("v17: u8 = v1[v16]", "src/library/bytes.alu:302:35"),
        ("v19: Unit = v0[v13] = v18", "src/library/bytes.alu:303:9"),
    ]:
        file = new.split(":")[0]
        line, = [line for line in dump.splitlines() if op in line and f"  @{file}:" in line]
        instruction, _ = line.rsplit("  @", 1)
        reject(dump.replace(line, instruction))
        shifted = lower(dump.replace(line, f"{instruction}  @{new}"))
        path, row, column = new.split(":")
        assert f'"{Path(path).absolute()}":{row}:{column}' in shifted
        assert shifted.partition("module {")[2] == mlir.partition("module {")[2]


if __name__ == "__main__":
    graph = sys.stdin.read()
    test_target(graph)
    test_graph(graph)
    test_call(graph)
    test_paired_helper(graph)
    test_locations(graph)
    print("PASS checked xorCycle, unsupported loops and calls, source locations")
