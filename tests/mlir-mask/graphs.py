"""Recognize the ADR 0900 codec specialization and pass its shuffle to Lean."""

import re

HEADER = "alunan-ir 1 target aarch64-apple-darwin word-bits 64"
NAME = "zzAluLib_core_bytes_xorCycle"
MAIN = """fn main#2() -> Int  @tests/library/codecs.alu:16:1
b0:
  v0: [u8] = [97u8; 128]  @tests/library/codecs.alu:17:21
"""
CALL = r"""
b37:
  v111: Bytes = b"Hello"  @tests/library/codecs.alu:40:35
  v112: usize = 0  @tests/library/codecs.alu:40:56
  v113: usize = 5  @tests/library/codecs.alu:40:59
  v114: [u8] = slice v0[v112..v113]  @tests/library/codecs.alu:40:45
  v115: Unit = call zzAluLib_core_bytes_copyBytes#8(v111, v114)  @tests/library/codecs.alu:40:5
  v116: usize = 0  @tests/library/codecs.alu:41:45
  v117: usize = 5  @tests/library/codecs.alu:41:48
  v118: [u8] = slice v0[v116..v117]  @tests/library/codecs.alu:41:34
  v119: Bytes = b"7\xfa!="  @tests/library/codecs.alu:41:52
  v120: Unit = call zzAluLib_core_bytes_xorCycle#9(v118, v119)  @tests/library/codecs.alu:41:5
"""
HELPER = """fn zzAluLib_core_bytes_xorCycle#9(v0 dest: [u8], v1 key: Bytes) -> Unit  @src/library/bytes.alu:49:5
b0:
  v2: usize = 0  @src/library/bytes.alu:50:17
  v3: usize = copy v2  @src/library/bytes.alu:50:5
  v4: usize = 0  @src/library/bytes.alu:51:22
  v5: usize = copy v4  @src/library/bytes.alu:51:5
  jump b1  @src/library/bytes.alu:52:11
b1:
  v6: usize = copy v3  @src/library/bytes.alu:52:11
  v7: usize = v0.len()  @src/library/bytes.alu:52:15
  v8: Bool = v6 < v7  @src/library/bytes.alu:52:11
  if v8 then b2 else b3  @src/library/bytes.alu:52:11
b2:
  v9: usize = copy v5  @src/library/bytes.alu:53:12
  v10: usize = v1.len()  @src/library/bytes.alu:53:22
  v11: Bool = v9 == v10  @src/library/bytes.alu:53:12
  if v11 then b4 else b5  @src/library/bytes.alu:53:12
b3:
  return ()  @src/library/bytes.alu:52:11
b4:
  v12: usize = 0  @src/library/bytes.alu:53:43
  v5: usize = copy v12  @src/library/bytes.alu:53:34
  jump b5  @src/library/bytes.alu:53:9
b5:
  v13: usize = copy v3  @src/library/bytes.alu:54:14
  v14: usize = copy v3  @src/library/bytes.alu:54:31
  v15: u8 = v0[v14]  @src/library/bytes.alu:54:26
  v16: usize = copy v5  @src/library/bytes.alu:54:39
  v17: u8 = v1[v16]  @src/library/bytes.alu:54:35
  v18: u8 = bitXor(v15, v17)  @src/library/bytes.alu:54:19
  v19: Unit = v0[v13] = v18  @src/library/bytes.alu:54:9
  v20: usize = 1  @src/library/bytes.alu:55:19
  v5: usize = v5 + v20  @src/library/bytes.alu:55:9
  v21: usize = 1  @src/library/bytes.alu:56:14
  v3: usize = v3 + v21  @src/library/bytes.alu:56:9
  jump b1  @src/library/bytes.alu:52:5
"""

