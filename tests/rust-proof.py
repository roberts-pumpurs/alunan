"""Regenerate the reviewed checksum and check the Rust and bridge proofs."""

import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

import tomllib

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "examples/rust-checksum"
ALUNAN = ROOT / "target/debug/alunan"
TARGET = "aarch64-apple-darwin"
NIGHTLY = "nightly-2026-11-25"
COMPILER = "739adecd444342128b4ef32cbbd8352856cb1651"
CHARON_REV = "bea3fcc27f625ee05ffe2a1acd1d761e8d2f32b9"
AENEAS_REV = "ab0f2177190919e93e9ad19ede397c239ab229eb"


def run(cwd, *args, env=None):
    cmd = subprocess.run(
        args, cwd=cwd, env=env, text=True, capture_output=True, check=False
    )
    if cmd.returncode:
        raise RuntimeError(f"{args}\n{cmd.stdout}{cmd.stderr}")
    return cmd.stdout


def snapshot(work):
    # Ask the compiler for new outputs. Never reuse an edited inspection copy.
    app = work / "package"
    shutil.copytree(APP, app, ignore=shutil.ignore_patterns("target"))
    report = run(app, ALUNAN, "explain", "--host", "--locked", "--bin", "reviewed")
    assert f"Rust {NIGHTLY}, {TARGET} release, panic=abort, lto=thin" in report
    assert "reviewed byte-sum v1" in report and "Rust core runtime" in report
    (workspace,) = re.findall(r"generated workspace (.*)", report)
    (generated,) = re.findall(r"Generated Rust sources (.*)", report)
    source = work / "bridge"
    shutil.copytree(workspace, source)
    shutil.copytree(generated, source, dirs_exist_ok=True)
    lock = tomllib.loads((app / "alunan.lock").read_text())["rust"][
        "src/bin/reviewed.alu"
    ]
    assert (source / "Cargo.lock").read_text() == lock["cargo_lock"]
    manifest = source / "Cargo.toml"
    cargo = manifest.read_text().replace("[lib]", '[lib]\ncrate-type=["staticlib"]')
    manifest.write_text(cargo + '\n[profile.release]\npanic="abort"\nlto="thin"\n')
    adapter = source / "alunan_adapter_0/Cargo.toml"
    dep = tomllib.loads(adapter.read_text())["dependencies"]["alu_checksums"]
    assert dep == {
        "package": "byte-sum",
        "features": ["digest"],
        "default-features": False,
        "path": dep["path"],
    }
    assert Path(dep["path"]).resolve() == (app / "checksums").resolve()
    (symbol,) = re.findall(
        r"fn (alu_rust_[a-f0-9]{64})\(", (source / "lib.rs").read_text()
    )
    c = run(app, ALUNAN, "dump-c", "--bin", "reviewed", "--locked")
    run(app, ALUNAN, "run", "--bin", "reviewed", "--locked")
    print("Reviewed command exited 0")
    (source / "caller.c").write_text(c)
    (wrapper,) = re.findall(r"static uint32_t alu_rust_0\(Bytes bytes\) .*", c)
    assert (
        wrapper
        == f"static uint32_t alu_rust_0(Bytes bytes) {{ return {symbol}(bytes.data, bytes.len); }}"
    )
    for path in [
        app / "checksums/src/lib.rs",
        app / "checksums/Cargo.toml",
        manifest,
        adapter,
        source / "Cargo.lock",
        source / "lib.rs",
        source / "alunan_adapter_0/lib.rs",
    ]:
        print(hashlib.sha256(path.read_bytes()).hexdigest(), path.relative_to(work))
    dump = (ALUNAN, "dump-lean", "--bin", "reviewed", "--locked", "--item", "checksum")
    try:
        run(app, *dump)
    except RuntimeError as err:
        assert "requires --assume rust::checksums::digest" in str(err)
    else:
        raise AssertionError("export silently assumed Rust")
    export = (*dump, "--assume", "rust::checksums::digest")
    (work / "Subject.lean").write_text(run(app, *export))
    command = app / "src/bin/reviewed.alu"
    original = command.read_text()

    def graph(item, namespace, *options):
        # Keep each export intact apart from the shared Subject namespace.
        graph = run(
            app, *dump[:-1], item, "--assume", "rust::checksums::digest", *options
        )
        assert graph.count("Subject") == (4 if "--machine" in options else 2)
        return graph.replace("namespace Subject\n", f"namespace {namespace}\n").replace(
            "end Subject\n", f"end {namespace}\n"
        )

    (work / "WindowGraph.lean").write_text(graph("window", "WindowGraph"))
    (work / "SwapGraph.lean").write_text(graph("swapSum", "SwapGraph"))
    (work / "IncrementGraph.lean").write_text(
        graph("incrementSum", "IncrementGraph", "--machine")
    )
    command.write_text(original.replace("    bytes[1] = 1u8;\n", ""))
    (work / "WrongIncrement.lean").write_text(
        graph("incrementSum", "IncrementGraph", "--machine")
    )
    command.write_text(original.replace("&data[first..past]", "&data[0..past]"))
    (work / "WrongWindow.lean").write_text(graph("window", "WindowGraph"))
    command.write_text(original.replace("    bytes[0] = b;\n    bytes[1] = a;\n", ""))
    (work / "WrongSwap.lean").write_text(graph("swapSum", "SwapGraph"))
    command.write_text(
        original.replace(
            "before == checksum(&bytes[0..2])", "before == checksum(first)"
        )
    )
    try:
        graph("swapSum", "SwapGraph")
    except RuntimeError as err:
        assert "borrow" in str(err), err
    else:
        raise AssertionError("accepted writes while the first slice is still borrowed")
    print("Retaining the first slice across writes rejected by Alunan")
    command.write_text(original.replace("digest(data)", 'digest(b"")'))
    (work / "Wrong.lean").write_text(run(app, *export))
    command.write_text(original)
    return source, symbol, app / "checksums/src/lib.rs"


