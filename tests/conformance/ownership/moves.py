import json
import os
import shutil
from pathlib import Path

LABEL = """// café
use core::bytes::{copyBytes, equal};

struct Label { text: Bytes }

fn main() -> Int {
    let mut buf = [b'a'; 2];
    let label = Label { text: &buf[0..1] };
    let saved = move label;
    copyBytes(b"b", &mut buf[1..2]);
    if !equal(saved.text, b"a") { return 1; }
    copyBytes(b"c", &mut buf[0..1]);
    if equal(&buf[0..2], b"cb") { 0 } else { 2 }
}
"""

BRANCH = """// café
struct Item { value: usize }
fn take(item: Item) -> Unit {}
fn read(item: Item, give: Bool) -> usize {
    if give { take(move item); return 0; }
    item.value
}
"""

CONFLICT = ("exclusive access would invalidate borrowed bytes, "
            "cannot prove the byte ranges are disjoint")


def moves(alunan, invoke):
    def check(source, *labels, package=False, status=None):
        path = Path("src/main.alu").resolve() if package else Path("case.alu")
        target = "--locked" if package else path
        data = source.encode()
        path.write_bytes(data)

        def location(expression, message, after=""):
            token = expression.encode()
            prefix = after.encode()
            start = data.index(token, data.index(prefix) + len(prefix))
            return {"path": str(path), "start": start, "end": start + len(token), "message": message}

        expected = []
        if labels:
            primary, *related = [location(*label) for label in labels]
            expected.append(dict(primary, related=related))
        report = json.loads(invoke(alunan, "check", "--json", target, status=1 if labels else 0))
        if report != {"version": 1, "diagnostics": expected}:
            raise AssertionError((source, expected, report))

        if status is not None:
            interpreted = invoke(alunan, "run", target, status=status)
            invoke(alunan, "build", target, "-o", "program")
            native = invoke("./program", status=status)
            if interpreted or native:
                raise AssertionError((source, status, interpreted, native))

    check(LABEL, status=0)
    check(LABEL.replace('copyBytes(b"c"', 'copyBytes(b"x"'), status=2)
    check(LABEL.replace("move label", "label"),
          ("label", "use move to transfer a struct or copy to duplicate a Copy value", "let saved"))
    check(LABEL.replace("move label", "copy label"),
          ("copy label", "Label does not implement Copy"),
          ("struct Label { text: Bytes }", "move-only struct declared here"))
    check(LABEL.replace("saved.text", "label.text"),
          ("label.text", "use of a moved struct"), ("move label", "first moved here"))
    check(LABEL.replace("&mut buf[1..2]", "&mut buf[0..2]"),
          ("&mut buf[0..2]", CONFLICT), ("saved.text", "this use still needs the bytes"),
          ("&buf[0..1]", "borrow starts here"), ("buf", "owner declared here", "let mut "))

    copied = LABEL.replace("struct Label", "struct Label implements Copy")
    copied = copied.replace("move label", "copy label")
    write = 'copyBytes(b"c", &mut buf[0..1]);'
    read = 'if !equal(label.text, b"a") { return 3; }'
    check(copied.replace(write, f"{read}\n    {write}"), status=0)
    check(copied.replace(write, f"{write}\n    {read}"),
          ("&mut buf[0..1]", CONFLICT), ("label.text", "this use still needs the bytes"),
          ("&buf[0..1]", "borrow starts here"), ("buf", "owner declared here", "let mut "))

    check(BRANCH)
    check(BRANCH.replace(" return 0;", ""),
          ("item.value", "use of a moved struct"), ("move item", "first moved here"))

    tests = Path(__file__).resolve().parents[2]
    moved = (tests / "programs/deferred-owner-moved.alu").read_text()
    unit = moved.replace("-> Message<A> needs", "-> Unit needs")
    check(unit.replace("\n    move message", "\n    ()"))
    release = "release(move message, alloc)"
    check(moved, ("move message", "owner already reserved by defer", release),
          (release, "scheduled release"))

    leak = (tests / "programs/errdefer-leak.alu").read_text()
    check(leak.replace("errdefer", "defer"))
    check(leak, ("Ok(())", "owner may leave scope without Buffer.free"),
          ("Buffer.empty()", "owner created here"))

    examples = tests.parent / "examples"
    growth = "store-index/tests/growth"
    for package in ("store-index", "store-log", "ordered-bytes", growth):
        shutil.copytree(examples / package / "src", Path(package) / "src")
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(examples / package / name, Path(package) / name)
    work = Path.cwd()
    os.chdir(growth)
    try:
        caller = Path("src/main.alu").read_text()
        check(caller, package=True, status=0)
        check(caller.replace("move entries", "entries"),
              ("entries", "free requires an explicit move", "Sequence.free("), package=True)
        check(caller.replace("defer Sequence.free", "Sequence.free"),
              ("entries.items()", "use of a released buffer or moved buffer"),
              ("Ok(entries)", "ownership acquired here"), package=True)
        last = "exercise(data, alloc)"
        check(caller.replace(last, f"log[0] = 0u8;\n    {last}"),
              ("log[0]", CONFLICT), (last, "this use still needs the bytes"),
              ("&log[0..n]", "borrow starts here"), ("log", "owner declared here", "fn main"),
              ("n > log.len()", "guard is false"),
              package=True)
        check(caller.replace(last, f"let result = {last};\n    log[0] = 0u8;\n    result"),
              package=True)
    finally:
        os.chdir(work)
    print("ownership diagnostics matched. Both engines passed the move, copy and store growth cases.")
