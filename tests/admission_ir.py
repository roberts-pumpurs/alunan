"""Extract admission operations from the optimized, uninstrumented server."""

import platform
import re
import subprocess


def native_compiler():
    # Match the native backends in src/adr_0040_compiler_distribution.rs.
    if platform.system() == "Darwin":
        clang = subprocess.check_output(["xcrun", "--find", "clang"], text=True).strip()
        sdk = subprocess.check_output(
            ["xcrun", "--sdk", "macosx", "--show-sdk-path"], text=True
        ).strip()
        return [clang, "-isysroot", sdk, "-std=c11", "-O2"]
    return [
        "zig",
        "cc",
        "-target",
        f"{platform.machine()}-linux-gnu.2.28",
        "-D_GNU_SOURCE",
        "-pthread",
        "-std=c11",
        "-O2",
        "-g0",
        "-fno-sanitize=undefined",
    ]


def compile_ir(work, compiler, source):
    unit, output = work / "unit.c", work / "unit.ll"
    unit.write_text(source)
    subprocess.run([*compiler, unit, "-S", "-emit-llvm", "-o", output], check=True)
    return output.read_text()


def atomics(ir):
    # Drop metadata, predecessor comments and Darwin's assembler name prefix.
    ir = re.sub(r'@"\\01_(\w+)"', r"@\1", ir)
    lines = [re.split(r", !|;", line)[0].strip() for line in ir.splitlines() if line]
    uses = [i for i, line in enumerate(lines) if "@admission_slots" in line]
    if len(uses) != 7:
        raise ValueError(
            f"expected global and six admission sites, got {[lines[i] for i in uses]}"
        )
    global_, store, poll, load, cas, rollback, retire = uses

    def match(i, pattern):
        result = re.fullmatch(pattern, lines[i])
        if not result:
            raise ValueError(f"expected {pattern}, got {lines[i]}")
        return result.groups()

    match(global_, r"@admission_slots = internal global i64 0, align 8")
    slots, init = match(
        store, r"store atomic i64 (%\d+), ptr @admission_slots (\w+), align 8"
    )
    (listen,) = [i for i in range(store) if "call i32 @listen(" in lines[i]]
    match(listen - 1, rf"{slots} = phi i64 .*")
    (status,) = match(listen, r"(%\d+) = call i32 @listen\(.*")
    (ok,) = match(listen + 1, rf"(%\d+) = icmp eq i32 {status}, 0")
    (ready,) = match(listen + 2, rf"br i1 {ok}, label %(\d+), label %\d+")
    match(store - 2, rf"{ready}:")

    read = r"(%\d+) = load atomic i64, ptr @admission_slots (\w+), align 8"
    capacity, gate = match(poll, read)
    match(poll + 1, rf"%\d+ = icmp eq i64 {capacity}, 0")
    assert any("call i32 @poll(" in line for line in lines[poll:load])

    # Follow the initial load and the failed CAS result through the same phi.
    initial, observe = match(load, read)
    (entry,) = match(load - 1, r"(\d+):")
    (loop,) = match(load + 1, r"br label %(\d+)")
    match(load + 2, rf"{loop}:")
    result, expected, desired, success, failure = match(
        cas,
        r"(%\d+) = cmpxchg weak ptr @admission_slots, i64 (%\d+), i64 (%\d+) (\w+) (\w+), align 8",
    )
    (body,) = match(cas - 2, r"(\d+):")
    (delta,) = match(cas - 1, rf"{desired} = add (?:nsw )?i64 {expected}, (-?\d+)")
    extract = r"(%\d+) = extractvalue \{ i64, i1 \} " + result
    (won,) = match(cas + 1, extract + ", 1")
    (old,) = match(cas + 2, extract + ", 0")
    match(
        load + 3,
        rf"{expected} = phi i64 \[ {initial}, %{entry} \], \[ {old}, %{body} \]",
    )
    (positive,) = match(load + 4, rf"(%\d+) = icmp sgt i64 {expected}, 0")
    match(load + 5, rf"br i1 {positive}, label %{body}, label %\d+")
    (admit,) = match(cas + 3, rf"br i1 {won}, label %(\d+), label %{loop}")
    match(cas + 4, rf"{admit}:")
    match(cas + 6, r"%\d+ = call i32 @accept\(.*")

    add = r"%\d+ = atomicrmw add ptr @admission_slots, i64 (-?\d+) (\w+), align 8"
    undo, on_error = match(rollback, add)
    (failed,) = match(rollback - 3, r"(%\d+) = icmp slt i32 %\d+, 0")
    (release,) = match(rollback - 2, rf"br i1 {failed}, label %(\d+), label %\d+")
    match(rollback - 1, rf"{release}:")
    give_back, on_done = match(retire, add)
    block = max(i for i in range(rollback, retire) if lines[i].endswith(":"))
    assert any("call i32 @munmap(" in line for line in lines[block:retire])
    match(retire - 1, r"store ptr null, ptr %\d+, align \d+")

    return (
        f"⟨.{init}, .{gate}, .{observe}, .{success}, .{failure}, {delta}, "
        f"(.{on_error}, {undo}), (.{on_done}, {give_back})⟩"
    )