# Decode the complete optimized function. Keep the SSA operands for Lean.
OPS = {
    "alloc": r"(%\d+) = alloca \[(\d+) x i8\], align 2",
    "start": r"call void @llvm\.lifetime\.start\.p0\(i64 (\d+), ptr nonnull (%\d+)\) #\d+",
    "init": r"store i16 (\d+), ptr (%\d+), align 2",
    "first": r"store i8 (%\d+|-?\d+), ptr (%\d+), align 2, !tbaa !\d+",
    "call": r"(%\d+) = call i32 @(\w+)\(ptr noundef nonnull (%\d+|@[.\w]+), i64 noundef (\d+)\) #\d+",
    "offset": r"(%\d+) = getelementptr inbounds nuw i8, ptr (%\d+), i64 (\d+)",
    "store": r"store i8 (\d+), ptr (%\d+), align 1, !tbaa !\d+",
    "ult": r"(%\d+) = icmp ult i32 (%\d+), (%?\d+)",
    "stop": r"call void @llvm\.lifetime\.end\.p0\(i64 (\d+), ptr nonnull (%\d+)\) #\d+",
    "ret": r"ret i1 (%\d+)",
}


def decode(body, parameter):
    ops = [f'.param "{parameter}"'] if parameter else []
    for line in body.splitlines():
        for op, pattern in OPS.items():
            if match := re.fullmatch(pattern, line.strip()):
                args = [
                    value
                    if value.isdecimal() and op not in ("ult", "first")
                    else json.dumps(value)
                    for value in match.groups()
                ]
                ops.append(f".{op} {' '.join(args)}")
                break
        else:
            raise AssertionError(f"unsupported incrementSum instruction: {line}")
    return "[\n  " + ",\n  ".join(ops) + "]"


