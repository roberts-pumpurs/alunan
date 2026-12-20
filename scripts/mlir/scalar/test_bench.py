"""Reject incorrect linked results and unexpected output."""

import re
import subprocess as sp
import tempfile
import unittest
from pathlib import Path

import bench


class References(unittest.TestCase):
    def test_signed_comparison_of_unsigned_status(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "high-bit"
            program, expected = next(
                (source, inputs) for name, source, inputs in bench.cases()
                if name == f"exit-{1 << 63}"
            )
            bench.prepare(out, program, expected)
            path = out / "scalar.mlir"
            path.write_text(path.read_text().replace("cmpi ule", "cmpi sle", 1))
            bench.link_mlir(out)
            wrong = sp.run([out / "mlir"], capture_output=True, check=False)
            self.assertEqual(wrong.returncode, 41)
            with self.assertRaises(SystemExit):
                bench.verify([out / "mlir"], expected)

    def test_programs(self):
        with tempfile.TemporaryDirectory() as tmp:
            results = {}
            for name, program, expected in bench.cases():
                _, _, results[name] = bench.references(Path(tmp) / name, program, expected)
            for name in ("argv", "argv-compare"):
                for engine in ("interpreter", "c"):
                    counts = {len(argv) for argv in results[name][engine]}
                    self.assertEqual(counts, {0, 1, 253, 254, 255, 256})
            with self.assertRaises(SystemExit):
                bench.verify([Path(tmp) / "choose-7/c"], results["choose-edited"]["interpreter"])

    def test_exit_normalization_hides_widened_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            programs = {name: (source, inputs) for name, source, inputs in bench.cases()}
            for name in ("argv", "argv-compare"):
                out = Path(tmp) / name
                out.mkdir()
                source, expected = programs[name]
                (out / "source.alu").write_text(source)
                bench.build_mlir(out)
                path = out / "scalar.mlir"
                # Widen only the helper's bound. Keep the process limit at 255.
                path.write_text(path.read_text().replace("constant 255", "constant 256", 1))
                bench.link_mlir(out)
                command = [out / "mlir"]
                if name == "argv":
                    self.assertEqual(bench.verify(command, expected)[(b"x",) * 255], 2)
                else:
                    with self.assertRaisesRegex(SystemExit, r"255 user args returned \(41,"):
                        bench.verify(command, expected)

    def test_argument_bytes_comparison(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "argument-bytes"
            program, expected = next(
                (source, inputs) for name, source, inputs in bench.cases()
                if name == "argument-bytes"
            )
            bench.prepare(out, program, expected)
            path = out / "scalar.mlir"
            # Invert the leading '!' comparison without changing the empty check.
            comparison = r"cmpi eq,(?=.* : i8 .*:5:8\))"
            path.write_text(re.sub(comparison, "cmpi ne,", path.read_text()))
            bench.link_mlir(out)
            with self.assertRaisesRegex(SystemExit, r"\(b'!',\) returned \(14,"):
                bench.verify([out / "mlir"], expected)

    def test_indexed_scan_rejects_changes_before_timing(self):
        program, expected = next(
            (source, inputs) for name, source, inputs in bench.cases()
            if name == "indexed-scan"
        )
        argv = (b"ab=",)
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "indexed-scan"
            bench.prepare(out, program, expected)
            path = out / "scalar.mlir"
            mlir = path.read_text()
            noisy = mlir.replace("module {", "module {\n  func.func private @putchar(i32) -> i32")
            noisy = noisy.replace("func.return %exit", """%byte = arith.constant 88 : i32
    %written = func.call @putchar(%byte) : (i32) -> i32
    func.return %exit""")
            for change, mutant, actual in [
                ("bound", mlir.replace("cmpi ult,", "cmpi eq,", 1), (3, b"", b"")),
                ("byte", mlir.replace("constant 61 : i8", "constant 98 : i8"), (1, b"", b"")),
                ("output", noisy, (2, b"X", b"")),
            ]:
                with self.subTest(change=change):
                    path.write_text(mutant)
                    bench.link_mlir(out)
                    with self.assertRaises(SystemExit) as failure:
                        bench.verify([out / "mlir"], {argv: expected[argv]})
                    self.assertIn(f"returned {actual!r}", str(failure.exception))

    def test_borrowed_slice_rejects_wider_length_before_timing(self):
        program, expected = next(
            (source, inputs) for name, source, inputs in bench.cases()
            if name == "borrowed-slices"
        )
        argv = (b":NAMExx=value",)
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "borrowed-slices"
            bench.prepare(out, program, expected)
            path = out / "scalar.mlir"
            path.write_text(path.read_text().replace("arith.subi", "arith.addi", 1))
            bench.link_mlir(out)
            with self.assertRaisesRegex(SystemExit, r"returned \(6, b'', b''\), expected \(4,"):
                bench.verify([out / "mlir"], {argv: expected[argv]})

    def test_dynamic_slice_rejects_full_argument_before_timing(self):
        program, expected = next(
            (source, inputs) for name, source, inputs in bench.cases()
            if name == "dynamic-slices"
        )
        argv = (b"KEY=value:later",)
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "dynamic-slices"
            bench.prepare(out, program, expected)
            path = out / "scalar.mlir"
            mlir = path.read_text()
            base, = re.findall(r"llvm.getelementptr (%\w+)\[.*\] .* -> !llvm.ptr, i8 .*:15:16\)", mlir)
            path.write_text(re.sub(r"arith.subi %\w+,", f"arith.subi {base}_len,", mlir))
            bench.link_mlir(out)
            with self.assertRaisesRegex(SystemExit, r"returned \(9, b'', b''\), expected \(3,"):
                bench.verify([out / "mlir"], {argv: expected[argv]})

    def test_report_preserves_raw_arguments(self):
        rows = bench.report_inputs({
            (): {"expected": 11},
            (b"",): {"expected": 12},
            (b"\xff", b"!"): {"expected": 15},
            (b"x",) * 256: {"expected": 2},
        })
        self.assertEqual(rows, [
            {"user_args": 0, "expected": 11},
            {"user_args": 1, "argv_hex": [""], "expected": 12},
            {"user_args": 2, "argv_hex": ["ff", "21"], "expected": 15},
            {"user_args": 256, "expected": 2},
        ])

    def test_unexpected_output(self):
        for stream in ("stdout", "stderr"):
            command = ["python3", "-B", "-c", f"import sys; print(1, file=sys.{stream})"]
            with self.subTest(stream=stream), self.assertRaises(SystemExit):
                bench.verify(command, {(): 0})


if __name__ == "__main__":
    unittest.main()
