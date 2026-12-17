"""Lower the checked codec call to the four-byte mask kernel from ADR 0254.

The caller supplies disjoint live bytes, length <= PTRDIFF_MAX and four
readable key bytes. Only the key length is specialized. Each call starts
at phase zero. The dump comes from the compiler after loan checking.
"""

import re
import sys
from pathlib import Path

from checked_ir import darwin_arm64_graph

NAME = "zzAluLib_core_bytes_xorCycle"

# Each named site supplies a source location for the specialized loop.
LOOP = [
    ("", "b0:"),
    ("zero", "v2: usize = 0"),
    ("", "v3: usize = copy v2"),
    ("", "v4: usize = 0"),
    ("", "v5: usize = copy v4"),
    ("", "jump b1"),
    ("", "b1:"),
    ("", "v6: usize = copy v3"),
    ("length", "v7: usize = v0.len()"),
    ("bound", "v8: Bool = v6 < v7"),
    ("branch", "if v8 then b2 else b3"),
    ("", "b2:"),
    ("", "v9: usize = copy v5"),
    ("period", "v10: usize = v1.len()"),
    ("", "v11: Bool = v9 == v10"),
    ("reset", "if v11 then b4 else b5"),
    ("", "b3:"),
    ("done", "return ()"),
    ("", "b4:"),
    ("", "v12: usize = 0"),
    ("", "v5: usize = copy v12"),
    ("", "jump b5"),
    ("", "b5:"),
    ("", "v13: usize = copy v3"),
    ("", "v14: usize = copy v3"),
    ("data", "v15: u8 = v0[v14]"),
    ("", "v16: usize = copy v5"),
    ("key", "v17: u8 = v1[v16]"),
    ("xor", "v18: u8 = bitXor(v15, v17)"),
    ("store", "v19: Unit = v0[v13] = v18"),
    ("", "v20: usize = 1"),
    ("", "v5: usize = v5 + v20"),
    ("one", "v21: usize = 1"),
    ("advance", "v3: usize = v3 + v21"),
    ("back", "jump b1"),
]


def located(line):
    match = re.fullmatch(r'(.+)  @([A-Za-z0-9_./-]+):([1-9][0-9]*):([1-9][0-9]*)', line)
    if not match:
        raise ValueError(f"missing or invalid source location on {line!r}")
    op, path, row, column = match.groups()
    # DWARF resolves relative file names against the codec's directory.
    source = str(Path(path).absolute()).replace("\\", "\\\\").replace('"', '\\"')
    return op.strip(), f'"{source}":{row}:{column}'


def checked_sites(dump):
    functions = re.split(r"(?m)(?=^fn )", dump)
    helpers = [fn for fn in functions if fn.startswith(f"fn {NAME}#")]
    if len(helpers) != 1:
        raise ValueError(f"expected one definition of {NAME}")
    header, *body = helpers[0].rstrip().splitlines()
    signature, definition = located(header)
    match = re.fullmatch(rf"fn ({NAME}#[0-9]+)\(v0 dest: \[u8\], v1 key: Bytes\) -> Unit", signature)
    if not match:
        raise ValueError(f"unsupported signature {signature!r}")
    symbol = match[1]

    sites = {"definition": definition}
    if len(body) != len(LOOP):
        raise ValueError(f"expected {len(LOOP)} block labels and operations in {symbol}")
    for line, (site, expected) in zip(body, LOOP):
        if expected.endswith(":"):
            op = line
        else:
            op, origin = located(line)
            if site:
                sites[site] = origin
        if op != expected:
            raise ValueError(f"expected {expected!r} in {symbol}, got {line!r}")

    return checked_call(dump, symbol), sites


def checked_call(dump, symbol):
    # Require adjacent argument definitions in the same block as the call.
    lines = dump.splitlines()
    calls = [i for i, line in enumerate(lines) if f" = call {NAME}#" in line]
    if len(calls) != 1 or calls[0] < 2:
        raise ValueError("expected one direct codec call")
    i = calls[0]
    dest, _ = located(lines[i - 2])
    key, _ = located(lines[i - 1])
    call, caller = located(lines[i])
    args = re.fullmatch(rf"v[0-9]+: Unit = call {symbol}\((v[0-9]+), (v[0-9]+)\)", call)
    if not args or args[1] == args[2]:
        raise ValueError(f"unsupported call at {caller}")
    if not re.fullmatch(rf"{args[1]}: \[u8\] = slice v[0-9]+\[v[0-9]+\.\.v[0-9]+\]", dest):
        raise ValueError(f"expected a byte slice at {caller}")
    # dump-ir uses Rust's escape_ascii, so one escaped byte can take four characters.
    byte = r"""(?:[^"\\]|\\(?:x[0-9a-f]{2}|["'\\nrt]))"""
    if not key.isascii() or not re.fullmatch(rf'{args[2]}: Bytes = b"{byte}{{4}}"', key):
        raise ValueError(f"expected a distinct four-byte key at {caller}")
    return caller


def lower(dump):
    caller, sites = checked_sites(darwin_arm64_graph(dump))
    locations = [f"#caller = loc({caller})"]
    locations += [f"#{name} = loc(callsite({origin} at #caller))" for name, origin in sites.items()]

    # llvm.bareptr needs static memrefs. The empty view carries only the base
    # pointer. The length argument supplies the extent before any access.
    # LLVM 21 lowers scf.for with a signed comparison. Use explicit ult.
    # The tail starts after whole mask cycles, so j % 4 is (end + j) % 4.
    return "\n".join(locations) + """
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
      %mask = vector.shuffle %k, %k [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3]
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


if __name__ == "__main__":
    try:
        sys.stdout.write(lower(sys.stdin.read()))
    except ValueError as error:
        sys.exit(f"lower.py: {error}")
