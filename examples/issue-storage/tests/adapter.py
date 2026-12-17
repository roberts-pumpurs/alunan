import signal
import sqlite3
import subprocess
import unittest
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parents[1]
ADAPTER = PACKAGE / "adapter.py"
MAXIMUM = "9223372036854775807"

INTERRUPT = """
import os, runpy, signal, sqlite3, sys

connect = sqlite3.connect
def interrupt_commit(*args, **kwargs):
    db = connect(*args, **kwargs)
    def trace(sql):
        if sql == "COMMIT" and db.in_transaction and db.total_changes == 2:
            os.kill(os.getpid(), signal.SIGKILL)
    db.set_trace_callback(trace)
    return db

sqlite3.connect = interrupt_commit
sys.argv.pop(0)
runpy.run_path(sys.argv[0], run_name="__main__")
"""


class Adapter(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory(dir=PACKAGE)
        self.addCleanup(work.cleanup)
        self.cwd = Path(work.name)
        self.database = self.cwd / "issues.sqlite3"

    def check(self, *args, status=0, output=b"", prefix=()):
        result = subprocess.run(
            [*prefix, ADAPTER, *args], cwd=self.cwd, env={}, capture_output=True, check=False, timeout=10,
        )
        self.assertEqual((result.returncode, result.stdout, result.stderr), (status, output, b""))

    def test_restart_and_event_history(self):
        title = "O'Brien'); DROP TABLE issues; --\n\0🐛".encode()
        self.check("v1", "create", "1", title.hex(), output=b"v1 1 1 1 0\n" + title)
        self.check("v1", "fetch", "1", output=b"v1 1 1 1 0\n" + title)
        self.check("v1", "create", "0", "", output=b"v1 2 1 0 0\n")
        self.check("v1", "event", "1", status=3)
        limit = "🐛".encode() * 256
        first = b"v1 2 2 1 1\n" + limit
        self.check("v1", "edit", "2", "1", "1", limit.hex(), output=first)
        self.check("v1", "edit", "1", "1", "0", "", output=b"v1 1 2 0 2\n")
        self.check("v1", "edit", "2", "2", "0", title.hex(), output=b"v1 2 3 0 3\n" + title)
        self.check("v1", "fetch", "2", output=b"v1 2 3 0 0\n" + title)
        self.check("v1", "event", "1", output=first)
        self.check("v1", "event", "2", output=b"v1 1 2 0 2\n")
        self.check("v1", "event", "3", output=b"v1 2 3 0 3\n" + title)
        self.check("v1", "event", "4", status=3)

    def test_invalid_requests_never_open_storage(self):
        for args in [
            (), ("v1",), ("v2", "fetch", "1"), ("v1", "delete", "1"),
            ("v1", "create", "1"), ("v1", "fetch", "1", "other.db"),
            ("v1", "edit", "1", "1", "0"), ("v1", "event", "0"),
            ("v1", "edit", "1", "01", "0", ""), ("v1", "edit", "1", "1", "2", ""),
            ("v1", "create", "01", ""),
        ]:
            with self.subTest(args=args):
                self.check(*args, status=2)
        for value in ("", "0", "01", "+1", "-1", " 1", "1\n", "١", "9223372036854775808"):
            with self.subTest(value=value):
                self.check("v1", "fetch", value, status=2)
        for encoded in ("a", "4A", "61  62", "ff", "c080", "eda080", "00" * 1025):
            with self.subTest(encoded=encoded):
                self.check("v1", "create", "1", encoded, status=2)
        self.assertFalse(self.database.exists())

    def test_missing_and_stale(self):
        self.check("v1", "fetch", MAXIMUM, status=3)
        self.check("v1", "create", "1", "61", output=b"v1 1 1 1 0\na")
        self.check("v1", "edit", MAXIMUM, "1", "0", "", status=3)
        self.check("v1", "edit", "1", MAXIMUM, "0", "", status=4)
        self.check("v1", "fetch", "1", output=b"v1 1 1 1 0\na")
        self.check("v1", "event", "1", status=3)

    def test_storage_errors(self):
        target = self.cwd / "target"
        self.database.symlink_to(target)
        self.check("v1", "create", "0", "", status=5)
        self.assertFalse(target.exists())
        self.database.unlink()
        with closing(sqlite3.connect(self.database)) as db:
            db.execute("PRAGMA user_version = 2")
        self.check("v1", "create", "0", "", status=5)

    def test_failed_event_insert(self):
        self.check("v1", "create", "1", "61", output=b"v1 1 1 1 0\na")
        with closing(sqlite3.connect(self.database)) as db:
            db.execute("""
                CREATE TRIGGER reject_event BEFORE INSERT ON events
                BEGIN SELECT RAISE(ABORT, 'event rejected'); END
            """)
        self.check("v1", "edit", "1", "1", "0", "62", status=5)
        self.check("v1", "fetch", "1", output=b"v1 1 1 1 0\na")
        self.check("v1", "event", "1", status=3)

    def test_interrupted_commit(self):
        self.check("v1", "create", "1", "61", output=b"v1 1 1 1 0\na")
        self.check("v1", "edit", "1", "1", "0", "62", status=-signal.SIGKILL,
                   prefix=("/usr/bin/python3", "-I", "-B", "-c", INTERRUPT))
        self.check("v1", "fetch", "1", output=b"v1 1 1 1 0\na")
        self.check("v1", "event", "1", status=3)
        self.check("v1", "edit", "1", "1", "0", "62", output=b"v1 1 2 0 1\nb")
        self.check("v1", "event", "1", output=b"v1 1 2 0 1\nb")

    def test_same_version_race(self):
        self.check("v1", "create", "1", "61", output=b"v1 1 1 1 0\na")

        def edit(title):
            return subprocess.Popen(
                [ADAPTER, "v1", "edit", "1", "1", "0", title.hex()],
                cwd=self.cwd, env={}, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            )

        with edit(b"b") as left, edit(b"c") as right:
            results = [child.communicate(timeout=10) for child in (left, right)]
            self.assertCountEqual([left.returncode, right.returncode], [0, 4])
            winner = 0 if left.returncode == 0 else 1
            title = (b"b", b"c")[winner]
            self.assertEqual(results[winner], (b"v1 1 2 0 1\n" + title, b""))
            self.assertEqual(results[1 - winner], (b"", b""))
        self.check("v1", "fetch", "1", output=b"v1 1 2 0 0\n" + title)
        self.check("v1", "event", "1", output=b"v1 1 2 0 1\n" + title)
        self.check("v1", "event", "2", status=3)


if __name__ == "__main__":
    unittest.main()
