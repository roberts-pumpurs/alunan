"""Run from the repository root. Write the Wave 9 path inventory to stdout."""

import re
import subprocess
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path

LOOKUP = Path("src/adr_0070_core_by_default.rs")
HOST = Path("src/adr_0071_host_environments")
COMPILER = "adr_0036_compiler_architecture/"
LOWER = COMPILER + "lower.rs"
RESOLVE = COMPILER + "resolve.rs"
DECL = re.compile(r"^(pub )?(fn|effect|handler|enum|trait|struct|type|impl) (\w+)", re.MULTILINE)
WORD = re.compile(r"(?<![.\w])\w+(?:::\w+)*")
USE = re.compile(r"\buse\s+([^;]+);")
LITERAL = re.compile(r"""//[^\n]*|b?"(?:\\.|[^"\\])*"|b'(?:\\.|[^'\\])*'""")


@dataclass
class Item:
    lookup: str
    kind: str
    source: str
    destination: str
    authority: str = "-"
    symbol: str = ""


# Names the compiler recognizes outside SOURCES and the host declaration files.
# The path table below decides which of these require an import.
BUILTINS = [
    ("adr_0043_refinement_aliases.rs", "type", "language",
     "Unit Bool usize Int Bytes Result Option u8 u32 u64 i64 Float Never"),
    (LOWER, "variant", "language", "Ok Err Some None"),
    (LOWER, "fn", "language", "panic abort"),
    (LOWER, "fn", "intrinsic", "checkedAdd wrappingAdd utf8 bytes sliceText"),
    (LOWER, "fn", "package", "getByte findText matchesPath finish"),
    ("adr_0019_cleanup_ownership.rs", "type", "package", "FinishError"),
    ("adr_0017_union_types.rs", "error", "language", "PanicInfo"),
    ("adr_0017_union_types.rs", "error", "intrinsic", "Utf8Error Overflow BoundsError"),
    ("adr_0017_union_types.rs", "error", "package", "ReadError WriteError OutOfMemory Full"),
    ("adr_0001_typed_effects/mod.rs", "effect", "language", "Stall Suspend Panic Abort Alloc Free Reset"),
    ("adr_0001_typed_effects/mod.rs", "effect", "intrinsic", "Stdin"),
    ("adr_0081_execution_restrictions.rs", "restriction", "language", "Wait"),
    (RESOLVE, "effect", "language", "Raise"),
    (RESOLVE, "marker", "language", "Copy Capability"),
    (RESOLVE, "callback", "language", "bind"),
    (COMPILER + "resolve/callbacks.rs", "bound", "language", "NoRaise"),
    (RESOLVE, "type", "intrinsic", "Allocator"),
    (RESOLVE, "type", "package", "Arena Buffer String Sequence"),
    (COMPILER + "lower/buffers.rs", "fn", "package", "appendGrowing appendWithinCapacity"),
    ("adr_0031_grant_identity.rs", "type", "package", "ReadDir AppendDir ReadFile AppendFile"),
    ("adr_0029_scoped_io/append.rs", "effect", "intrinsic",
     "FsOpenRead FsOpenAppend FsRead FsAppend FsSync FsClose"),
]
AUTHORITY = {
    "panic": "Panic", "abort": "Abort", "appendGrowing": "Alloc<A>,Free<A>",
    "Allocator": "allocator identity", "Arena": "caller storage",
    "Buffer": "allocator owner", "String": "allocator owner", "Sequence": "allocator owner",
    "ReadDir": "read grant", "AppendDir": "append grant",
    "ReadFile": "read owner", "AppendFile": "append owner",
    "SensorPort": "ProbeRead,ProbeWrite", "Lamp": "LampWrite",
    "Events": "event input", "Irq0": "interrupt input", "TcpStream": "scoped loan",
}


def location(file, text, offset):
    line = 1 + text.count("\n", 0, offset)
    return f"{file}:{line}"


def builtins():
    bits = "adr_0114_unsigned_bits.rs"
    operations = re.findall(r'"(\w+)" => Self::', Path("src", bits).read_text())
    result = {}
    for file, kind, dest, words in BUILTINS + [(bits, "fn", "intrinsic", " ".join(operations))]:
        file = Path("src", file)
        text = file.read_text()
        for name in words.split():
            start = text.index("fn call(") if name == "bytes" else 0
            if file == Path("src", RESOLVE) and kind == "type":
                start = text.index("fn scoped_signature(")
            at = text.find(f'name == "{name}"', start)
            if at < 0:
                at = re.compile(r'"&?(?:mut )?' + name + '"').search(text, start).start()
            auth = name if kind == "effect" else AUTHORITY.get(name, "-")
            result[name] = Item("bare", kind, location(file, text, at), dest, auth)
    return result


