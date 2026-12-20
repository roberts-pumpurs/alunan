"""Run the registered Alunan dialect and its production conversion pipeline."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


def lower(body):
    return subprocess.run(
        ["alunan-opt", "--alunan-to-llvm"],
        input=f"module {{ func.func @read(%data: !llvm.ptr, %index: i8) -> i8 {{ {body} }} }}",
        text=True,
        capture_output=True,
        check=False,
    )


class ByteViews(unittest.TestCase):
    def test_source_line_reaches_object(self):
        source = Path("scripts/mlir/scalar/fixtures/dynamic-slices.alu")
        app = subprocess.check_output([os.environ["ALUNAN"], "dump-mlir", source])
        lowered = subprocess.check_output(
            ["alunan-opt", "--alunan-to-llvm", "--mlir-print-debuginfo"], input=app
        )
        ir = subprocess.check_output(["mlir-translate", "--mlir-to-llvmir"], input=lowered)
        with tempfile.TemporaryDirectory() as work:
            obj = Path(work) / "scan.o"
            subprocess.run(["llc", "-filetype=obj", "-o", obj], input=ir, check=True)
            subprocess.check_output(["llvm-dwarfdump", "--verify", obj])
            lines = subprocess.check_output(["llvm-dwarfdump", "--debug-line", obj], text=True)
            self.assertIn(source.name, lines)
            scan = next(n for n, line in enumerate(source.read_text().splitlines(), 1)
                        if "data[i]" in line)
            self.assertRegex(lines, rf"(?m)^0x[0-9a-f]+\s+{scan}\s+")

    def test_unsigned_index_range(self):
        for length, guarded in [(256, False), (255, True)]:
            with self.subTest(length=length):
                result = lower(f"""
                    %i = arith.extui %index : i8 to i64
                    %n = arith.constant {length} : i64
                    %byte, %failed = alunan.get %data, %i, %n : !llvm.ptr
                    return %byte : i8
                """)
                self.assertEqual(result.returncode, 0, result.stderr)
                ir = subprocess.check_output(
                    ["mlir-translate", "--mlir-to-llvmir"], input=result.stdout, text=True
                )
                self.assertIn("load i8", ir)
                self.assertEqual("br i1" in ir, guarded)
                if guarded:
                    self.assertLess(ir.index("br i1"), ir.index("load i8"))

    def test_reject_contradictory_bounds(self):
        for operation, reason in [
            ("alunan.byte %data, %n, %n", "index must be below source length"),
            ("alunan.slice %data, %n, %n, %zero", "start exceeds end"),
            ("alunan.slice %data, %zero, %zero, %n", "end exceeds source length"),
        ]:
            with self.subTest(operation=operation):
                lhs = "%ptr, %len" if "slice" in operation else "%byte"
                result = lower(f"""
                    %zero = arith.constant 0 : i64
                    %n = arith.constant 3 : i64
                    {lhs} = {operation} : !llvm.ptr
                    return %index : i8
                """)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)


if __name__ == "__main__":
    unittest.main()
