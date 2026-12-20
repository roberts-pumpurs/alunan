"""Run ALUNAN=/path/to/alunan python3 -B scripts/mlir/scalar/test_lower.py."""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from lower import lower

MLIR = Path(__file__).resolve().parents[1]
TASKS = MLIR.parents[1] / "examples/tasks/src/lib.alu"
CHOOSE = """fn choose(x: Int) -> Int { let n: Int = if x < 5 { 3 } else { 6 }; n }
fn main() -> Int { choose(7) }
"""
MIXED = """fn main() -> Int { pick(-1, 18446744073709551615) }
fn pick(x: Int, y: usize) -> Int {
    let test: Bool = if x < 5 { y > 255 } else { false };
    if test { x } else { 6 }
}
"""
COUNT_BRANCH = """fn main(args: &[Bytes]) -> Int {
    if args.len() <= 255 { toInt(args.len()) } else { 41 }
}
"""
GLOB_GUARD = MLIR / "scalar/fixtures/argument-bytes.alu"
BORROWED_SLICES = MLIR / "scalar/fixtures/borrowed-slices.alu"
SECOND_BYTE = """fn main(args: &[Bytes]) -> Int {
    if args.len() < 3 { return 11; }
    let value = args[2];
    if value.len() < 2 { return 12; }
    if value[1] < b'Z' { 15 } else { 14 }
}
"""
SCAN = """fn locate(word: Bytes) -> usize {
    let mut pos = 0;
    while pos < word.len() {
        if word[pos] == b':' { return pos; }
        pos += 1;
    }
    word.len()
}

fn main(args: &[Bytes]) -> Int {
    if args.len() < 2 { return 11; }
    let at = locate(args[1]);
    if at <= 255 { toInt(at) } else { 41 }
}
"""


def checked(source, *options):
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "program.alu"
        path.write_text(source)
        return subprocess.check_output([os.environ["ALUNAN"], "dump-ir", *options, path], text=True)