def native(source, archive, symbol):
    clang = run(source, "xcrun", "--find", "clang").strip()
    sdk = run(source, "xcrun", "--sdk", "macosx", "--show-sdk-path").strip()
    version = run(source, clang, "--version").splitlines()[0]
    assert version == "Apple clang version 21.0.0 (clang-2100.4.1.1)", version
    cc = (clang, "-isysroot", sdk, "-O2")

    def compile_ir(unit, *flags):
        ir = run(source, *cc, "-std=c11", "-S", "-emit-llvm", *flags, unit, "-o", "-")
        assert 'target triple = "arm64-apple-macosx' in ir
        return ir

    ir = compile_ir("caller.c")
    (caller,) = re.findall(
        r"// \w+_incrementSum at line \d+\nstatic _Bool (f\d+)\(uint8_t ",
        (source / "caller.c").read_text(),
    )
    (main,) = re.findall(
        r"^define [^\n]+ @main\([^\n]+\n(.*?)^}", ir, re.MULTILINE | re.DOTALL
    )
    assert f"call fastcc zeroext i1 @{caller}()" in main
    (body,) = re.findall(
        rf"^define internal fastcc zeroext i1 @{caller}\(\) unnamed_addr #\d+ {{\n(.*?)\n}}",
        ir,
        re.MULTILINE | re.DOTALL,
    )
    print(version, caller, body, sep="\n")
    specialized = variants(source, cc, archive, ir, body)

    # Taking its address keeps the generated static function callable for any
    # byte. Compile the driver separately so Clang cannot specialize its calls.
    (source / "probe.c").write_text(
        f'#include "caller.c"\n_Bool (*const increment)(uint8_t) = {caller};\n'
    )
    (source / "bytes.c").write_text("""#include <stdint.h>
#include <stdio.h>
extern _Bool (*const increment)(uint8_t);
int main(void) {
    for (unsigned a = 0; a <= UINT8_MAX; ++a)
        putchar('0' + increment(a));
    return 0;
}
""")
    ir = compile_ir("probe.c", "-Dmain=reviewed_main")
    pointer = f"@increment = local_unnamed_addr constant ptr @{caller}, align 8"
    assert pointer in ir.splitlines()
    ((parameter, body),) = re.findall(
        rf"^define internal zeroext i1 @{caller}\(i8 noundef zeroext (%\d+)\) #\d+ {{\n(.*?)\n}}",
        ir,
        re.MULTILINE | re.DOTALL,
    )
    print(caller, parameter, body, sep="\n")
    probe = variants(source, cc, archive, ir, body, parameter)
    (source.parent / "NativeCode").write_text(
        f"{specialized}\n\nnamespace Probe\n{probe}\nend Probe"
    )
    observe(source, cc, archive, symbol, ir, body)


def observe(source, cc, archive, symbol, ir, body):
    alloc, start, *_ = body.splitlines()
    base, size = re.fullmatch(OPS["alloc"], alloc.strip()).groups()
    assert re.fullmatch(OPS["start"], start.strip()).groups() == (size, base)
    assert body.count(f"@{symbol}(") == 2
    hooked = body.replace(f"@{symbol}(", "@observe_call(").replace(
        start, f"{start}\n  call void @observe_slot(ptr {base}, i64 {size})"
    )
    _, second = [line for line in hooked.splitlines() if "@observe_call(" in line]
    copied = hooked.replace(
        second,
        f"""  %copy = alloca [2 x i8], align 2
  %word = load i16, ptr {base}, align 2
  store i16 %word, ptr %copy, align 2
"""
        + second.replace(f"{base},", "%copy,"),
    )
    ir += (
        "\ndeclare void @observe_slot(ptr, i64)\ndeclare i32 @observe_call(ptr, i64)\n"
    )
    tables = []
    for name, instructions in [("generated", hooked), ("copied", copied)]:
        (source / "observe.ll").write_text(ir.replace(body, instructions))
        run(
            source,
            *cc,
            "observe.ll",
            ROOT / "verification/rust/observe.c",
            f"-DBRIDGE_SYMBOL={symbol}",
            archive,
            "-Wl,-dead_strip",
            "-o",
            "observe",
        )
        lines = run(source, "./observe").splitlines()
        assert len(lines) == 256, name
        rows = []
        for line in lines:
            marks = line.split(";")
            for mark in marks:
                assert re.fullmatch(
                    r"(input|slot|enter|leave|done)( [0-9]+| \[[0-9]+,[0-9]+\])+",
                    mark,
                ), mark
            rows.append("[" + ", ".join("." + mark for mark in marks) + "]")
        tables.append(
            f"def {name} : List (List Mark) := [\n  " + ",\n  ".join(rows) + "]"
        )
        print(name, "observed", lines[0], lines[-1])
    (source.parent / "Observations").write_text("\n\n".join(tables))