def declarations(file):
    text = file.read_text()
    matches = list(DECL.finditer(text))
    for i, match in enumerate(matches):
        public, kind, name = match.groups()
        end = matches[i + 1].start() if i + 1 < len(matches) else len(text)
        body = LITERAL.sub("", text[match.end():end])
        if kind == "enum":
            body = " ".join(re.findall(r"\(([^)]*)\)", body))
        needs = set()
        for clause in re.findall(r"\bneeds\s+(\w+(?:<\w+>)?(?:,\s*\w+\b(?!\s*:)(?:<\w+>)?)*)", body):
            needs.update(part.strip().removeprefix("zzAluHost") for part in clause.split(","))
        if kind == "effect":
            needs.add(name.removeprefix("zzAluHost"))
        auth = ",".join(sorted(needs)) or AUTHORITY.get(name.removeprefix("zzAluHost"), "-")
        yield name, kind, public, location(file, text, match.start()), auth, body


def inventory():
    items = {}
    implicit = builtins()
    text = LOOKUP.read_text()
    sources = text.split("pub const SOURCES:")[1].split("];")[0]
    groups = re.findall(r"(provider: true,\s*\.\.)?library!\((.*?)\)", sources, re.DOTALL)
    if not groups or len(groups) != sources.count("library!"):
        raise ValueError("unparsed SOURCES entry")
    for trusted, args in groups:
        values, _, types = args.partition(";")
        module, stem, *names = re.findall(r'"(.*?)"', values)
        types = re.findall(r'"(.*?)"', types)
        file = Path("src/library", stem + ".alu")
        public = {n: (kind, src, auth) for n, kind, pub, src, auth, _ in declarations(file) if pub}
        if set(public) != set(names + types):
            raise ValueError(f"{file} exports differ from SOURCES")
        for name in names + types:
            kind, src, auth = public[name]
            if (kind in ("fn", "handler")) != (name in names):
                raise ValueError(f"{file} wrong namespace for {name}")
            symbol = "zzAluHost" + name if trusted else f"zzAluLib_{module.replace('::', '_')}_{name}"
            dest = "intrinsic" if trusted and kind == "effect" else "package"
            if name == "RustError":
                dest = "intrinsic"
            if module + "::" + name in items:
                raise ValueError(f"duplicate path {module}::{name}")
            route = "SOURCES+host" if trusted else "SOURCES"
            items[module + "::" + name] = Item(route, kind, src, dest, auth, symbol)

    host = {n: (kind, src, auth) for f in sorted(HOST.glob("*.alu"))
            for n, kind, _, src, auth, _ in declarations(f) if kind != "impl"}
    constants = dict(re.findall(r'pub const (\w+): &str = "(\w+)";', (HOST / "mod.rs").read_text()))
    scopes = {m + "::" + n: constants[c] for m, n, c in re.findall(
        r'\("([\w:]+)", "(\w+)"\) => crate::host::(\w+)\.into', text)}
    libraries = text.split("const LIBRARIES:")[1].split("= &[")[1].split("];")[0]
    entries = re.findall(r'"([\w:]+)",\s*&\[(.*?)\]', libraries, re.DOTALL)
    if not entries or len(entries) != libraries.count("&["):
        raise ValueError("unparsed LIBRARIES entry")
    for module, names in entries:
        for name in re.findall(r'"(\w+)"', names):
            path = module + "::" + name
            if path in items:
                raise ValueError(f"duplicate path {path}")
            if name in {"Text", "File"}:
                src = location(LOOKUP, text, text.index(f'"{name}"'))
                item = Item("LIBRARIES", "unsupported", src, "language" if name == "Text" else "package")
            elif name in implicit and not module.startswith("std::fs::"):
                item = implicit[name]
                item.lookup = "LIBRARIES+bare" if module == "core" else "LIBRARIES"
            else:
                symbol = scopes.get(path, name if name in host else "zzAluHost" + name)
                kind, src, auth = host[symbol]
                dest = "intrinsic" if kind == "effect" or path in scopes else "package"
                if name == "appendToolEntry":
                    dest = "package"
                item = Item("LIBRARIES+host", kind, src, dest, auth, symbol)
            items[path] = item
    for name in {path.split("::")[-1] for path in items}:
        implicit.pop(name, None)
    return items | implicit


def words(text, functions):
    for match in WORD.finditer(text):
        if match[0] in functions:
            if not text[match.end():].lstrip().startswith("("):
                continue
            if text[:match.start()].rstrip().endswith("fn"):
                continue
        yield match[0]