class Scalar(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tasks = TASKS.read_text()
        start = tasks.index("pub fn exitStatus(")
        status = tasks[start:tasks.index("\n}", start) + 2]
        cls.status = checked(status + "\nfn main() -> Int { exitStatus(256) }\n")
        cls.boundary = checked(status + "\nfn main() -> Int { exitStatus(255) }\n")
        cls.count = checked(status + "\nfn main(argv: &[Bytes]) -> Int { exitStatus(argv.len()) }\n")
        comparison = """
fn main(inputs: &[Bytes]) -> Int {
    if exitStatus(inputs.len()) == 2 { 2 } else { 41 }
}
"""
        cls.compare = checked(status + comparison)
        cls.choose = checked(CHOOSE)
        cls.glob = checked(GLOB_GUARD.read_text())
        cls.scan = checked(SCAN)
        cls.slices = checked(BORROWED_SLICES.read_text())

    def test_programs(self):
        field = SCAN.replace("let at = locate(args[1]);", """let word = args[1];
    if word.len() < 6 { return 12; }
    let at = locate(&word[2..6]);""")
        for dump, cases in [
            (self.status, {0: 2}),
            (self.choose, {0: 6}),
            (checked(MIXED), {0: 2}),
            (self.boundary, {0: 255}),
            (checked("fn main() -> Int { 256 }"), {0: 2}),
            (self.count, {0: 1, 1: 2, 2: 3, 254: 255, 255: 2, 256: 2}),
            (self.compare, {0: 41, 1: 2, 254: 41, 255: 2, 256: 2}),
            (checked(COUNT_BRANCH), {0: 1, 254: 255, 255: 41}),
            (self.glob, {
                (): 11, ("",): 12, ("!abc",): 13, ("x!",): 14, ("~",): 14,
                (b"\x7f",): 15, (b"\x80",): 15, (b"\xff",): 15,
            }),
            (self.scan, {
                (): 11, ("",): 0, (":foo",): 0, ("x:y:z",): 1, ("abc:",): 3,
                ("abc", ":"): 3, (b"\xff\x80:",): 2, ("x" * 255 + ":",): 255,
                ("x" * 256 + ":",): 41, ("x" * 256,): 41,
            }),
            (checked(field), {("x:abc",): 12, ("x:ab:c",): 2, ("x:abcdxx:",): 4}),
            (checked(field.replace("[2..6]", "[2..2]")), {("x:ab:c",): 0}),
            # Both paths that continue the loop must prove the increment safe.
            (checked(SCAN.replace("return pos;", "if pos > 0 { return pos; }")), {
                (":abc",): 4, (":ab:",): 3,
            }),
            (checked(SECOND_BYTE), {
                ("ab",): 11, ("ab", "a"): 12, ("ab", "aA"): 15, ("ab", "AZ"): 14,
                ("ab", b"A\xff"): 14,
            }),
        ]:
            with self.subTest(dump=dump), tempfile.TemporaryDirectory() as directory:
                out = Path(directory)
                source = out / "program.alu"
                mlir = out / "scalar.mlir"
                with mlir.open("w") as stream:
                    subprocess.run(
                        [sys.executable, "-B", Path(__file__).with_name("lower.py"), source],
                        input=dump, text=True, stdout=stream, check=True,
                    )
                subprocess.check_output([sys.executable, "-B", MLIR / "object.py", mlir, out])
                subprocess.run(["clang", out / "mask.o", "-o", out / "run"], check=True)
                for user_args, expected in cases.items():
                    with self.subTest(user_args=user_args):
                        args = ["x"] * user_args if isinstance(user_args, int) else user_args
                        result = subprocess.run([out / "run", *args], check=False)
                        self.assertEqual(result.returncode, expected)

    def test_locations(self):
        source = Path('absent "file".alu')
        dump = self.choose.replace("jump b3  @1:52", "jump b3  @81:17")
        mlir = lower(dump, source)
        self.assertIn(r'absent \"file\".alu":81:17', mlir)
        dump = self.count.replace("v0.len()  @4:45", "v0.len()  @91:27")
        self.assertIn(r'absent \"file\".alu":91:27', lower(dump, source))
        dump = self.glob.replace("v6.len()  @4:8", "v6.len()  @92:19")
        mlir = lower(dump, source)
        self.assertRegex(mlir, r'llvm\.load .*":3:17\)')
        self.assertRegex(mlir, r'func\.call @strlen\(.*":3:17\)')
        self.assertIn('":92:19)', mlir)
        self.assertRegex(mlir, r'llvm\.load .*":5:8\)')
        self.assertRegex(mlir, r'llvm\.load .*":6:8\)')

        mlir = lower(self.scan, source)
        self.assertRegex(mlir, r'@alunan_locate_0\(%\w+: !llvm\.ptr, %\w+: i64\) -> i64')
        self.assertIn('":3:17)', mlir)
        self.assertRegex(mlir, r'arith\.cmpi ult, .*":3:11\)')
        self.assertRegex(mlir, r'llvm\.load .* -> i8 .*":4:12\)')
        self.assertRegex(mlir, r'arith\.addi .*":5:9\)')
        self.assertRegex(mlir, r'cf\.br .*":3:5\)')
        self.assertRegex(mlir, r'func\.call @alunan_locate_0\(.*":12:14\)')

    def test_slice_locations(self):
        mlir = lower(self.slices, Path("program.alu"))
        self.assertEqual(mlir.count("func.call @strlen("), 1)
        self.assertRegex(mlir, r'func\.call @strlen\(.*":12:16\)')
        self.assertRegex(mlir, r'llvm\.getelementptr .*":14:19\)')
        self.assertRegex(mlir, r'arith\.subi .*":14:19\)')
        self.assertRegex(mlir, r'func\.call @alunan_find_0\(.*\) : \(!llvm\.ptr, i64\).*":14:14\)')

    def test_slice_bounds(self):
        lower(self.slices, Path("program.alu"))
        for before, after in [
            ("return v10  @13:25", "jump b4  @13:25"),
            ("v6[v11..v12]", "v6[v12..v11]"),
            ("v12: usize = 5", "v12: usize = 6"),
            ("v6[v11..v12]", "v6[v11..v7]"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, self.slices)
                self.assert_rejected(self.slices.replace(before, after, 1), "slice")

    def test_slice_other_bytes(self):
        graph = checked(BORROWED_SLICES.read_text().replace(
            "let data = argv[1];", "let data = argv[1]; let other = argv[0];"
        ))
        lower(graph, Path("program.alu"))
        self.assertIn("v8: Bytes = v0[v7]", graph)
        self.assert_rejected(graph.replace("slice v6[", "slice v8["), "slice")

    def test_dynamic_slice_edges(self):
        source = (MLIR / "scalar/fixtures/dynamic-slices.alu").read_text()
        graph = checked(source)
        lower(graph, Path("program.alu"))
        positive = graph.replace("v9 > v10", "v9 <= v10").replace(
            "then b3 else b4", "then b4 else b3"
        )
        lower(positive, Path("program.alu"))
        for before, after in [
            ("return v12  @14:28", "jump b4  @14:28"),
            ("v9 > v10", "v9 <= v10"),
            ("v6[v13..v9]", "v6[v7..v9]"),
        ]:
            with self.subTest(after=after):
                self.assertIn(before, graph)
                self.assert_rejected(graph.replace(before, after), "slice")
        other = checked(source.replace("let end =", "let other = argv[0]; let end ="))
        lower(other, Path("program.alu"))
        self.assertIn("v8: Bytes = v0[v7]", other)
        self.assert_rejected(other.replace("v6.len()", "v8.len()"), "slice")

    def test_variable_endpoints(self):
        graph = checked("""fn size(data: Bytes, start: usize, end: usize) -> usize {
    if start > end { return 100; }
    if end > data.len() { return 101; }
    let part = &data[start..end];
    part.len()
}

fn main(argv: &[Bytes]) -> Int {
    if argv.len() < 4 { return 11; }
    let n = size(argv[1], argv[2].len(), argv[3].len());
    if n <= 255 { toInt(n) } else { 41 }
}
""")
        lower(graph, Path("program.alu"))
        for before, after in [
            ("v0[v1..v2]", "v0[v2..v1]"),
            ("return v4  @2:22", "jump b2  @2:22"),
            ("return v7  @3:27", "jump b4  @3:27"),
        ]:
            with self.subTest(after=after):
                self.assertIn(before, graph)
                self.assert_rejected(graph.replace(before, after, 1), "slice")

    def test_scan_bounds(self):
        advance = "v13: usize = 1  @4:17\n  v2: usize = v2 + v13  @4:17\n  "
        for before, after in [
            ("v3 < v4", "v3 <= v4"),
            ("v3 < v4", "v1 < v4"),
            ("v3 < v4", "v3 < v1"),
            ("then b2 else b3", "then b3 else b2"),
            ("return v12", "jump b2"),
            ("jump b1  @3:5", "jump b2  @3:5"),
            ("copy v2  @4:17", "copy v1  @4:17"),
            ("v6: usize = copy", advance + "v6: usize = copy"),
            ("v5: usize = 1", "v5: usize = 2"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, self.scan)
                self.assert_rejected(self.scan.replace(before, after, 1), "unproved index")

    def test_scan_increment(self):
        for before, after in [
            ("return v12", "jump b5"),
            ("v11: usize = 1", "v11: usize = 2"),
            ("v2 + v11", "v2 + v4"),
            ("jump b1  @3:5", "jump b5  @3:5"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, self.scan)
                self.assert_rejected(self.scan.replace(before, after, 1), "unproved increment")

    def test_scan_other_bytes(self):
        source = SCAN.replace("word: Bytes", "word: Bytes, other: Bytes")
        graph = checked(source.replace("locate(args[1])", "locate(args[1], args[0])"))
        lower(graph, Path("program.alu"))
        self.assert_rejected(graph.replace("v0[v7]", "v1[v7]"), "unproved index")

    def test_foreign_target(self):
        for target in ["wasm32-wasip2", "aarch64-unknown-linux-gnu"]:
            with self.subTest(target=target):
                graph = checked(CHOOSE, "--target", target)
                self.assertEqual(graph.partition("\n")[2], self.choose.partition("\n")[2])
                self.assert_rejected(graph, target)

    def test_unsupported_program(self):
        graph = checked("fn main() -> Int { toInt(1 + 2) }")
        self.assert_rejected(graph, "v0 + v1")
        graph = checked("""fn main(args: &[Bytes]) -> Int {
    if args.len() > 0 { if args[0].len() == 0 { 0 } else { 1 } } else { 2 }
}""")
        self.assert_rejected(graph, "Bytes = v0[")

    def test_illegal_loads(self):
        for before, after in [
            ("v1 < v2", "v1 >= v2"),
            ("v7 == v8", "v7 != v8"),
            ("then b3 else b4", "then b4 else b3"),
            ("return v4", "jump b2"),
            ("return v10", "jump b6"),
            ("return v15", "jump b4"),
            ("v5: usize = 1", "v5: usize = 2"),
            ("v11: usize = 0", "v11: usize = 1"),
            ("v16: usize = 0", "v16: usize = 1"),
            ("v6[v16]", "v6[v7]"),
            ("v7 == v8", "v1 == v8"),
            ("v7: usize = v6.len()", ("v22: usize = 0  @4:8\n  v23: Bytes = v0[v22]  @4:8\n"
             "  v7: usize = v23.len()")),
            ("v8: usize = 0", "v8: usize = 1"),
            ("b4:", "b4:\n  v6: Bytes = v0[v5]  @5:8"),
            ("if v9", "v9: Bool = 0  @4:8\n  if v9"),
            ("v6[v11]", "v0[v11]"),
            ("v5: usize", "v5: Int"),
            ("v11: usize", "v11: u8"),
            ("v6: Bytes", "v6: usize"),
            ("v0[v5]", "0"),
            ("v7: usize", "v7: Int"),
            ("v12: u8", "v12: Int"),
            ("v13: u8", "v13: usize"),
            ("u8 = 33", "u8 = 256"),
            ("u8 = 33", "u8 = -1"),
            ("v12 == v13", "v6 == v6"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, self.glob)
                with self.assertRaises(ValueError):
                    lower(self.glob.replace(before, after, 1), Path("program.alu"))

    def assert_rejected(self, graph, reason):
        result = subprocess.run(
            [sys.executable, "-B", MLIR / "scalar/lower.py", "program.alu"],
            input=graph, text=True, capture_output=True, check=False,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(reason, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_reject(self):
        for dump, before, after in [
            (self.scan, "v2 + v11", "v3 + v11"),
            (self.scan, "v2 + v11", "v2 - v11"),
            (self.scan, "v7: u8", "drop v0  @4:12\n  v7: u8"),
            (self.scan, "call locate#0(v6)", "call locate#0(v5)"),
            (self.count, "word-bits 64", "word-bits 32"),
            (self.count, "&[Bytes]", "&[u8]"),
            (self.count, "&[Bytes]", "&[Bytes], v1 extra: Int"),
            (self.count, "v0 status: usize", "v0 status: &[Bytes]"),
            (self.count, "call exitStatus#0(v1)", "v0.len()"),
            (self.count, "v0.len()", "v1.len()"),
            (self.count, "v0.len()", "copy v0"),
            (self.count, "v0.len()", "v0[v0]"),
            (self.count, "call exitStatus#0(v1)", "call exitStatus#0(v0)"),
            (self.count, "call exitStatus#0(v1)", "call main#1(v0)"),
            (self.count, "usize = 255", "usize = v0.len()"),
            (self.compare, "v2 == v3", "v0 == v0"),
            (self.status, "usize = 255", "usize = -1"),
            (self.status, "usize = 256", "usize = 18446744073709551616"),
            (self.status, "usize = 256", "Int = 256"),
            (self.status, "v0 <= v1", "v0 + v1"),
            (self.status, "usize = 255", "Int = 255"),
            (self.status, "v0 <= v1", "2"),
            (self.status, "fn main#1()", "fn main#1(v0 status: usize)"),
            (self.status, "toInt(v0)", "copy v0"),
            (self.status, "toInt(v0)", "toInt(v2)"),
            (self.status, "then b1", "then b3"),
            (self.status, "then b1", "then b8"),
            (self.status, "if v2", "if v0"),
            (self.status, "return ()", "unreachable"),
            (self.status, "return ()", "v5: Int = 0  @2:5\n  return ()"),
            (self.status, "fn main", "unknown\nfn main"),
            (self.status, "return v3", "return v0"),
            (self.status, "call exitStatus#0", "call unknown#0"),
            (self.status, "call exitStatus#0", "call exitStatus#7"),
            (self.status, "call exitStatus#0(v0)", "call exitStatus#0()"),
            (self.status, "Int = call", "usize = call"),
            (self.choose, "v4: Int = copy v5", "v6: Int = copy v5"),
            (self.choose, "v4: Int = copy v5", "v4: usize = copy v5"),
            (self.choose, "copy v5", "copy v3"),
            (self.choose, "jump b3", "jump b0"),
            (self.choose, "b3:", "b1:"),
            (self.choose, "Int = 7", "Int = 9223372036854775808"),
            (self.choose, "Int = 7", "Float = 7"),
            (self.choose, "fn main", "fn other"),
            (self.choose, "@1:48", "@0:48"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, dump)
                with self.assertRaises(ValueError):
                    lower(dump.replace(before, after, 1), Path("program.alu"))


if __name__ == "__main__":
    unittest.main()
