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
        # A raw 256 also exits with 2. Compare before the process status conversion.
        cls.off_by_one = checked(status.replace("<= 255", "<= 256") + comparison)
        cls.choose = checked(CHOOSE)

    def test_programs(self):
        for dump, cases in [
            (self.status, {0: 2}),
            (self.choose, {0: 6}),
            (checked(MIXED), {0: 2}),
            (self.boundary, {0: 255}),
            (checked("fn main() -> Int { 256 }"), {0: 2}),
            (self.count, {0: 1, 1: 2, 2: 3, 254: 255, 255: 2, 256: 2}),
            (self.compare, {0: 41, 1: 2, 254: 41, 255: 2, 256: 2}),
            (self.off_by_one, {255: 41, 256: 2}),
            (checked(COUNT_BRANCH), {0: 1, 254: 255, 255: 41}),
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
                subprocess.run(["cc", out / "mask.o", "-o", out / "run"], check=True)
                for user_args, expected in cases.items():
                    with self.subTest(user_args=user_args):
                        result = subprocess.run([out / "run"] + ["x"] * user_args, check=False)
                        self.assertEqual(result.returncode, expected)

    def test_locations(self):
        source = Path('absent "file".alu')
        dump = self.choose.replace("jump b3  @1:52", "jump b3  @81:17")
        mlir = lower(dump, source)
        self.assertIn(r'absent \"file\".alu":81:17', mlir)
        dump = self.count.replace("v0.len()  @4:45", "v0.len()  @91:27")
        self.assertIn(r'absent \"file\".alu":91:27', lower(dump, source))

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
