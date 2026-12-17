import json
import subprocess
from pathlib import Path

LIBRARY = Path(__file__).resolve().parents[2] / "library"

HANDLER = """use core::bytes::copyBytes;
use std::thread::{Threads, parallel};

effect Duplicate { fn copyFirst() -> Unit; }

handler Local(state: &mut [u8]) implements Duplicate {
    fn copyFirst() -> Unit {
        if state.len() >= 2 { copyBytes(&state[0..1], &mut state[1..2]); }
    }
}

fn update() -> Int needs Duplicate { Duplicate.copyFirst(); 0 }
"""

LOCAL = HANDLER + """
fn worker(index: usize, total: usize) -> Int {
    let mut state = [1u8; 2];
    handle update() with Local(&mut state)
}

fn main() -> Int needs Threads { parallel(worker) }
"""

INHERITED = HANDLER + """
fn worker(index: usize, total: usize) -> Int needs Duplicate { update() }

fn main() -> Int needs Threads {
    let mut state = [1u8; 2];
    handle parallel(worker) with Local(&mut state)
}
"""


def checker(alunan):
    def check(source, *labels):
        path = Path("checker.alu")
        data = ("// café\n" + source).encode()
        path.write_bytes(data)

        def location(expression, message, after=""):
            token = expression.encode()
            start = data.index(token, data.index(after.encode()) + len(after.encode()))
            return {"path": str(path), "start": start, "end": start + len(token), "message": message}

        expected = []
        if labels:
            primary, *related = [location(*label) for label in labels]
            expected.append(dict(primary, related=related))
        result = subprocess.run([alunan, "check", "--json", path], input=b"",
                                capture_output=True, timeout=120, check=False)
        if result.returncode != (1 if labels else 0) or result.stderr:
            raise AssertionError((source, result))
        report = json.loads(result.stdout)
        if report != {"version": 1, "diagnostics": expected}:
            raise AssertionError((source, expected, report))

    check(LOCAL)
    check(LOCAL.replace("&mut state[1..2]", "&mut state[0..1]"),
          ("&mut state[0..1]", "exclusive access would invalidate borrowed bytes, cannot prove the byte ranges are disjoint"),
          ("copyBytes(&state[0..1], &mut state[0..1])", "this use still needs the bytes"),
          ("&state[0..1]", "borrow starts here"),
          ("state", "owner declared here"),
          ("state.len() >= 2", "guard is true"))
    check(INHERITED, ("parallel(worker)",
                      "worker cannot share a borrowed handler, allocator, or unverified provider"))

    cut = (LIBRARY / "cut-sequence.alu").read_text()
    call = "cutOnWorkers(&mut data, cuts.items(), mark)"
    check(cut)
    check(cut.replace("if data.len() == 0 { return 1; }", ""),
          ("data[0]", "cannot prove the byte index is below the slice length"))
    before, after = cut.split(f"{call};")
    check(f"{before}{call};\n        if status != 0 {{ data.clear(); }}{after}")
    check(cut.replace("equal(data.bytes(),", "equal(bytes,"),
          (call, "exclusive access would invalidate borrowed bytes"),
          ('equal(bytes, b"A|B")', "this use still needs the bytes"),
          ("data.bytes()", "borrow starts here"),
          ("data", "owner declared here", "fn main"))

    bound = cut.replace("fn mark(index:", "fn mark(first: u8, index:").replace("b'A'", "first")
    capture = "cutOnWorkers(&mut data, cuts.items(), bind(mark, b'A'))"
    check(bound.replace(call, capture),
          (capture, "workers and concurrent connections require an unbound callback"))

    consume = (LIBRARY / "consume-worker.alu").read_text()
    check(consume)
    transfer = "consumeOnWorker(move buffer, alloc, worker)"
    reuse = f"let status = {transfer};\n    discard Stdout.write(buffer.bytes());\n    status"
    check(consume.replace(transfer, reuse),
          ("buffer.bytes()", "use of a released buffer or moved buffer"),
          ("Buffer.empty()", "ownership acquired here"))
