"""Run from the repo root with Python 3 and the specified Rust nightly."""
import json
from pathlib import Path
from statistics import median, quantiles
import subprocess
from tempfile import TemporaryDirectory

NIGHTLY = "nightly-2026-11-25"
FIND = """
fn find<'buf>(buf: &'buf [u8], pattern: &[u8]) -> Option<&'buf [u8]> {
    if pattern.is_empty() { return None }
    buf.windows(pattern.len()).find(|part| *part == pattern)
}
"""
USE = """
fn main() {
    let mut buf = *b"bark";
    let mut pattern = *b"ark";
    let hit = find(&buf, &pattern).unwrap();
    pattern.fill(0);
    assert_eq!(hit, b"ark");
    buf.fill(0);
}
"""


def compile_source(source, path):
    path.write_text(source)
    return subprocess.run(
        ["rustc", "+" + NIGHTLY, "--edition=2024", "-Zthreads=1",
         "-Ztime-passes", "-Ztime-passes-format=json", "--emit=metadata",
         "--out-dir", str(path.parent), str(path)],
        text=True, capture_output=True,
    )


def examples(path):
    cases = {
        "reuse pattern before last use, buffer after": (FIND + USE, None),
        "overwrite live buffer": (FIND + USE.replace("pattern.fill", "buf.fill"), "E0502"),
        "tie both inputs to result": (FIND.replace("pattern: &", "pattern: &'buf ") + USE, "E0502"),
        "omit ambiguous lifetimes": (FIND.replace("<'buf>", "").replace("'buf ", "") + USE, "E0106"),
    }
    for label, (source, error) in cases.items():
        result = compile_source(source, path)
        if error is None:
            result.check_returncode()
        elif result.returncode == 0 or f"error[{error}]" not in result.stderr:
            raise RuntimeError(result.stderr)
        print(label, error or "accepted")


def benchmark(path):
    body = " { buf.get(..end) }\n"
    signatures = {
        "elided": "pub fn prefixINDEX(buf: &[u8], end: usize) -> Option<&[u8]>",
        "named": "pub fn prefixINDEX<'buf>(buf: &'buf [u8], end: usize) -> Option<&'buf [u8]>",
    }
    sources = {key: "#![crate_type=\"lib\"]\n" + "".join(
        signature.replace("INDEX", str(i)) + body for i in range(1000)
    ) for key, signature in signatures.items()}
    for key in sources:
        compile_source(sources[key], path).check_returncode()
    rows = []
    for pair in range(12):
        for key in (list(sources) if pair % 2 == 0 else list(reversed(sources))):
            result = compile_source(sources[key], path)
            result.check_returncode()
            events = [json.loads(line[6:]) for line in result.stderr.splitlines()
                      if line.startswith("time: ")]
            times = {event["pass"]: event["time"] * 1000 for event in events}
            rows.append((key, times))
    for phase in ("total", "MIR_checking"):
        for key in sources:
            values = [times[phase] for name, times in rows if name == key]
            low, _, high = quantiles(values, method="inclusive")
            print(f"{phase} {key}: median {median(values):.2f} ms, quartiles {low:.2f}, {high:.2f}")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        path = Path(directory) / "probe.rs"
        examples(path)
        benchmark(path)
