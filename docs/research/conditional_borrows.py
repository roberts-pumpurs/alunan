"""Compile Rust counterparts of the grep borrow and a repeated condition."""

import re
import subprocess
from tempfile import TemporaryDirectory

NIGHTLY = "nightly-2026-11-25"
PILOT = """
fn scan(mut chunk: [u8; 8192], mut pending: Vec<u8>, end: usize,
        report: fn(&[u8]) -> Result<(), ()>) -> Result<(), ()> {
    let part = &chunk[..end];
    let line = if pending.is_empty() {
        part
    } else {
        pending.try_reserve(part.len()).map_err(|_| ())?;
        pending.extend_from_slice(part);
        pending.as_slice()
    };
    report(line)?;
    pending.clear();
    chunk.fill(0);
    Ok(())
}
"""
RETEST = """
fn print(left: Vec<u8>, mut right: Vec<u8>, take_left: bool, report: fn(&[u8])) {
    let line = if take_left { &left[..] } else { &right[..] };
    if take_left { right.clear(); }
    report(line);
}
"""
LOOKUP = """
fn lookup(map: &mut std::collections::HashMap<u32, String>) -> &String {
    if let Some(value) = map.get(&0) {
        return value;
    }
    map.insert(0, String::new());
    &map[&0]
}
"""


def cases():
    yield "reuse both after report", PILOT, "ok"
    yield (
        "match instead of if",
        PILOT.replace(
            "if pending.is_empty() {\n        part\n    } else {",
            "match pending.is_empty() { true => part, false => {",
        ).replace("pending.as_slice()", "pending.as_slice() }"),
        "ok",
    )
    for op in ["pending.clear()", "chunk.fill(0)"]:
        yield (
            f"{op} before report",
            PILOT.replace("report(line)?", f"{op}; report(line)?"),
            "E0502",
        )
    yield (
        "derived view used after clear",
        PILOT.replace("report(line)?;", "let saved = &line[..];").replace(
            "pending.clear();", "pending.clear(); report(saved)?;"
        ),
        "E0502",
    )
    yield (
        "branch-local owner",
        PILOT.replace(
            "pending.as_slice()", "let local = pending.clone(); local.as_slice()"
        ),
        "E0597",
    )
    yield (
        "early return in second arm",
        PILOT.replace(
            "pending.as_slice()", "return report(pending.as_slice())"
        ).replace("report(line)?;", "pending.clear(); report(line)?;"),
        "ok",
    )
    yield "repeat the same condition", RETEST, "E0502"
    yield (
        "clear in first arm",
        RETEST.replace("if take_left { right.clear(); }", "").replace(
            "{ &left[..] }", "{ right.clear(); &left[..] }"
        ),
        "ok",
    )


def compile_case(source, flags, directory):
    result = subprocess.run(
        [
            "rustc",
            *flags,
            "--edition=2024",
            "--emit=metadata",
            "--crate-type=lib",
            "--out-dir",
            directory,
            "-",
        ],
        check=False,
        input=source,
        capture_output=True,
        text=True,
    )
    if result.returncode == 0:
        return "ok"
    errors = re.findall(r"^error\[(E[0-9]+)\]", result.stderr, re.MULTILINE)
    if len(errors) != 1:
        raise RuntimeError(result.stderr)
    return errors[0]


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        for toolchain, mode, lookup in [
            ("stable", None, None),
            (NIGHTLY, "off", "E0502"),
            (NIGHTLY, "legacy", "ok"),
            (NIGHTLY, "next", "ok"),
        ]:
            flags = [f"+{toolchain}"]
            subprocess.run(["rustc", *flags, "--version"], check=True)
            if mode:
                flags.append(f"-Zpolonius={mode}")
            print(*flags)
            # The stable toolchain moves. Only pin the lookup result on nightly.
            for label, source, expected in [
                *cases(),
                ("return on hit, insert on miss", LOOKUP, lookup),
            ]:
                actual = compile_case(source, flags, directory)
                print(label, actual)
                if expected is not None and actual != expected:
                    raise AssertionError(f"{label}: expected {expected}, got {actual}")
