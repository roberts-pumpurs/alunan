"""Run from the root after cargo build --locked on arm64 macOS."""

import re
import subprocess as sp
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
COMPILER = ROOT / "target/debug/alunan"
SDK = sp.check_output(["xcrun", "--show-sdk-path"], text=True).strip()
TARGET = "aarch64-apple-darwin"
GROW = """use alloc::{Allocator, Buffer, OutOfMemory, appendGrowing};
pub fn grow<A>(scratch: &mut Allocator<A>) -> Result<Unit, OutOfMemory>
    needs Alloc<A>, Free<A> {
    let mut buffer: Buffer<A> = Buffer.empty();
    defer Buffer.free(move buffer, scratch);
    appendGrowing(&mut buffer, b"abc", scratch)?;
    appendGrowing(&mut buffer, b"de", scratch)?;
    Ok(())
}
"""
ARENA = """use alloc::Arena;
use lib::grow;
fn main() -> Int needs Alloc, Free {
    let mut pool = Arena.fixed(9);
    with allocator(pool) as scratch<S> {
        match grow(scratch) { Ok(_) => 0, Err(_) => 1, }
    }
}
"""
MATCH = """fn main() -> Int { if contains(b"abc", b'b') {return 0;} 1 }"""
CONTAINS = """pub fn contains(bytes: Bytes, value: u8) -> Bool {
    core::bytes::find(bytes, value) < bytes.len()
}
"""
SOURCES = {
    "empty": "fn main() -> Unit {}",
    "unused": "use std::io::Stdout; fn main() -> Unit {}",
    "spare": "use std::io::Stdout; fn main() -> Unit needs Stdout {}",
    "pure": CONTAINS + MATCH,
    "matcher": "use lib::contains;\n" + MATCH,
    "arena": ARENA,
    "line": """use std::io::{line, Stdout};
fn main() -> Int needs Stdout, Stall {
    match line(b"hi") { Ok(_) => 0, Err(_) => 1, }
}""",
    "grep": (ROOT / "examples/grep.alu").read_text(),
}


def output(*args, cwd=None):
    return sp.check_output(args, cwd=cwd, text=True)


def link(code, level, exe):
    sp.run(
        [
            "xcrun",
            "clang",
            "-isysroot",
            SDK,
            "-std=c11",
            level,
            "-g0",
            "-x",
            "c",
            "-",
            "-o",
            exe,
        ],
        input=code,
        text=True,
        check=True,
    )


def count_requests(directory, status, releases):
    code = output(COMPILER, "dump-c", "--target", TARGET, "--bin", "app", cwd=directory)
    # Keep counters out of the images we measure.
    code = "static int requests, releases;\n#define main entry\n" + code
    code = code.replace(
        "Arena *pool = context;",
        """
        if (size != (requests == 0 ? 3 : 6)) __builtin_trap();
        requests++;
        Arena *pool = context;
    """,
    ).replace(
        "arena_release(void *context, uint8_t *block) {}",
        "arena_release(void *context, uint8_t *block) { releases++; }",
    )
    code += f"""
#undef main
int main(int argc, char **argv) {{
    int status = entry(argc, argv);
    return status != {status} || requests != 2 || releases != {releases};
}}
"""
    exe = directory / "counts"
    link(code, "-O0", exe)
    sp.run([exe], check=True)
    print("arena requests [3, 6], releases", releases, "status", status)


def missing_free(directory, path, diagnostic):
    valid = path.read_text()
    path.write_text(valid.replace(", Free<A>", "").replace(", Free", ""))
    run = sp.run(
        [COMPILER, "check", "--bin", "app"],
        cwd=directory,
        capture_output=True,
        check=False,
        text=True,
    )
    assert run.returncode and diagnostic in run.stderr and path.name in run.stderr, (
        run.stderr
    )
    print(run.stderr.strip())
    path.write_text(valid)


def inspect(directory, name, args):
    code = output(COMPILER, "dump-c", "--target", TARGET, *args, cwd=directory)
    plan = output(
        COMPILER, "explain", "--host", "--target", TARGET, *args, cwd=directory
    )
    print(name, "reachable", re.findall(r"^reachable (.+?) at ", plan, re.MULTILINE))
    print(name, "requests", re.findall(r"^request (.+?) at ", plan, re.MULTILINE))
    if name in {"empty", "unused", "spare", "pure", "matcher"}:
        assert "grow" not in plan and "request " not in plan
    if name in {"pure", "matcher"}:
        assert "main -> contains -> find" in plan
    if name == "line":
        assert "Stdout.write" in plan and "writeAll" in plan
    for level in ["-O0", "-O2"]:
        exe = directory / (name + level)
        link(code, level, exe)
        sections = output("xcrun", "size", "-m", exe)
        sizes = dict(re.findall(r"Section (\S+): (\d+)", sections))
        imports = set(output("xcrun", "nm", "-uj", exe).split())
        local = set(output("xcrun", "nm", "-j", exe).split()) - imports
        allowed = {
            "___chkstk_darwin",
            "___stack_chk_fail",
            "___stack_chk_guard",
            "___memcpy_chk",
            "_memcpy",
            "_bzero",
            "_memset",
            "_memcmp",
        }
        if name in {"line", "grep"}:
            allowed.update({"___error", "_write", "_signal"})
            assert "_write" in imports
        if name == "grep":
            allowed.update({"_read", "_malloc", "_free", "_strlen"})
            assert {"_read", "_malloc", "_free"} <= imports
        assert imports <= allowed, (name, imports - allowed)
        if name not in {"line", "grep"}:
            assert not (
                {"_Stdout_write", "_system_allocate", "_system_release"} & local
            )
        if name in {"empty", "unused", "spare"}:
            assert not ({"_prepare_host", "_finish_host"} & local)
            assert not imports
        if name in {"pure", "matcher"}:
            assert not ({"_append", "_release", "_arena_allocate"} & local)
        print(name, level, sizes, "imports", sorted(imports), "defined", sorted(local))
        command = [exe, "ark"] if name == "grep" else [exe]
        run = sp.run(command, input=b"tree\nbark\n", capture_output=True, check=True)
        assert not run.stderr
        assert run.stdout == {"line": b"hi\n", "grep": b"bark\n"}.get(name, b"")


with tempfile.TemporaryDirectory() as work:
    directory = Path(work)
    (directory / "alunan.toml").write_text(
        "[package]\nname='app'\nversion='1.0.0'\n[dependencies]\nlib={path='lib'}\n"
    )
    (directory / "lib/src").mkdir(parents=True)
    (directory / "lib/alunan.toml").write_text(
        "[package]\nname='lib'\nversion='1.0.0'\n"
    )
    library = directory / "lib/src/lib.alu"
    library.write_text(GROW + CONTAINS)
    (directory / "src").mkdir()
    for name, body in SOURCES.items():
        package = name in {"matcher", "arena"}
        path = directory / ("src/main.alu" if package else name + ".alu")
        path.write_text(body)
        inspect(directory, name, ["--bin", "app"] if package else [path])
        if name == "matcher":
            missing_free(directory, library, "Buffer.free requires Free<A>")
        if name == "arena":
            missing_free(directory, path, "grow requires Free")
            count_requests(directory, status=0, releases=2)
            path.write_text(ARENA.replace("fixed(9)", "fixed(8)"))
            count_requests(directory, status=1, releases=1)