def references(items, files):
    modules = defaultdict(dict)
    implicit = {}
    local = defaultdict(dict)
    providers = defaultdict(set)
    for path, item in items.items():
        module, _, name = path.rpartition("::")
        if module:
            modules[module][name] = path
        if item.lookup.endswith("bare"):
            implicit[name] = path
        if item.symbol:
            file = item.source.rsplit(":", 1)[0]
            key = item.symbol if file.startswith(str(HOST)) else name
            local[file][key] = path
            providers[item.symbol].add(path)

    callers = defaultdict(list)
    dependencies = {}
    for file in files:
        text = LITERAL.sub(lambda m: "\n" * m[0].count("\n"), Path(file).read_text())
        names = implicit | local.get(file, {})
        if file.startswith(str(HOST)):
            for path in ("alloc::Allocator", "alloc::Buffer", "std::io::ReadError", "std::io::WriteError"):
                names[path.split("::")[-1]] = path
        imports = {}
        for use in USE.finditer(text):
            module, _, group = use[1].rpartition("::")
            if group == "*":
                names.update(modules[module])
                continue
            for part in group.strip("{}").split(","):
                original, _, alias = part.strip().partition(" as ")
                path = modules[module].get(original)
                if path:
                    imports[path] = location(file, text, use.start())
                    names[alias or original] = path
                else:
                    names.pop(alias or original, None)
        code = USE.sub(lambda m: "\n" * m[0].count("\n"), text)
        functions = {key for key, path in names.items() if items[path].kind in {"fn", "callback"}}
        found = defaultdict(list)
        for line, content in enumerate(code.splitlines(), 1):
            for word in words(content, functions):
                for path in providers.get(word, [word if "::" in word else names.get(word)]):
                    if path not in items or items[path].source == f"{file}:{line}":
                        continue
                    if not found[path] or items[path].kind in {"fn", "callback"}:
                        found[path].append(str(line))
        for path, lines in found.items():
            callers[path].append(file + ":" + ",".join(dict.fromkeys(lines)))
        for path in imports.keys() - found.keys():
            callers[path].append("use@" + imports[path])

        if file not in local:
            continue
        bodies = defaultdict(set)
        for name, kind, _, _, _, body in declarations(Path(file)):
            if kind == "impl" and " for " in body.splitlines()[0]:
                body = name + body
                name = body.splitlines()[0].split(" for ")[1].split()[0]
            bodies[name].update(words(body, functions))
        for name, path in local[file].items():
            used = bodies[name].copy()
            # Follow private helpers in this file, e.g. digit in base64.alu.
            private = bodies.keys() - local[file].keys()
            while used & private:
                helper = min(used & private)
                private.remove(helper)
                used.update(bodies[helper])
            refs = {names[w] for w in used if w in names}
            for word in used & providers.keys():
                refs.update(providers[word])
            dependencies[path] = sorted(refs - {path})
    return callers, dependencies


def main():
    items = inventory()
    files = subprocess.check_output(["git", "ls-files", "-z", "*.alu"], text=True).split("\0")[:-1]
    callers, deps = references(items, files)
    bindings = defaultdict(list)
    for line, text in enumerate((HOST / "bindings.rs").read_text().splitlines(), 1):
        if match := re.match(r"    (\w+)\.\w+ =>", text):
            bindings[match[1]].append(str(line))

    counts = Counter()
    destinations = Counter()
    modules = set()
    hooks = {}
    for file in (HOST / "mod.rs", Path("src/adr_0092_binding_generation.rs")):
        for line, text in enumerate(file.read_text().splitlines(), 1):
            if match := re.search(r'const (\w+): &str = "(zzAlu\w+)";', text):
                hooks[match[2]] = f"{file}:{line}:{match[1]}"
    print("path", "lookup", "kind", "source", "symbol", "hook", "authority", "bindings.rs",
          "dependencies", "destination", "callers", sep="\t")
    for path, item in sorted(items.items()):
        module, _, name = path.rpartition("::")
        while module:
            modules.add(module)
            module = module.rpartition("::")[0]
        counts[item.lookup] += 1
        if item.lookup != "bare":
            destinations[item.destination] += 1
        services = {token.split("<")[0] for token in item.authority.split(",")}
        rows = [s + "@" + ",".join(bindings[s]) for s in sorted(services) if s in bindings]
        print(path, item.lookup, item.kind, item.source, item.symbol or name,
              hooks.get(item.symbol, "-"), item.authority, " ".join(rows) or "-", " ".join(deps.get(path, [])) or "-",
              item.destination, " ".join(callers[path]) or "-", sep="\t")
    roots = {m for m in modules if "::" not in m}
    print(len(files), "files,", len(items) - counts["bare"], "declaration paths,",
          counts["bare"] + counts["LIBRARIES+bare"], "bare names", file=sys.stderr)
    print(len(roots), "roots", *sorted(roots), file=sys.stderr)
    print(len(modules - roots), "modules", *sorted(modules - roots), file=sys.stderr)
    print("lookup routes", dict(sorted(counts.items())), file=sys.stderr)
    print("public path destinations", dict(sorted(destinations.items())), file=sys.stderr)


if __name__ == "__main__":
    main()