MLIR = """#caller = loc("@ROOT@/tests/library/codecs.alu":41:5)
#definition = loc(callsite("@ROOT@/src/library/bytes.alu":49:5 at #caller))
#zero = loc(callsite("@ROOT@/src/library/bytes.alu":50:17 at #caller))
#length = loc(callsite("@ROOT@/src/library/bytes.alu":52:15 at #caller))
#bound = loc(callsite("@ROOT@/src/library/bytes.alu":52:11 at #caller))
#branch = loc(callsite("@ROOT@/src/library/bytes.alu":52:11 at #caller))
#period = loc(callsite("@ROOT@/src/library/bytes.alu":53:22 at #caller))
#reset = loc(callsite("@ROOT@/src/library/bytes.alu":53:12 at #caller))
#done = loc(callsite("@ROOT@/src/library/bytes.alu":52:11 at #caller))
#data = loc(callsite("@ROOT@/src/library/bytes.alu":54:26 at #caller))
#key = loc(callsite("@ROOT@/src/library/bytes.alu":54:35 at #caller))
#xor = loc(callsite("@ROOT@/src/library/bytes.alu":54:19 at #caller))
#store = loc(callsite("@ROOT@/src/library/bytes.alu":54:9 at #caller))
#one = loc(callsite("@ROOT@/src/library/bytes.alu":56:14 at #caller))
#advance = loc(callsite("@ROOT@/src/library/bytes.alu":56:9 at #caller))
#back = loc(callsite("@ROOT@/src/library/bytes.alu":52:5 at #caller))
module {
  func.func @alunan_xor4(%base: memref<0xi8> loc(#caller), %length: index loc(#caller),
                         %key: memref<4xi8> loc(#caller)) attributes {llvm.bareptr} {
    %dest = memref.reinterpret_cast %base to offset: [0], sizes: [%length], strides: [1]
            : memref<0xi8> to memref<?xi8> loc(#definition)
    %zero = arith.constant 0 : index loc(#zero)
    %one = arith.constant 1 : index loc(#one)
    %four = arith.constant 4 : index loc(#period)
    %width = arith.constant 16 : index loc(#bound)
    %tail = arith.remui %length, %width : index loc(#length)
    %end = arith.subi %length, %tail : index loc(#bound)
    %full = arith.cmpi ult, %zero, %end : index loc(#bound)
    scf.if %full {
      %k = vector.load %key[%zero] {alignment = 1 : i64} : memref<4xi8>, vector<4xi8> loc(#key)
      %mask = vector.shuffle %k, %k [@LANES@]
              : vector<4xi8>, vector<4xi8> loc(#reset)
      %stop = scf.while (%i loc(#zero) = %zero) : (index) -> index {
        %more = arith.cmpi ult, %i, %end : index loc(#bound)
        scf.condition(%more) %i : index loc(#branch)
      } do {
      ^bb0(%i: index):
        %x = vector.load %dest[%i] {alignment = 1 : i64} : memref<?xi8>, vector<16xi8> loc(#data)
        %y = arith.xori %x, %mask : vector<16xi8> loc(#xor)
        vector.store %y, %dest[%i] {alignment = 1 : i64} : memref<?xi8>, vector<16xi8> loc(#store)
        %next = arith.addi %i, %width : index loc(#advance)
        scf.yield %next : index loc(#back)
      } loc(#branch)
    } loc(#branch)
    %finish = scf.while (%j loc(#zero) = %zero) : (index) -> index {
      %more = arith.cmpi ult, %j, %tail : index loc(#bound)
      scf.condition(%more) %j : index loc(#branch)
    } do {
    ^bb0(%j: index):
      %i = arith.addi %end, %j : index loc(#advance)
      %offset = arith.remui %j, %four : index loc(#reset)
      %x = memref.load %dest[%i] {alignment = 1 : i64} : memref<?xi8> loc(#data)
      %k = memref.load %key[%offset] {alignment = 1 : i64} : memref<4xi8> loc(#key)
      %y = arith.xori %x, %k : i8 loc(#xor)
      memref.store %y, %dest[%i] {alignment = 1 : i64} : memref<?xi8> loc(#store)
      %next = arith.addi %j, %one : index loc(#advance)
      scf.yield %next : index loc(#back)
    } loc(#branch)
    return loc(#done)
  } loc(#caller)
} loc(#caller)
"""