def variants(source, cc, archive, ir, body, parameter=None):
    assert ir.count(body) == 1
    # The first two bytes of this string sum to 256, above every first answer.
    assert (
        r'@.str.2 = private unnamed_addr constant [6 x i8] c"\FF\01\00\FF\02\00"' in ir
    )
    first, second = [line for line in body.splitlines() if " = call i32 " in line]
    (end,) = [line for line in body.splitlines() if "lifetime.end" in line]
    base, *_ = body.split()
    x, y = first.split()[0], second.split()[0]
    bodies = {
        "generated": body,
        "otherAllocation": body.replace(second, second.replace(f"{base},", "@.str.2,")),
        "shortLoan": body.replace(
            first, first.replace("i64 noundef 2", "i64 noundef 1")
        ),
        "wrongByte": body.replace("store i8 1,", "store i8 2,"),
        "stale": body.replace("store i8 1,", "store i8 0,"),
        "wrongAnswer": body.replace(f"ult i32 {x}, {y}", f"ult i32 {x}, 257"),
        "expired": body.replace(end + "\n", "").replace(second, end + "\n" + second),
    }
    if parameter:
        bodies["constantInput"] = body.replace(f"store i8 {parameter},", "store i8 -1,")
    assert len(set(bodies.values())) == len(bodies)
    driver = ["bytes.c"] if parameter else []
    code = []
    for name, instructions in bodies.items():
        code.append(f"def {name} : List Op := {decode(instructions, parameter)}")
        if name == "expired":
            continue  # Never execute a read after lifetime.end.
        (source / "caller.ll").write_text(ir.replace(body, instructions))
        run(
            source,
            *cc,
            "caller.ll",
            *driver,
            archive,
            "-Wl,-dead_strip",
            "-o",
            "caller",
        )
        result = subprocess.run(
            ["./caller"], cwd=source, capture_output=True, check=False
        )
        assert not result.stderr, result
        if parameter:
            expected = b"0" if name == "stale" else b"1"
            assert result.returncode == 0, (name, result)
            assert result.stdout == expected * 256, (name, result)
            print(name, "returned", int(expected), "for all 256 bytes")
        else:
            assert not result.stdout, result
            assert result.returncode == (8 if name == "stale" else 0), (name, result)
            print(name, "exited", result.returncode)
    return "\n\n".join(code)


def execute(source, symbol, env):
    run(
        source,
        "cargo",
        "build",
        "--frozen",
        "--release",
        "--lib",
        "--target",
        TARGET,
        env=env,
    )
    main = source / "exercise.c"
    main.write_text(f"""#include <stdint.h>
#include <stddef.h>
#include <string.h>
extern uint32_t {symbol}(const uint8_t *, size_t);
int main(void) {{
    static uint8_t bytes[UINT32_MAX / 255 + 2];
    memset(bytes, 255, sizeof bytes);
    uint8_t window[] = {{11, 23, 45, 67, 89}};
    if ({symbol}(window + 1, 3) != 135) return 4;
    window[1] = 24;
    if ({symbol}(window + 1, 3) != 136) return 5;
    if ({symbol}(NULL, 0) != 0) return 1;
    if ({symbol}(bytes + 1, sizeof bytes - 2) != UINT32_MAX) return 2;
    if ({symbol}(bytes + 1, sizeof bytes - 1) != 254) return 3;
    return 0;
}}
""")
    archive = source / "target" / TARGET / "release/libalunan_bridge.a"
    run(source, "cc", main, archive, "-o", "exercise")
    run(source, "./exercise")
    native(source, archive, symbol)


