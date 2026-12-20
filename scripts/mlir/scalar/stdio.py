"""Compile a standalone program or locked package to an arm64 macOS executable."""

from __future__ import annotations

import argparse
import ast
import os
import re
import subprocess as sp
import sys
from dataclasses import dataclass
from pathlib import Path

from lower import ARGV, PREDICATES, darwin_arm64_graph, expect

HERE = Path(__file__).resolve().parent
PTR = "!llvm.ptr"
HOST = {
    "Stdin.read": "read",
    "Stdout.line": "stdout",
    "Stderr.line": "stderr",
    "zzAluHostStdout.line": "stdout",
    "zzAluHostStderr.line": "stderr",
}
RUNTIME = {
    "read": 2,
    "stdout": 2,
    "stderr": 2,
    "argument": 3,
    "empty": 1,
    "append": 4,
    "release": 2,
}


BITS = {
    "bitAnd": "andi",
    "bitOr": "ori",
    "bitXor": "xori",
    "wrappingAdd": "addi",
    "shiftLeft": "shli",
    "shiftRight": "shrui",
}
WIDTH = {"u8": 8, "u32": 32, "u64": 64, "usize": 64}


def words(ty):
    if ty in ("Bytes", "[u8]", ARGV):
        return 2
    if re.fullmatch(r"zzAlu\d+_\w+", ty):
        return 1
    if ty == "Buffer" or re.fullmatch(r"Result<\w+, .+>", ty):
        return 3
    if ty in WIDTH or ty in (
        "Bool",
        "Int",
        "Unit",
        "ReadError",
        "WriteError",
        "OutOfMemory",
    ):
        return 1
    raise ValueError(f"unsupported local type {ty}")


def items(text):
    return tuple(text.split(", ")) if text else ()


@dataclass(frozen=True)
class Handler:
    target: str
    captures: tuple[str, ...]
    bindings: tuple[Handler, ...]


@dataclass
class Function:
    name: str
    params: dict[str, str]
    result: str
    handlers: dict[str, str]
    body: list[tuple[str, str]]
    loc: str


def parse(text, source):
    def located(line):
        op, path, row, col = expect(r"(.+)  @(?:(.+):)?(\d+):(\d+)", line)
        path = str(Path(path or source).absolute()).replace("\\", "\\\\").replace('"', '\\"')
        return op, f'loc("{path}":{row}:{col})'

    header, *lines = text.splitlines()
    signature, loc = located(header)
    name, args, result = expect(r"fn ([\w.]+#\d+)\((.*)\) -> (.+)", signature)
    params = dict(
        expect(r"(?:capture )?(v\d+) \w+: (.+)", a)
        for a in re.split(r", (?=(?:capture )?v\d+ )", args)
        if a
    )
    handlers = {}
    body = []
    for line in lines:
        if line.startswith("  p"):
            key, value = line.strip().split(" = ")
            handlers[key] = value
        elif line.startswith("  h"):
            key, value = located(line.strip())[0].split(" = ")
            handlers[key] = value
        elif line.endswith(":"):
            body.append((line, loc))
        else:
            body.append(located(line.strip()))
    return Function(name, params, result, handlers, body, loc)


def signature(n):
    return ", ".join([PTR] * n)


