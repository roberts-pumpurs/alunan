"""python3 -B scripts/mlir/scalar/lower.py SOURCE.alu < checked.dump > scalar.mlir

Only a checked, standalone dump supplies code. SOURCE names the file for MLIR
locations. The target has 64-bit Int and usize, and a 32-bit process status.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from checked_ir import darwin_arm64_graph

ARGV = "&[Bytes]"
MLIR = {"Int": "i64", "usize": "i64", "Bool": "i1", "u8": "i8", ARGV: "i32", "Bytes": "!llvm.ptr"}
LIMITS = {
    "Int": (-(1 << 63), (1 << 63) - 1),
    "usize": (0, (1 << 64) - 1),
    "Bool": (0, 1),
    "u8": (0, 255),
}
PREDICATES = {"<": "lt", "<=": "le", ">": "gt", ">=": "ge", "==": "eq", "!=": "ne"}
NAME = r"[A-Za-z_][A-Za-z_0-9]*"


@dataclass
class Instruction:
    dest: str
    op: int | str
    args: tuple[str, ...]
    loc: str


@dataclass
class Block:
    instructions: list[Instruction]
    value: str | None  # Branch condition or return value.
    targets: tuple[str, ...]
    loc: str


@dataclass
class Function:
    name: str
    params: tuple[str, ...]
    result: str
    types: dict[str, str]
    blocks: dict[str, Block]
    loc: str

    @property
    def symbol(self):
        return "@alunan_" + self.name.replace("#", "_")

    @property
    def has_index(self):
        return any(inst.op == "index" for block in self.blocks.values() for inst in block.instructions)


def expect(pattern, text):
    match = re.fullmatch(pattern, text)
    if not match:
        raise ValueError(f"unsupported checked IR {text!r}")
    return match.groups()


def located(line, path):
    op, row, col = expect(r"(.+)  @([1-9][0-9]*):([1-9][0-9]*)", line)
    return op, f'loc("{path}":{row}:{col})'


def instruction(line, types, path):
    text, loc = located(line, path)
    dest, ty, rhs = expect(r"  (v[0-9]+): (Int|usize|Bool|Bytes|u8) = (.+)", text)
    if types.setdefault(dest, ty) != ty:
        raise ValueError(f"inconsistent type for {dest} at {loc}")
    if ty in LIMITS and re.fullmatch(r"-?[0-9]+", rhs):
        low, high = LIMITS[ty]
        value = int(rhs)
        if not low <= value <= high:
            raise ValueError(f"{rhs} outside {ty} at {loc}")
        return Instruction(dest, value, (), loc)
    if m := re.fullmatch(r"copy (v[0-9]+)", rhs):
        return Instruction(dest, "copy", m.groups(), loc)
    if m := re.fullmatch(r"toInt\((v[0-9]+)\)", rhs):
        return Instruction(dest, "toInt", m.groups(), loc)
    if m := re.fullmatch(r"(v[0-9]+)\.len\(\)", rhs):
        return Instruction(dest, "len", m.groups(), loc)
    if m := re.fullmatch(r"(v[0-9]+)\[(v[0-9]+)\]", rhs):
        return Instruction(dest, "index", m.groups(), loc)
    if m := re.fullmatch(r"(v[0-9]+) (<=?|>=?|==|!=) (v[0-9]+)", rhs):
        return Instruction(dest, m[2], (m[1], m[3]), loc)
    callee, args = expect(rf"call ({NAME}#[0-9]+)\((.*)\)", rhs)
    return Instruction(dest, callee, tuple(args.split(", ")) if args else (), loc)


def parse_block(lines, types, path):
    if not lines:
        raise ValueError("missing block exit")
    ops = [instruction(line, types, path) for line in lines[:-1]]
    exit_op, loc = located(lines[-1], path)
    if exit_op == "  return ()":
        return Block(ops, None, (), loc)
    if m := re.fullmatch(r"  return (v[0-9]+)", exit_op):
        return Block(ops, m[1], (), loc)
    if m := re.fullmatch(r"  jump (b[0-9]+)", exit_op):
        return Block(ops, None, m.groups(), loc)
    test, yes, no = expect(r"  if (v[0-9]+) then (b[0-9]+) else (b[0-9]+)", exit_op)
    return Block(ops, test, (yes, no), loc)


def parse_function(text, index, path):
    header, *body = re.split(r"\n(?=b[0-9]+:)", text)
    signature, loc = located(header, path)
    name, args, result = expect(rf"fn ({NAME}#{index})\((.*)\) -> (Int|usize|Bool)", signature)
    types = {}
    if args and name == f"main#{index}":
        expect(rf"v0 {NAME}: &\[Bytes\]", args)
        types["v0"] = ARGV
    elif args:
        for i, param in enumerate(args.split(", ")):
            local, ty = expect(rf"(v{i}) {NAME}: (Int|usize|Bool)", param)
            types[local] = ty
    params = tuple(types)
    blocks = {}
    for i, chunk in enumerate(body):
        label, *lines = chunk.splitlines()
        key, = expect(rf"(b{i}):", label)
        blocks[key] = parse_block(lines, types, path)
    if not blocks:
        raise ValueError(f"missing entry block in {name}")
    return Function(name, params, result, types, blocks, loc)


def block_arguments(fn):
    pending = ["b0"]
    live = {}
    while pending:
        label = pending.pop()
        if label in live:
            continue
        block = fn.blocks[label]
        live[label] = set()
        for target in block.targets:
            if target == "b0" or target not in fn.blocks:
                raise ValueError(f"invalid edge to {target} at {block.loc}")
            pending.append(target)
    for label, block in fn.blocks.items():
        # Both arms can return, leaving an empty, unreachable join.
        unit = not block.targets and block.value is None
        if label not in live:
            if not unit or block.instructions:
                raise ValueError(f"unsupported dead block {label} in {fn.name}")
        elif unit:
            raise ValueError(f"reachable return () in {fn.name}")

    # A local needs a block argument if any path reads it before writing it.
    changed = True
    while changed:
        changed = False
        for label in reversed(live):
            block = fn.blocks[label]
            needed = set().union(*(live[target] for target in block.targets))
            if block.value:
                needed.add(block.value)
            for op in reversed(block.instructions):
                needed.discard(op.dest)
                needed.update(op.args)
            if needed != live[label]:
                live[label] = needed
                changed = True
    missing = live["b0"].difference(fn.params)
    if missing:
        raise ValueError(f"undefined locals {sorted(missing)} in {fn.name}")
    return {label: sorted(args) for label, args in live.items()}


def verify_indices(fn):
    # Single definitions and forward edges let each bound refer to one stable value.
    defined = set(fn.params)
    constants = {}
    lengths = {}
    false_bounds = {}
    incoming = {"b0": {}}
    for label, block in fn.blocks.items():
        if label not in incoming:
            continue
        bounds = incoming[label]
        for inst in block.instructions:
            if inst.dest in defined:
                raise ValueError(f"redefined {inst.dest} at {inst.loc}")
            defined.add(inst.dest)
            ty = fn.types[inst.dest]
            if isinstance(inst.op, int) and ty == "usize":
                constants[inst.dest] = inst.op
            elif inst.op == "len":
                lengths[inst.dest] = inst.args[0]
            elif inst.op in ("<", "=="):
                left, right = inst.args
                if left not in lengths or right not in constants:
                    continue
                if inst.op == "<":
                    false_bounds[inst.dest] = (lengths[left], constants[right])
                elif constants[right] == 0:
                    false_bounds[inst.dest] = (lengths[left], 1)
            elif inst.op == "index":
                base, index = inst.args
                if (fn.types[base], ty) not in ((ARGV, "Bytes"), ("Bytes", "u8")):
                    raise ValueError(f"invalid index types at {inst.loc}")
                if index not in constants or constants[index] >= bounds.get(base, 0):
                    raise ValueError(f"unproved index for {ty} = {base}[{index}] at {inst.loc}")

        for arm, target in enumerate(block.targets):
            if int(target[1:]) <= int(label[1:]):
                raise ValueError(f"back edge in indexed function at {block.loc}")
            edge = bounds.copy()
            if arm == 1 and block.value in false_bounds:
                base, minimum = false_bounds[block.value]
                edge[base] = max(edge.get(base, 0), minimum)
            if target in incoming:
                other = incoming[target]
                edge = {k: min(edge[k], other[k]) for k in edge.keys() & other.keys()}
            incoming[target] = edge


def expression(inst, values, types, functions):
    op = inst.op
    ty = types[inst.dest]
    operands = [types[arg] for arg in inst.args]
    args = ", ".join(values[arg] for arg in inst.args)
    if isinstance(op, int):
        return f"arith.constant {op} : {MLIR[ty]}"
    if op == "len":
        if operands == [ARGV] and ty == "usize":
            return f"arith.extui {args} : i32 to i64"
        if operands == ["Bytes"] and ty == "usize":
            return f"func.call @strlen({args}) : (!llvm.ptr) -> i64"
    elif ARGV in operands or "Bytes" in operands:
        raise ValueError(f"unsupported argument use at {inst.loc}")
    elif op in ("copy", "toInt"):
        source, result = (ty, ty) if op == "copy" else ("usize", "Int")
        if operands == [source] and ty == result:
            # Keep the source site even though neither operation changes bits.
            return f"arith.bitcast {args} : {MLIR[ty]} to {MLIR[ty]}"
    elif op in PREDICATES:
        left, right = operands
        pred = PREDICATES[op]
        if pred not in ("eq", "ne"):
            if left == "Bool":
                raise ValueError(f"ordered Bool comparison at {inst.loc}")
            pred = ("s" if left == "Int" else "u") + pred
        if left == right and ty == "Bool":
            return f"arith.cmpi {pred}, {args} : {MLIR[left]}"
    else:
        if op not in functions:
            raise ValueError(f"unknown callee {op} at {inst.loc}")
        callee = functions[op]
        if operands == [callee.types[p] for p in callee.params] and ty == callee.result:
            signature = ", ".join(MLIR[t] for t in operands)
            return f"func.call {callee.symbol}({args}) : ({signature}) -> {MLIR[ty]}"
    raise ValueError(f"invalid types for {op} at {inst.loc}")


def emit_function(fn, functions):
    types = fn.types
    inputs = block_arguments(fn)
    params = ", ".join(f"%{p}: {MLIR[types[p]]}" for p in fn.params)
    if fn.has_index:
        verify_indices(fn)
        params += ", %argv: !llvm.ptr"
    result = MLIR[fn.result]
    linkage = "attributes {llvm.linkage = #llvm.linkage<internal>}"
    lines = [f"  func.func private {fn.symbol}({params}) -> {result} {linkage} {{"]
    for label, block in fn.blocks.items():
        if label not in inputs:
            continue
        if label == "b0":
            values = {p: f"%{p}" for p in fn.params}
        else:
            values = {p: f"%{label}_{p}" for p in inputs[label]}
            args = ", ".join(f"{v}: {MLIR[types[p]]}" for p, v in values.items())
            lines.append(f"  ^{label}" + (f"({args})" if args else "") + ":")
        for i, inst in enumerate(block.instructions):
            dest = f"%{label}_{inst.dest}_{i}"
            if inst.op == "index":
                base, index = inst.args
                pointer = "%argv" if types[base] == ARGV else values[base]
                element = MLIR[types[inst.dest]]
                lines.append(
                    f"    {dest}_ptr = llvm.getelementptr {pointer}[{values[index]}] "
                    f": (!llvm.ptr, i64) -> !llvm.ptr, {element} {inst.loc}"
                )
                rhs = f"llvm.load {dest}_ptr : !llvm.ptr -> {element}"
            else:
                rhs = expression(inst, values, types, functions)
            lines.append(f"    {dest} = {rhs} {inst.loc}")
            values[inst.dest] = dest

        edges = []
        for target in block.targets:
            edge = f"^{target}"
            if inputs[target]:
                args = ", ".join(values[p] for p in inputs[target])
                signature = ", ".join(MLIR[types[p]] for p in inputs[target])
                edge += f"({args} : {signature})"
            edges.append(edge)
        if not edges:
            if types[block.value] != fn.result:
                raise ValueError(f"wrong return type at {block.loc}")
            exit_op = f"func.return {values[block.value]} : {result}"
        elif len(edges) == 1:
            exit_op = f"cf.br {edges[0]}"
        else:
            if types[block.value] != "Bool":
                raise ValueError(f"expected Bool at {block.loc}")
            exit_op = f"cf.cond_br {values[block.value]}, {edges[0]}, {edges[1]}"
        lines.append(f"    {exit_op} {block.loc}")
    lines.append(f"  }} {fn.loc}")
    return "\n".join(lines)


def lower(dump, source):
    dump = darwin_arm64_graph(dump)
    path = str(Path(source).absolute()).replace("\\", "\\\\").replace('"', '\\"')
    functions = {}
    for index, text in enumerate(dump.rstrip("\n").split("\n\n")):
        fn = parse_function(text, index, path)
        functions[fn.name] = fn
    entries = [fn for fn in functions.values() if fn.name.startswith("main#")]
    if len(entries) != 1 or entries[0].result != "Int":
        raise ValueError("expected one main returning Int")
    main = entries[0]
    body = "\n".join(emit_function(fn, functions) for fn in functions.values())
    params, args, signature = ("%argc: i32", "%argc", "i32") if main.params else ("", "", "")
    if main.has_index:
        body = "  func.func private @strlen(!llvm.ptr) -> i64\n" + body
        params += ", %argv: !llvm.ptr"
        args += ", %argv"
        signature += ", !llvm.ptr"
    # One unsigned test also excludes negative Int results.
    return f"""module {{
{body}
  func.func @main({params}) -> i32 {{
    %status = func.call {main.symbol}({args}) : ({signature}) -> i64 {main.loc}
    %max = arith.constant 255 : i64 {main.loc}
    %valid = arith.cmpi ule, %status, %max : i64 {main.loc}
    %code = arith.trunci %status : i64 to i32 {main.loc}
    %invalid = arith.constant 2 : i32 {main.loc}
    %exit = arith.select %valid, %code, %invalid : i32 {main.loc}
    func.return %exit : i32 {main.loc}
  }} {main.loc}
}}"""


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    try:
        print(lower(sys.stdin.read(), sys.argv[1]))
    except ValueError as error:
        sys.exit(f"unsupported scalar graph: {error}")
