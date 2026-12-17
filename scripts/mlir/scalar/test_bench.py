"""Reject incorrect linked results and unexpected output."""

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
                    self.assertEqual(set(results[name][engine]), {0, 1, 253, 254, 255, 256})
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
                    self.assertEqual(bench.verify(command, expected)[255], 2)
                else:
                    with self.assertRaisesRegex(SystemExit, r"255 user args returned \(41,"):
                        bench.verify(command, expected)

    def test_unexpected_output(self):
        for stream in ("stdout", "stderr"):
            command = ["python3", "-B", "-c", f"import sys; print(1, file=sys.{stream})"]
            with self.subTest(stream=stream), self.assertRaises(SystemExit):
                bench.verify(command, {0: 0})


if __name__ == "__main__":
    unittest.main()