class Module:
    def __init__(self, functions):
        self.functions = functions
        self.symbols = {}
        self.code = [
            f"func.func private @alu_{name}({signature(n)})" for name, n in RUNTIME.items()
        ]
        self.code.append("func.func private @abort()")
        self.literals = {}
        self.records = {}
        self.tags = {}
        self.variants = {}
        for fn in functions.values():
            for op, _ in fn.body:
                if m := re.fullmatch(r"v\d+: (\w+) = (zzAlu\d+_\w+)\.\w+\((.*)\)", op):
                    self.variants[m[2]] = max(self.variants.get(m[2], 0), len(items(m[3])))
                if m := re.fullmatch(r"v\d+: (\w+) = \1 \{ (.+) \}", op):
                    fields = tuple(field.split(": ")[0] for field in items(m[2]))
                    if self.records.setdefault(m[1], fields) != fields:
                        raise ValueError(f"inconsistent field order for {m[1]}")

    def words(self, ty):
        if ty in self.variants:
            return 1 + self.variants[ty]
        if ty in self.records:
            return len(self.records[ty])
        return words(ty)

    def literal(self, data):
        if data not in self.literals:
            name = f"@bytes{len(self.literals)}"
            self.literals[data] = name
            encoded = "".join(f"\\{b:02X}" for b in data + b"\0")
            self.code.append(f'llvm.mlir.global private constant {name}("{encoded}")')
        return self.literals[data]

    def specialize(self, name, bindings):
        # Pass captured addresses across each call. Only the handler identities
        # and the positions of their captures determine the specialized body.
        actual = []

        def bind(handler):
            captures = []
            for value in handler.captures:
                captures.append(f"%env{len(actual)}")
                actual.append(value)
            return Handler(handler.target, tuple(captures), tuple(map(bind, handler.bindings)))

        formal = tuple(map(bind, bindings))
        key = name, formal
        if key not in self.symbols:
            fn = self.functions[name]
            symbol = "@alu_entry" if name.startswith("main#") else f"@fn{len(self.symbols)}"
            self.symbols[key] = symbol
            self.code.append(Emitter(self, fn, formal).emit(symbol, len(actual)))
        return self.symbols[key], actual