def tools(work):
    charon = Path(os.environ["CHARON_DIR"]).resolve()
    aeneas = Path(os.environ["AENEAS_DIR"]).resolve()
    for repo, rev in [(charon, CHARON_REV), (aeneas, AENEAS_REV)]:
        assert run(repo, "git", "rev-parse", "HEAD").strip() == rev
        assert not run(repo, "git", "status", "--porcelain", "--untracked-files=no")
    assert (aeneas / "charon-pin").read_text().splitlines()[-1] == CHARON_REV
    translator = Path(os.environ["AENEAS_BIN"]).resolve()
    assert AENEAS_REV[:7] in run(work, translator, "-version")
    backend = aeneas / "backends/lean"
    assert (
        backend / "lean-toolchain"
    ).read_text().strip() == "leanprover/lean4:v4.36.0"
    assert "version 4.36.0" in run(work, "lean", "--version")
    path = run(backend, "lake", "env", "printenv", "LEAN_PATH").strip()
    rust = Path(run(work, "rustup", "which", "--toolchain", NIGHTLY, "rustc").strip())
    assert f"commit-hash: {COMPILER}" in run(work, rust, "-vV")
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("CARGO", "RUST", "CHARON", "LEAN"))
    }
    env.update(
        RUSTUP_TOOLCHAIN=NIGHTLY,
        CARGO_HOME=str(work / "cargo"),
        PATH=f"{rust.parent}:{env['PATH']}",
        LEAN_PATH=f".:{path}",
    )
    print(TARGET, NIGHTLY, COMPILER, CHARON_REV, AENEAS_REV)
    print(
        run(
            work,
            rust,
            "--print",
            "cfg",
            "--target",
            TARGET,
            "-Cpanic=abort",
            "-Copt-level=3",
            "--cfg",
            'feature="digest"',
            env=env,
        )
    )
    return charon / "charon/target/release/charon", translator, env


def function_name(decl):
    path = decl["item_meta"]["name"]
    parts = []
    while path:
        node = path["Untagged"]
        elem = node["elem"]
        if "Ident" in elem:
            name, disambiguator = elem["Ident"]
            if disambiguator:
                name += f"#{disambiguator}"
            parts.append(name)
        elif "Impl" in elem:
            parts.append("<impl>")
        else:
            return None
        path = node["parent"]
    return "::".join(reversed(parts))


def objects(value):
    if isinstance(value, dict):
        yield value
        value = value.values()
    elif not isinstance(value, list):
        return
    for child in value:
        yield from objects(child)


class LoanError(Exception):
    pass


