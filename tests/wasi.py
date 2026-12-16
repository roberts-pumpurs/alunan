"""Run from the repo root with zig, wasm-tools, wasmtime and node on PATH."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile

alu = Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/alunan").resolve()
sources = {
    "core": "fn main() -> Unit {}",
    "bits": Path("tests/programs/unsigned-bits.alu").read_text(),
    "signed": Path("tests/programs/signed-record.alu").read_text(),
    "signed-int": Path("tests/library/signed-int.alu").read_text(),
    "io": Path("tests/library/wasi-io.alu").read_text(),
    "clock": Path("tests/library/clock-boundaries.alu").read_text(),
    "widths": """fn main() -> Int {
    let n = match checkedAdd(0xFFFFFFFFu64, 1u64) { Ok(x) => x, Err(_) => {return 1;}, };
    if n != 0x100000000u64 { return 2; }
    match checkedAdd(0xFFFFFFFFFFFFFFFFu64, 1u64) { Ok(_) => {return 3;}, Err(_) => {}, };
    match checkedAdd(0xFFFFFFFF, 1) { Ok(_) => 4, Err(_) => 0, }
}""",
    "codecs": Path("tests/library/codecs.alu").read_text(),
    "early": """use std::io::Stdin;
fn main() -> Int needs Stdin {
    let mut buffer = [0u8; 1];
    match Stdin.read(&mut buffer) { Ok(n) => {if n == 1 {return 0;} 1}, Err(_) => 2, }
}""",
    "line": """use std::io::*;
fn main() -> Unit needs Stdout { discard Stdout.line(b"hi"); }""",
    "library-line": """use std::io::{line, Stdout};
fn main() -> Int needs Stdout, Stall {
    match line(b"hi") { Ok(_) => {}, Err(_) => {return 1;}, };
    match line(b"") { Ok(_) => 0, Err(_) => 2, }
}""",
    "streams": Path("tests/library/streams.alu").read_text(),
}
statuses = {f"status-{n}": n for n in (-1, 0, 1, 2, 255, 256)}
sources.update({name: f"fn main() -> Int {{ {n} }}" for name, n in statuses.items()})


def run(*cmd, data=b""):
    return subprocess.run(cmd, input=data, capture_output=True, timeout=30, check=True).stdout


def verify(tmp, profile, version):
    target = f"wasm32-wasi{profile}"
    io = {"io/error", "io/streams"} if profile == "p2" else {"cli/types"}
    clocks = {"clocks/monotonic-clock", "clocks/wall-clock" if profile == "p2" else "clocks/system-clock"}
    uses = {
        "core": set(),
        "bits": set(),
        "signed": set(),
        "signed-int": set(),
        "clock": clocks,
        "io": io | {"cli/stdin", "cli/stdout"},
        "widths": set(),
        "codecs": set(),
        "early": io | {"cli/stdin"},
        "line": io | {"cli/stdout"},
        "library-line": io | {"cli/stdout"},
        "streams": io | clocks | {"cli/stdin", "cli/stdout", "random/random"},
    }
    uses.update({name: set() for name in statuses})
    for name, source in sources.items():
        src = tmp / f"{name}.alu"
        src.write_text(source)
        component = tmp / name
        run(alu, "build", "--target", target, src, "-o", component)
        wit = run("wasm-tools", "component", "wit", component).decode()
        assert f"export wasi:cli/run@{version};" in wit
        imports = set(re.findall(r"^\s*import ([^;]+);", wit, re.MULTILINE))
        assert imports == {f"wasi:{item}@{version}" for item in uses[name]}, wit
        cmd = [alu, "run", "--target", target, src]
        if name in statuses:
            result = subprocess.run(cmd, capture_output=True, timeout=30)
            assert result.returncode == (0 if statuses[name] == 0 else 1), result
            assert not result.stdout and not result.stderr, result
        elif name in {"clock", "io"}:
            # Supply controlled failures through the compiled adapter.
            modules = tmp / f"{profile}-{name}"
            modules.mkdir()
            run("wasm-tools", "component", "unbundle", "--threshold", "0",
                "--module-dir", modules, component, "-o", tmp / "unbundled")
            script = "wasi-clocks.mjs" if name == "clock" else "wasi-io.mjs"
            run("node", Path("tests") / script, version, *modules.glob("*.wasm"))
        elif name == "early":
            assert run(*cmd, data=b"skip" * 8192) == b""
        elif name == "line":
            assert run(*cmd) == b"hi\n"
        elif name == "library-line":
            assert run(*cmd) == b"hi\n\n"
        elif name == "streams":
            for data in [b"", b"\x00", bytes(range(256)) * 4096 + b"\xff"]:
                assert run(*cmd, data=data) == data
        else:
            assert run(*cmd) == b""
    print(target, "imports, core codecs, early exit, binary streams, transfer failures, clocks and entropy passed")


with tempfile.TemporaryDirectory() as work:
    verify(Path(work), "p2", "0.2.12")
    verify(Path(work), "p3", "0.3.3")