class Emitter:
    def __init__(self, module, fn, bindings):
        self.module = module
        self.fn = fn
        self.types = fn.params.copy()
        self.lines = []
        self.aliases = {}
        self.loc = fn.loc
        self.handlers = {}
        params = [k for k in fn.handlers if k.startswith("p")]
        self.handlers.update(zip(params, bindings, strict=True))
        for key, desc in fn.handlers.items():
            if key.startswith("h"):
                args, target, env = expect(r"[\w ]+\((.*?)\) with ([\w.]+#\d+)(?:\[(.*)\])?", desc)
                self.handlers[key] = Handler(
                    target,
                    tuple("%" + v for v in items(args)),
                    tuple(self.handlers[p] for p in items(env)),
                )

    def op(self, text):
        self.lines.append(f"    {text} {self.loc}")

    def value(self, text):
        var = f"%t{len(self.lines)}"
        self.op(f"{var} = {text}")
        return var

    def const(self, number):
        return self.value(f"arith.constant {number} : i64")

    def field(self, slot, i):
        base = self.aliases.get("%" + slot, "%" + slot)
        if i == 0:
            return base
        return self.value(f"llvm.getelementptr {base}[{i}] : ({PTR}) -> {PTR}, i64")

    def load(self, slot, i=0, ty="i64"):
        return self.value(f"llvm.load {self.field(slot, i)} : {PTR} -> {ty}")

    def store(self, slot, val, i=0, ty="i64"):
        self.op(f"llvm.store {val}, {self.field(slot, i)} : {ty}, {PTR}")

    def call(self, symbol, args):
        self.op(f"func.call {symbol}({', '.join(args)}) : ({signature(len(args))}) -> ()")

    def runtime(self, name, *args):
        if len(args) != RUNTIME[name]:
            raise ValueError(f"invalid {name} arguments at {self.loc}")
        self.call("@alu_" + name, ["%" + a for a in args])

    def invoke(self, dest, target, args, bindings):
        fn = self.module.functions[target]
        if len(args) != len(fn.params) or self.types[dest] != fn.result:
            raise ValueError(f"invalid call to {target}")
        args = [self.aliases.get(arg, arg) for arg in args]
        symbol, env = self.module.specialize(target, bindings)
        self.call(symbol, ["%" + dest, *args, *env])

    def compare(self, pred, a, b):
        return self.value(f"arith.cmpi {pred}, {a}, {b} : i64")

    def guard(self, test):
        label = f"^valid{len(self.lines)}"
        self.op(f"cf.cond_br {test}, {label}, ^invalid")
        self.lines.append(f"  {label}:")

    def pointer(self, base, offset):
        data = self.load(base, ty=PTR)
        return self.value(f"llvm.getelementptr {data}[{offset}] : ({PTR}, i64) -> {PTR}, i8")

    def bits(self, op, ty, left, right):
        width = WIDTH[ty]
        a, b = self.load(left), self.load(right)
        if op == "rotateLeft":
            mask = self.const(width - 1)
            shift = self.value(f"arith.andi {b}, {mask} : i64")
            neg = self.value(f"arith.subi {self.const(0)}, {b} : i64")
            reverse = self.value(f"arith.andi {neg}, {mask} : i64")
            high = self.value(f"arith.shli {a}, {shift} : i64")
            low = self.value(f"arith.shrui {a}, {reverse} : i64")
            result = self.value(f"arith.ori {high}, {low} : i64")
        else:
            result = self.value(f"arith.{BITS[op]} {a}, {b} : i64")
        if width < 64:
            result = self.value(f"arith.andi {result}, {self.const((1 << width) - 1)} : i64")
        return result

    def tag(self, variant):
        # Zero is success. The runtime reserves 1 through 3 for native errors.
        return self.const(self.module.tags.setdefault(variant, 4 + len(self.module.tags)))

    def construct(self, dest, tag, payload):
        capacity = self.module.words(self.types[dest]) - 1
        if len(payload) > capacity:
            raise ValueError(f"unsupported payload at {self.loc}")
        self.store(dest, tag)
        for i in range(capacity):
            self.store(dest, payload[i] if i < len(payload) else self.const(0), i + 1)

    def unwrap(self, dest, src):
        n = self.module.words(self.types[dest])
        if n > 2:
            raise ValueError(f"unsupported result at {self.loc}")
        for i in range(n):
            self.store(dest, self.load(src, i + 1), i)

    def assign(self, dest, ty, rhs):
        if rhs.isdecimal():
            self.store(dest, self.const(int(rhs)))
        elif rhs.startswith('b"'):
            data = ast.literal_eval(rhs)
            symbol = self.module.literal(data)
            self.store(dest, self.value(f"llvm.mlir.addressof {symbol} : {PTR}"), ty=PTR)
            self.store(dest, self.const(len(data)), 1)
        elif m := re.fullmatch(r"\[(\d+)u8; (\d+)\]", rhs):
            n = self.const(int(m[2]))
            fill = self.value(f"arith.constant {m[1]} : i8")
            self.op(
                f'"llvm.intr.memset"(%array_{dest}, {fill}, {n}) <{{isVolatile = false}}> : ({PTR}, i8, i64) -> ()'
            )
            self.store(dest, f"%array_{dest}", ty=PTR)
            self.store(dest, n, 1)
        elif m := re.fullmatch(r"(?:copy|move) (v\d+)", rhs):
            if "%" + dest in self.aliases:
                return
            width = self.module.words(ty)
            if width > self.module.words(self.types[m[1]]):
                raise ValueError(f"incompatible copy at {self.loc}")
            for i in range(width):
                self.store(dest, self.load(m[1], i), i)
        elif m := re.fullmatch(r"(\w+) \{ (.+) \}", rhs):
            for i, field in enumerate(items(m[2])):
                _, src = field.split(": ")
                if self.module.words(self.types[src]) != 1:
                    raise ValueError("expected scalar record field")
                self.store(dest, self.load(src), i)
        elif m := re.fullmatch(r"(v\d+)\.(\w+)(?: = (v\d+))?", rhs):
            base, field, src = m.groups()
            record = self.types[base].removeprefix("&").partition(" only ")[0]
            index = self.module.records[record].index(field)
            if src:
                if self.module.words(self.types[src]) != 1:
                    raise ValueError(rhs)
                self.store(base, self.load(src), index)
            else:
                self.store(dest, self.load(base, index))
        elif m := re.fullmatch(
            r"(bitAnd|bitOr|bitXor|shiftLeft|shiftRight|wrappingAdd|rotateLeft)\((v\d+), (v\d+)\)",
            rhs,
        ):
            self.store(dest, self.bits(m[1], ty, m[2], m[3]))
        elif m := re.fullmatch(r"payload (v\d+)", rhs):
            self.unwrap(dest, m[1])
        elif m := re.fullmatch(r"error payload (v\d+)\[(\d+)\]", rhs):
            index = int(m[2]) + 1
            if index >= self.module.words(self.types[m[1]]):
                raise ValueError(rhs)
            self.store(dest, self.load(m[1], index))
        elif m := re.fullmatch(r"(zzAlu\d+_\w+\.\w+)(?:\((.*)\))?", rhs):
            values = items(m[2])
            if any(self.module.words(self.types[v]) != 1 for v in values):
                raise ValueError(rhs)
            self.construct(dest, self.tag(m[1]), [self.load(v) for v in values])
        elif m := re.fullmatch(r"(v\d+)\.len\(\)", rhs):
            self.store(dest, self.load(m[1], 1))
        elif m := re.fullmatch(r"!(v\d+)", rhs):
            self.store(dest, self.value(f"arith.xori {self.load(m[1])}, {self.const(1)} : i64"))
        elif m := re.fullmatch(r"(v\d+) (<=?|>=?|==|!=|\+|-) (v\d+)", rhs):
            left, op, right = m.groups()
            a, b = self.load(left), self.load(right)
            if op in ("+", "-"):
                if ty != "usize":
                    raise ValueError(f"unsupported arithmetic on {ty}")
                kind = "addi" if op == "+" else "subi"
                result = self.value(f"arith.{kind} {a}, {b} : i64")
            else:
                pred = PREDICATES[op]
                if pred not in ("eq", "ne"):
                    pred = ("s" if self.types[left] == "Int" else "u") + pred
                test = self.compare(pred, a, b)
                result = self.value(f"arith.extui {test} : i1 to i64")
            self.store(dest, result)
        elif m := re.fullmatch(r"slice (v\d+)\[(v\d+)\.\.(v\d+)\]", rhs):
            base, start, end = m.groups()
            if self.types[base] not in ("[u8]", "Bytes") or ty not in ("[u8]", "Bytes"):
                raise ValueError(f"unsupported slice at {self.loc}")
            lo, hi = self.load(start), self.load(end)
            self.guard(self.compare("ule", lo, hi))
            self.guard(self.compare("ule", hi, self.load(base, 1)))
            self.store(dest, self.pointer(base, lo), ty=PTR)
            self.store(dest, self.value(f"arith.subi {hi}, {lo} : i64"), 1)
        elif m := re.fullmatch(r"(v\d+)\[(v\d+)\](?: = (v\d+))?", rhs):
            base, index, src = m.groups()
            if self.types[base] not in ("[u8]", "Bytes", ARGV) or self.types[index] != "usize":
                raise ValueError(f"unsupported index at {self.loc}")
            if src and (self.types[base] != "[u8]" or self.types[src] != "u8"):
                raise ValueError(f"unsupported store at {self.loc}")
            offset = self.load(index)
            self.guard(self.compare("ult", offset, self.load(base, 1)))
            if self.types[base] == ARGV:
                self.runtime("argument", dest, base, index)
            else:
                ptr = self.pointer(base, offset)
                if src:
                    byte = self.value(f"arith.trunci {self.load(src)} : i64 to i8")
                    self.op(f"llvm.store {byte}, {ptr} : i8, {PTR}")
                else:
                    byte = self.value(f"llvm.load {ptr} : {PTR} -> i8")
                    self.store(dest, self.value(f"arith.extui {byte} : i8 to i64"))
        elif m := re.fullmatch(r"call ([\w.]+#\d+)(?:\[(.*)\])?\((.*)\)", rhs):
            self.invoke(
                dest,
                m[1],
                ["%" + a for a in items(m[3])],
                tuple(self.handlers[h] for h in items(m[2])),
            )
        elif m := re.fullmatch(r"request ([\w. ]+) via (p\d+)\((.*)\)", rhs):
            handler = self.handlers[m[2]]
            if handler.target in HOST:
                if m[1] != handler.target:
                    raise ValueError(f"unsupported host request {rhs} at {self.loc}")
                self.runtime(HOST[handler.target], dest, *items(m[3]))
            else:
                args = [*handler.captures, *("%" + a for a in items(m[3]))]
                self.invoke(dest, handler.target, args, handler.bindings)
        elif m := re.fullmatch(r"([\w.]+)\((v\d+)\)", rhs):
            if m[1] == "Ok":
                n = self.module.words(self.types[m[2]])
                self.construct(dest, self.const(0), [self.load(m[2], i) for i in range(n)])
            elif m[1] in ("widenU32", "widenU64", "widenUsize"):
                self.store(dest, self.load(m[2]))
            elif m[1] == "lowByte":
                self.store(
                    dest,
                    self.value(f"arith.andi {self.load(m[2])}, {self.const(255)} : i64"),
                )
            elif m[1] in HOST:
                self.runtime(HOST[m[1]], dest, m[2])
            else:
                raise ValueError(rhs)
        elif m := re.fullmatch(r"(v\d+) is (.+)", rhs):
            err = self.load(m[1])
            if m[2] == "Ok(_)":
                test = self.compare("eq", err, self.const(0))
            elif m[2] in ("Ok(true)", "Ok(false)"):
                ok = self.compare("eq", err, self.const(0))
                flag = self.compare("eq", self.load(m[1], 1), self.const(int(m[2] == "Ok(true)")))
                test = self.value(f"arith.andi {ok}, {flag} : i1")
            elif (variant := re.fullmatch(r"(zzAlu\d+_\w+\.\w+)(?:\(_\))?", m[2])) or (
                variant := re.fullmatch(r"Err\((zzAlu\d+_\w+\.\w+)\)", m[2])
            ):
                test = self.compare("eq", err, self.tag(variant[1]))
            else:
                tag = {"Err(error: ReadError)": 1, "Err(error: WriteError)": 2}[m[2]]
                test = self.compare("eq", err, self.const(tag))
            self.store(dest, self.value(f"arith.extui {test} : i1 to i64"))
        elif m := re.fullmatch(r"Err\((zzAlu\d+_\w+\.\w+)\)", rhs):
            self.construct(dest, self.tag(m[1]), [])
        elif rhs in ("Err(Write(StorageFull))", "Err(Write(BrokenPipe))"):
            self.construct(dest, self.const(2), [])
        elif rhs == "Buffer.empty()":
            self.runtime("empty", dest)
        elif m := re.fullmatch(r"Buffer.free\(move (v\d+), (v\d+)\)", rhs):
            self.runtime("release", *m.groups())
        elif m := re.fullmatch(r"appendGrowing\((v\d+), (v\d+), (v\d+)\)", rhs):
            self.runtime("append", dest, *m.groups())
        elif m := re.fullmatch(r"(v\d+)\.bytes\(\)", rhs):
            for i in range(2):
                self.store(dest, self.load(m[1], i), i)
        elif m := re.fullmatch(r"(v\d+)\.clear\(\)", rhs):
            self.store(m[1], self.const(0), 1)
        else:
            raise ValueError(f"unsupported operation {rhs} at {self.loc}")

    def emit(self, symbol, nenv):
        args = ["out", *self.fn.params, *(f"env{i}" for i in range(nenv))]
        if symbol == "@alu_entry":
            args.extend(f"unused{i}" for i in range(len(args), 3))
        params = ", ".join(f"%{a}: {PTR}" for a in args)
        visibility = "" if symbol == "@alu_entry" else "private "
        linkage = "attributes {llvm.linkage = #llvm.linkage<internal>}" if visibility else ""
        self.lines.append(f"  func.func {visibility}{symbol}({params}) {linkage} {{")
        arrays = {}
        for op, _ in self.fn.body:
            if m := re.fullmatch(r"(v\d+): (.+?) = (.+)", op):
                dest, ty, rhs = m.groups()
                self.types[dest] = ty
                if ty.startswith("&zzAlu") or " only {" in ty:
                    (src,) = expect(r"copy (v\d+)", rhs)
                    if self.types[src] not in self.module.records or "%" + dest in self.aliases:
                        raise ValueError(f"unsupported borrow {op}")
                    self.aliases["%" + dest] = "%" + src
                if size := re.fullmatch(r"\[(\d+)u8; (\d+)\]", rhs):
                    arrays[dest] = int(size[2])
            elif m := re.match(r"try (v\d+) -> ok (v\d+)", op):
                self.types[m[2]] = expect(r"Result<(\w+), .+>", self.types[m[1]])[0]
        for slot, ty in self.types.items():
            if slot not in self.fn.params and "%" + slot not in self.aliases:
                self.op(
                    f"%{slot} = llvm.alloca {self.const(self.module.words(ty))} x i64 : (i64) -> {PTR}"
                )
        for slot, size in arrays.items():
            self.op(f"%array_{slot} = llvm.alloca {self.const(size)} x i8 : (i64) -> {PTR}")
        self.op("cf.br ^b0")
        for op, loc in self.fn.body:
            self.loc = loc
            if re.fullmatch(r"b\d+:", op):
                self.lines.append("  ^" + op)
            elif m := re.fullmatch(r"(v\d+): (.+?) = (.+)", op):
                self.assign(*m.groups())
            elif m := re.fullmatch(r"jump (b\d+)", op):
                self.op(f"cf.br ^{m[1]}")
            elif m := re.fullmatch(r"if (v\d+) then (b\d+) else (b\d+)", op):
                test = self.compare("ne", self.load(m[1]), self.const(0))
                self.op(f"cf.cond_br {test}, ^{m[2]}, ^{m[3]}")
            elif m := re.fullmatch(r"try (v\d+) -> ok (v\d+) in (b\d+), err (b\d+)", op):
                self.unwrap(m[2], m[1])
                test = self.compare("eq", self.load(m[1]), self.const(0))
                self.op(f"cf.cond_br {test}, ^{m[3]}, ^{m[4]}")
            elif m := re.fullmatch(r"return (v\d+)", op):
                if self.module.words(self.types[m[1]]) != self.module.words(self.fn.result):
                    raise ValueError(f"return layout mismatch at {self.loc}")
                for i in range(self.module.words(self.fn.result)):
                    self.store("out", self.load(m[1], i), i)
                self.op("func.return")
            elif op == "return ()":
                if self.fn.result == "Unit":
                    self.store("out", self.const(0))
                    self.op("func.return")
                else:
                    self.op("cf.br ^invalid")
            else:
                raise ValueError(f"unsupported terminator {op}")
        self.lines.append("  ^invalid:")
        self.call("@abort", [])
        self.op("llvm.unreachable")
        self.lines.append(f"  }} {self.fn.loc}")
        return "\n".join(self.lines)


