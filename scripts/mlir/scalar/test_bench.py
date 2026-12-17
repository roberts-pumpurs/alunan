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
                (source, status) for name, source, status in bench.cases()
                if name == f"exit-{1 << 63}"
            )
            bench.prepare(out, program, expected)
            path = out / "scalar.mlir"
            path.write_text(path.read_text().replace("cmpi ule", "cmpi sle", 1))
            bench.link_mlir(out)
            wrong = sp.run([out / "mlir"], capture_output=True, check=False)
            self.assertEqual(wrong.returncode, 41)
            with self.assertRaises(SystemExit):
                bench.check(wrong, (expected, b"", b""))

    def test_programs(self):
        with tempfile.TemporaryDirectory() as tmp:
            expected = {}
            for name, program, status in bench.cases():
                _, _, expected[name] = bench.references(Path(tmp) / name, program, status)
            stale = sp.run([Path(tmp) / "choose-7/c"], capture_output=True, check=False)
            with self.assertRaises(SystemExit):
                bench.check(stale, expected["choose-edited"])

    def test_unexpected_output(self):
        for stream in ("stdout", "stderr"):
            command = ["python3", "-B", "-c", f"import sys; print(1, file=sys.{stream})"]
            noisy = sp.run(command, capture_output=True, check=True)
            with self.subTest(stream=stream), self.assertRaises(SystemExit):
                bench.check(noisy, (0, b"", b""))


if __name__ == "__main__":
    unittest.main()