def loan_paths(decl, names):
    body = decl["body"]["Structured"]
    locals_ = body["locals"]["locals"]
    block = body["body"]
    # Every mention must be a local destination, a fake read or part of a
    # recognized edge. Count nested projections and unwind blocks too.
    remaining = Counter(node["Local"] for node in objects(block) if "Local" in node)
    uses = defaultdict(list)

    def edge(src, op, dst):
        remaining[src] -= 1
        uses[src].append((op, dst))

    for node in objects(block):
        match node:
            case {"Assign": [{"kind": {"Local": dst}}, rhs]}:
                remaining[dst] -= 1
                match rhs:
                    case {"Use": [{"Copy": [place, _]}, "Yes"]}:
                        match place["kind"]:
                            case {"Local": src}:
                                edge(src, "copy", dst)
                            case {"Projection": [base, "Deref"]}:
                                edge(base["kind"]["Local"], "read", dst)
                    case {
                        "Ref": {
                            "kind": "Shared",
                            "place": place,
                            "ptr_metadata": {"Read": meta},
                        }
                    }:
                        base, projection = place["kind"]["Projection"]
                        if projection == "Deref" and meta["kind"] == {
                            "Projection": [base, "PtrMetadata"]
                        }:
                            src = base["kind"]["Local"]
                            remaining[src] -= 1
                            edge(src, "borrow", dst)
            case {"Borrowck": {"FakeRead": {"kind": {"Local": src}}}}:
                remaining[src] -= 1
            case {"Call": {"call": call, "dest": {"kind": {"Local": dst}}}}:
                remaining[dst] -= 1
                callee = names[call["func"]["Regular"]["kind"]["Fun"]]
                for i, arg in enumerate(call["args"]):
                    match arg:
                        case {"Move": {"kind": {"Local": src}}}:
                            edge(src, (callee, i), dst)

    def paths(local):
        ty = locals_[local]["ty"]["Untagged"]
        if "Scalar" in ty:
            yield (ty["Scalar"]["Integer"]["Unsigned"],)
            return
        outgoing = uses.pop(local, None)
        if remaining[local] or not outgoing:
            raise LoanError(function_name(decl), f"unreviewed use of local {local}")
        for op, dst in outgoing:
            for path in paths(dst):
                yield (op, *path)

    return list(paths(1))


def check_loans(translated, symbol):
    functions = [d["Ok"] for d in translated["fun_decls"] if "Ok" in d]
    names = {f["def_id"]: function_name(f) for f in functions}
    entry = f"alunan_bridge::{symbol}"
    adapter = "alunan_adapter_0::invoke_0"
    checksum = "byte_sum::sum::hash"
    raw = "core::slice::raw::from_raw_parts"
    length = "core::slice::<impl>::len"
    index = "core::slice::index::<impl>::index"
    for name, expected in [
        (entry, [("copy", (raw, 0), "borrow", (adapter, 0), "U32")]),
        (adapter, [("borrow", (checksum, 0), "U32")]),
        (
            checksum,
            [
                ("borrow", (length, 0), "Usize"),
                ("borrow", (index, 1), "read", "U8"),
            ],
        ),
    ]:
        (decl,) = [f for f in functions if names[f["def_id"]] == name]
        actual = loan_paths(decl, names)
        if actual != expected:
            raise LoanError(name, f"unreviewed loan flow {actual}")


def extract(work, charon, translator, source, symbol, env, mutation):
    assert CHARON_REV in run(work, charon, "version")
    assert run(work, charon, "toolchain-version").strip() == NIGHTLY
    llbc = work / "alunan_bridge.llbc"
    env = dict(env, CARGO_TARGET_DIR=str(work / "charon-target"))
    run(
        source,
        charon,
        "cargo",
        "--preset=aeneas",
        "--no-dedup-serialized-ast",
        "--sysroot",
        "default",
        "--start-from",
        f"crate::{symbol}",
        "--include",
        "alunan_adapter_0::invoke_0",
        "--include",
        "byte_sum::sum::hash",
        "--dest-file",
        llbc,
        "--",
        "--frozen",
        "--lib",
        "--release",
        "--target",
        TARGET,
        "-p",
        "alunan_bridge",
        env=env,
    )
    print("LLBC", hashlib.sha256(llbc.read_bytes()).hexdigest())
    translated = json.loads(llbc.read_bytes())["translated"]
    nonconstants = []
    for decl in translated["global_decls"]:
        if "Err" in decl:
            assert decl["Err"]["reason"] == "NotUsed", decl
            continue
        kind = decl["Ok"]["global_kind"]
        if kind not in ("NamedConst", "AnonConst"):
            nonconstants.append(kind)
    if mutation == "retained":
        (saved,) = nonconstants
        assert saved["Static"]["is_mut"], saved
        print("Rejected pointer retained in a static by the generated bridge")
        return
    assert not nonconstants, nonconstants
    check_loans(translated, symbol)
    print("Checked the extracted loan through the bridge, adapter and byte reads")
    run(
        work,
        translator,
        "-backend",
        "lean",
        "-abort-on-error",
        "-split-files",
        "-loops-to-rec",
        "-dest",
        work / "AlunanBridge",
        llbc,
        env=env,
    )