def extract(dump: str, mlir: str) -> list[int]:
    """Accept only this codec call and kernel, leaving the lane order to Lean."""
    if not dump.startswith(HEADER + "\nfn ") or dump.count("alunan-ir ") != 1:
        raise ValueError(f"expected a single graph with header {HEADER!r}")

    functions = re.split(r"(?m)(?=^fn )", dump)
    mains = [fn for fn in functions if fn.startswith("fn main#")]
    if len(mains) != 1 or not mains[0].startswith(MAIN) or CALL not in mains[0]:
        raise ValueError("expected the four-byte xorCycle call in the codec")
    helpers = [fn.rstrip("\n") for fn in functions if fn.startswith(f"fn {NAME}#")]
    if helpers != [HELPER.rstrip("\n")] or dump.count(NAME) != 2:
        raise ValueError("expected one xorCycle definition with the checked loop and one call")

    pattern = re.escape(MLIR).replace("@ROOT@", r'(?P<root>/(?:[^"\\\n]|\\["\\])*)', 1)
    pattern = pattern.replace("@ROOT@", r"(?P=root)")
    pattern = pattern.replace("@LANES@", r"(?P<lanes>[0-3](?:, [0-3]){15})")
    match = re.fullmatch(pattern, mlir)
    if not match:
        raise ValueError("expected the ADR 0900 vector loop and scalar tail")
    return [int(lane) for lane in match["lanes"].split(", ")]


def check_mutations(dump: str, mlir: str) -> None:
    extract(dump, mlir)

    def reject(graph, module, change):
        try:
            extract(graph, module)
        except ValueError:
            return
        raise AssertionError(f"accepted mutation of {change!r}")

    for before, after in [
        (HEADER + "\n", ""),
        (HEADER, HEADER + "\n" + HEADER),
        ("alunan-ir 1", "alunan-ir 2"),
        ("word-bits 64", "word-bits 32"),
        ("aarch64-apple-darwin", "aarch64-unknown-linux-gnu"),
        ("fn main#2", "fn unrelated#2"),
        ("slice v0[v116..v117]", "slice v0[v117..v116]"),
        (r'b"7\xfa!="', 'b"abc"'),
        ("xorCycle#9(v118, v119)", "xorCycle#9(v118, v118)"),
        ("call " + NAME + "#9", "call " + NAME + "#8"),
        (CALL, CALL + CALL),
        (HELPER, HELPER + "\n" + HELPER),
        (HELPER, HELPER.rsplit("  jump b1", 1)[0]),
        ("v9 == v10", "v9 != v10"),
        ("bitXor(v15, v17)", "bitOr(v15, v17)"),
        ("v0[v13] = v18", "v1[v13] = v18"),
        ("v5 + v20", "v5 + v12"),
        ("  v19: Unit = v0[v13]", "  p0 = Entropy\n  v19: Unit = v0[v13]"),
    ]:
        reject(dump.replace(before, after, 1), mlir, before)

    vector, scalar = [
        line for line in mlir.splitlines(keepends=True)
        if line.lstrip().startswith(("vector.store ", "memref.store "))
    ]
    for before, after in [
        ("strides: [1]", "strides: [2]"),
        ("%length, %width", "%length, %four"),
        ("ult, %i, %end", "ult, %i, %length"),
        ("vector.shuffle %k, %k [", "vector.shuffle %k, %k [0, "),
        ("arith.xori %x, %mask", "arith.xori %x, %x"),
        ("vector.store %y", "vector.store %x"),
        ("addi %i, %width", "addi %i, %one"),
        ("ult, %j, %tail", "ule, %j, %tail"),
        ("addi %end, %j", "addi %zero, %j"),
        ("remui %j, %four", "remui %one, %four"),
        (vector, ""),
        (scalar, ""),
        (scalar, scalar + scalar),
        ("return loc(#done)", "memref.dealloc %dest : memref<?xi8>\n    return loc(#done)"),
    ]:
        reject(dump, mlir.replace(before, after, 1), before)
