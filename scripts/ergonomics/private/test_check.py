"""Run serially with python3 -B private/test_check.py."""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


class Checks(unittest.TestCase):
    def check(self, task, exe, status, reason):
        result = subprocess.run(
            [sys.executable, "-B", HERE / "check.py", task, exe],
            env=dict(os.environ, ALUNAN_THREADS="wrong", ALUNAN_OTHER="wrong"),
            capture_output=True, check=False, text=True, timeout=60,
        )
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        self.assertIn(reason, result.stdout)
        self.assertEqual(result.stderr, "")

    def controls(self, task, faults):
        with tempfile.TemporaryDirectory() as work:
            for fault, status, reason in [("good", 0, "passed"), *faults]:
                with self.subTest(fault=fault):
                    exe = Path(work) / f"{task}-{fault}"
                    shutil.copyfile(HERE / "controls.py", exe)
                    exe.chmod(0o700)
                    self.check(task, exe, status, reason)
                    if task == "03" and fault == "buffer":
                        pid = int(exe.with_suffix(".pid").read_text())
                        with self.assertRaises(ProcessLookupError):
                            os.kill(pid, 0)

    def test_search(self):
        if os.geteuid() == 0:
            with tempfile.TemporaryDirectory() as work:
                exe = Path(work) / "01-good"
                shutil.copyfile(HERE / "controls.py", exe)
                exe.chmod(0o700)
                self.check("01", exe, 3, "unprivileged")
            return
        self.controls("01", [
            ("nested", 1, "recursive matches"),
            ("unreadable", 1, "unreadable"),
        ])

    def test_fold(self):
        self.controls("02", [("overwrite", 1, "duplicate keys")])

    def test_decode(self):
        self.controls("03", [
            ("header", 1, "truncated header"),
            ("body", 1, "truncated body"),
            ("buffer", 2, "split records"),
        ])

    def test_transform(self):
        self.controls("04", [
            ("missing", 1, "missing title"),
            ("range", 1, "large id"),
        ])

    def test_schedule(self):
        self.controls("05", [
            ("early", 1, "before replies"),
            ("first", 1, "after one reply"),
            ("ignore", 1, "unexpected job connection"),
            ("serial", 2, "timeout"),
        ])

    def test_fetch(self):
        self.controls("06", [
            ("redirect", 1, "redirect origin"),
            ("buffer", 2, "stream"),
            ("eof", 2, "stream"),
            ("stall", 2, "stall"),
        ])

    def test_recover(self):
        self.controls("07", [("partial", 1, "commit cut 6")])

    def test_broadcast(self):
        self.controls("08", [
            ("corrupt", 1, "payload mismatch"),
            ("serial", 2, "slow client 1"),
        ])

    def test_edit(self):
        self.controls("09", [
            ("stale", 1, "unexpected stdout"),
            ("alter", 1, "saved issue mismatch"),
            ("early", 1, "saved issue mismatch"),
        ])

    def test_leases(self):
        self.controls("10", [
            ("leak", 1, "leases +-"),
            ("double", 1, "unexpected stdout"),
        ])

    def test_infrastructure(self):
        self.check("11", sys.executable, 3, "usage")
        self.check("02", "relative", 3, "usage")
        self.check("02", HERE / "missing", 3, "infrastructure")


if __name__ == "__main__":
    unittest.main(verbosity=2)