def check(work, symbol, env, mutation):
    proof = ROOT / "verification/rust"
    model = work / "AlunanBridge"
    template = (model / "FunsExternal_Template.lean").read_text()
    externs = re.findall(r"^axiom (\S+)", template, re.MULTILINE)
    if mutation == "logging":
        assert any("putchar" in name for name in externs), externs
        print("Rejected unaccounted external call", externs)
        return
    assert externs == ["core.slice.raw.from_raw_parts"], externs
    # Bind the raw memory operation as a parameter. Do not install the
    # generated axiom or change any translated definition.
    shutil.copy(proof / "FunsExternal.lean", model)
    funs = model / "Funs.lean"
    source = funs.read_text()
    namespace = "namespace alunan_bridge\n"
    assert source.count(namespace) == 1
    funs.write_text(source.replace(namespace, namespace + "variable [RawParts]\n"))
    for name in ["Types", "FunsExternal", "Funs"]:
        file = f"AlunanBridge/{name}"
        run(work, "lean", "-o", file + ".olean", file + ".lean", env=env)
    shutil.copy(proof.parent / "Alunan.lean", work)
    graphs = ["Subject", "WindowGraph", "SwapGraph", "IncrementGraph"]
    for graph in graphs:
        shutil.copy(work.parent / f"{graph}.lean", work)
    for name in ["Alunan", *graphs]:
        run(work, "lean", "-o", name + ".olean", name + ".lean", env=env)
    shutil.copy(proof / "Checksum.lean", work)
    for module in [
        "Bridge",
        "Loan",
        "Window",
        "Reuse",
        "Increment",
        "Native",
        "Observed",
    ]:
        template = (proof / f"{module}.lean.in").read_text()
        template = template.replace("BRIDGE_SYMBOL", symbol)
        if module == "Native":
            template = template.replace(
                "NATIVE_CODE", (work.parent / "NativeCode").read_text()
            )
        if module == "Observed":
            template = template.replace(
                "OBSERVATIONS", (work.parent / "Observations").read_text()
            )
        (work / f"{module}.lean").write_text(template)
    for module, theorems, bad in [
        ("Checksum", ["hash_spec"], "arithmetic"),
        ("Bridge", ["bridge_spec", "supplies_answer"], "length"),
        (
            "Loan",
            ["Loan.from_heap", "Loan.released", "Loan.crosses", "Loan.substituted"],
            None,
        ),
        ("Window", ["Window.call", "Window.from_heap"], None),
        ("Reuse", ["Reuse.stale", "Reuse.swap"], None),
        (
            "Increment",
            [
                "Increment.increases",
                "Increment.wrongCalls",
                "IncrementGraph.replayMachine_agrees",
            ],
            None,
        ),
        (
            "Native",
            [
                "Native.ordered",
                "Native.allBytes",
                "Native.rejected",
                "Native.probeRejected",
            ],
            None,
        ),
        ("Observed", ["Observed.linked"], None),
    ]:
        result = subprocess.run(
            ["lean", "-o", module + ".olean", module + ".lean"],
            cwd=work,
            env=env,
            text=True,
            capture_output=True,
            check=False,
        )
        log = result.stdout + result.stderr
        if mutation == bad:
            assert (
                result.returncode == 1 and f"{module}.lean:" in log and "error" in log
            ), log
            assert "type mismatch" in log.lower() or "Tactic" in log, log
            print(f"{mutation} mutation rejected by {module}")
            return
        assert result.returncode == 0, log
        for theorem in theorems:
            (axioms,) = re.findall(
                rf"'{re.escape(theorem)}' depends on axioms: \[(.*)\]", log
            )
            assert set(axioms.split(", ")) <= {
                "propext",
                "Classical.choice",
                "Quot.sound",
            }
            print(theorem, axioms)
    for graph, wrong, module, diagnostic in [
        ("IncrementGraph", "WrongIncrement", "Increment", "unsolved goals"),
        ("SwapGraph", "WrongSwap", "Reuse", "unsolved goals"),
        ("WindowGraph", "WrongWindow", "Window", "unsolved goals"),
        ("Subject", "Wrong", "Bridge", "rfl"),
    ]:
        shutil.copy(work.parent / f"{wrong}.lean", work / f"{graph}.lean")
        run(work, "lean", "-o", f"{graph}.olean", f"{graph}.lean", env=env)
        try:
            run(work, "lean", f"{module}.lean", env=env)
        except RuntimeError as err:
            assert diagnostic in str(err) and f"{module}.lean:" in str(err), err
        else:
            raise AssertionError(f"{module} accepted {wrong}")
        print(f"{wrong} rejected by {module}")