def lower(dump, source):
    graph = darwin_arm64_graph(dump)
    functions = [parse(text, source) for text in graph.strip().split("\n\n")]
    (main,) = [f for f in functions if f.name.startswith("main#")]
    if list(main.params.values()) not in ([], [ARGV], [ARGV, "Allocator"]) or main.result != "Int":
        raise ValueError("unsupported entry signature")
    hosts = {
        "zzAluHostStdout": "zzAluHostStdout.line",
        "zzAluHostStderr": "zzAluHostStderr.line",
    }
    bindings = []
    for key, service in main.handlers.items():
        if key.startswith("p"):
            if service not in hosts:
                raise ValueError(f"unsupported entry service {service}")
            bindings.append(Handler(hosts[service], (), ()))
    module = Module({f.name: f for f in functions})
    try:
        module.specialize(main.name, bindings)
    except KeyError as error:
        raise ValueError(f"unsupported graph operand {error}") from error
    return "module {\n" + "\n".join(module.code) + "\n}\n"


def dump(source, action, binary=None):
    cmd = [os.environ["ALUNAN"], action, "--target", "aarch64-apple-darwin"]
    if binary:
        cmd.extend(["--bin", binary])
    if source.is_dir():
        return sp.check_output([*cmd, "--locked"], cwd=source, text=True)
    return sp.check_output([*cmd, source], text=True)


def build(source, out, binary=None):
    out.mkdir(parents=True)
    graph = dump(source, "dump-ir", binary)
    (out / "checked.dump").write_text(graph)
    mlir = out / "program.mlir"
    mlir.write_text(lower(graph, source))
    with (out / "object.jsonl").open("w") as log:
        sp.run(
            [sys.executable, "-B", HERE.parent / "object.py", mlir, out],
            stdout=log,
            check=True,
        )
    sp.run(["llvm-dwarfdump", "--verify", out / "mask.o"], check=True, stdout=sp.DEVNULL)
    sp.run(
        [
            "clang",
            "-target",
            "arm64-apple-macosx11.0.0",
            "-O2",
            HERE / "stdio.c",
            out / "mask.o",
            "-o",
            out / "program",
        ],
        check=True,
    )
    return out / "program"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--bin", dest="binary")
    args = parser.parse_args()
    try:
        print(build(args.source, args.out, args.binary))
    except ValueError as error:
        sys.exit(f"unsupported MLIR program: {error}")
