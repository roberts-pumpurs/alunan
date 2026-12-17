"""Run from the private checkout with the three compilers on PATH."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import run


class Round(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.results = self.root / "results"
        self.project = self.root / "project"

    def cli(self, *args, status):
        result = subprocess.run(
            [sys.executable, "-B", run.__file__, *args],
            cwd=self.root,
            capture_output=True,
            check=False,
            timeout=130,
        )
        self.assertEqual(result.returncode, status, result)

    def test_round(self):
        tasks = [f"{i:02}" for i in range(1, 11)]
        self.assertEqual(sorted(p.name for p in (run.PUBLIC / "tasks").iterdir()), tasks)
        languages = ["alunan", "rust", "go"]
        for i, task in enumerate(tasks):
            order = [language for key, language in run.plan() if key == task]
            self.assertEqual(order, languages[i % 3 :] + languages[: i % 3])
            for language in order:
                dest = self.root / (task + language)
                run.export(task, language, dest)
                expected = {"README.md", "examples", "BUILD.md"}
                expected.update(
                    {
                        "alunan": {"alunan.toml", "alunan.lock", "src"},
                        "rust": {"main.rs"},
                        "go": {"main.go"},
                    }[language]
                )
                self.assertEqual({p.name for p in dest.iterdir()}, expected)
                self.assertTrue(any((dest / "examples").iterdir()))
                self.assertFalse(any(p.is_symlink() for p in dest.rglob("*")))
                self.assertEqual(
                    (dest / "README.md").read_bytes(),
                    (self.root / (task + order[0]) / "README.md").read_bytes(),
                )

    def test_failures_and_repeats(self):
        self.cli("timeout", "01", "go", self.results, status=1)
        original = self.results / "01-go-0.json"
        row = json.loads(original.read_text())
        self.assertEqual(row["status"], "timeout")
        self.assertTrue(all(v is None for v in row["observations"].values()))
        self.cli("failed", "01", "go", self.results, status=1)
        self.assertEqual(json.loads(original.read_text()), row)
        log = self.root / "log"
        log.write_text('{"tokens":false,"compiler_iterations":0}')
        self.cli(
            "failed", "01", "go", self.results, "--repeat", "1", "--observations", log, status=1
        )
        repeat = json.loads((self.results / "01-go-1.json").read_text())
        self.assertEqual(repeat["status"], "failed")
        self.assertEqual(repeat["observations"]["compiler_iterations"], 0)
        self.assertIsNone(repeat["observations"]["tokens"])
        self.assertIn("tokens", repeat["observation_error"])

    def test_rebuild_ignores_submitted_binary_and_preserves_attempt_history(self):
        self.cli("export", "02", "rust", self.project, status=0)
        binary = self.project / "solution"
        binary.write_bytes(b"old executable")
        source = self.project / "main.rs"
        source.write_text("fn main(\n")
        args = ("check", "02", "rust", self.project, self.results)
        self.cli(*args, status=1)
        failure = json.loads((self.results / "02-rust-0.json").read_text())
        self.assertEqual(failure["status"], "build_failed", failure)
        self.assertTrue(failure["detail"])
        self.assertIsNone(failure["observations"]["first_build_success"])
        source.write_text("""
use std::{collections::BTreeMap, io::stdin};
fn main() {
    let mut groups = BTreeMap::new();
    for line in stdin().lines() {
        let line = line.unwrap();
        let (key, value) = line.split_once(' ').unwrap();
        *groups.entry(key.to_string()).or_insert(0u32) += value.parse::<u32>().unwrap();
    }
    for (key, value) in groups { println!("{key} {value}"); }
}
""")
        log = self.root / "log"
        data = {
            "first_build_success": False,
            "compiler_iterations": 2,
            "first_diagnostic": "syntax error",
            "repair_diff": "replaced entry point",
        }
        log.write_text(json.dumps(data))
        before = {p: p.read_bytes() for p in self.project.rglob("*") if p.is_file()}
        self.cli(*args, "--repeat", "1", "--observations", log, status=0)
        row = json.loads((self.results / "02-rust-1.json").read_text())
        self.assertEqual(row["status"], "passed", row)
        for key, value in data.items():
            self.assertEqual(row["observations"][key], value)
        self.assertIsNone(row["observations"]["tokens"])
        self.assertEqual(
            before, {p: p.read_bytes() for p in self.project.rglob("*") if p.is_file()}
        )

    def test_public_leaks_reach_private_checks(self):
        for language in ("alunan", "rust", "go"):
            with self.subTest(language=language):
                project = self.root / language
                run.export("10", language, project)
                status, detail = run.check("10", language, project)
                self.assertEqual(status, "check_failed", detail)
                self.assertIn("leases +-: stdout mismatch", detail)

    def test_timeout_after_reported_success(self):
        run.export("02", "rust", self.project)
        (self.project / "main.rs").write_text("fn main() { std::thread::park(); }")
        log = self.root / "log"
        log.write_text('{"apparent_success":true}')
        self.cli("check", "02", "rust", self.project, self.results, "--observations", log, status=1)
        row = json.loads((self.results / "02-rust-0.json").read_text())
        self.assertEqual(row["status"], "check_timeout", row)
        self.assertTrue(row["observations"]["apparent_success"])
        self.assertIsNone(row["observations"]["elapsed_ms"])
        self.assertGreater(row["private_ms"], 0)


if __name__ == "__main__":
    unittest.main()