def main(root):
    charon, translator, env = tools(root)
    source, symbol, implementation = snapshot(root)
    execute(source, symbol, env)
    print(
        "Interior slice before and after overwrite, empty, maximum and wrapping sums passed"
    )
    rejected = {
        "forward": f"alunan_bridge::{symbol}",
        "expose": f"alunan_bridge::{symbol}",
        "redirect": "alunan_adapter_0::invoke_0",
        "address": "byte_sum::sum::hash",
    }
    for name, file, before, after in [
        ("original", None, "", ""),
        (
            "length",
            source / "lib.rs",
            "from_raw_parts(data, len)",
            "from_raw_parts(data, len.wrapping_sub(1))",
        ),
        (
            "retained",
            source / "lib.rs",
            "assert!(len <= isize::MAX as usize);",
            """static mut SAVED: *const u8 = core::ptr::null();
    unsafe { SAVED = data; }
    assert!(len <= isize::MAX as usize);""",
        ),
        (
            "forward",
            source / "lib.rs",
            "assert!(len <= isize::MAX as usize);",
            """fn forward(_: *const u8) {}
    forward(data);
    assert!(len <= isize::MAX as usize);""",
        ),
        (
            "expose",
            source / "lib.rs",
            "assert!(len <= isize::MAX as usize);",
            """let _address = data as usize;
    assert!(len <= isize::MAX as usize);""",
        ),
        (
            "redirect",
            source / "alunan_adapter_0/lib.rs",
            "alu_checksums::r#digest(bytes)",
            """fn hash(bytes: &[u8]) -> u32 { alu_checksums::r#digest(bytes) }
    hash(bytes)""",
        ),
        (
            "address",
            implementation,
            "let mut sum = 0u32;",
            """let _address = bytes.as_ptr();
        let mut sum = 0u32;""",
        ),
        ("arithmetic", implementation, "sum.wrapping_add", "sum.wrapping_sub"),
        (
            "logging",
            implementation,
            "let mut sum = 0u32;",
            """extern "C" { fn putchar(ch: i32) -> i32; }
        unsafe { putchar(65); }
        let mut sum = 0u32;""",
        ),
    ]:
        work = root / name
        work.mkdir()
        if file:
            original = file.read_text()
            assert original.count(before) == 1
            file.write_text(original.replace(before, after))
        try:
            extract(work, charon, translator, source, symbol, env, name)
        except LoanError as err:
            if rejected.get(name) != err.args[0]:
                raise
            print(f"{name} rejected: {err}")
        else:
            assert name not in rejected, f"accepted {name}"
            if name != "retained":
                check(work, symbol, env, name)
        if file:
            file.write_text(original)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
