"""Run from the repo root with python3 -B tests/package-macos.py."""

import importlib
import os
from pathlib import Path
import subprocess as sp
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, "scripts")
packager = importlib.import_module("package-macos")


class PackageTest(unittest.TestCase):
    def test_only_committed_examples_and_vim_script_ship(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        sp.run(["git", "clone", "-q", "--shared", ".", work.name], check=True)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(work.name)
        examples = Path("examples")
        expected = {
            str(path): path.read_bytes()
            for path in examples.rglob("*")
            if not path.is_symlink() and path.is_file()
        }

        Path("private").write_text("outside the examples")
        (examples / "link").symlink_to("../private")
        sp.run(["git", "add", "examples/link"], check=True)
        sp.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.com",
                "commit", "-qm", "example symlink", "--no-gpg-sign"], check=True)
        (examples / "websocket/target").mkdir()
        (examples / "websocket/target/stale").write_bytes(b"old build")
        (examples / "scratch.alu").write_text("untracked")
        (examples / "grep.alu").unlink()
        (examples / "grep.alu").symlink_to("../private")
        vim = Path("editors/vim/alunan.vim")
        checked_in = vim.read_bytes()
        vim.write_text("uncommitted edit")

        Path("target").mkdir()
        binary = Path("target/alunan")
        binary.write_bytes(b"fixture")
        with patch.object(packager, "output", return_value="arm64"), \
             patch.object(packager, "notices"), patch.object(packager, "verify"):
            packager.package(binary)

        name = "alunan-arm64-macos"
        with tarfile.open(f"target/{name}.tar.gz") as archive:
            self.assertEqual(archive.extractfile(f"{name}/{vim}").read(), checked_in)
            members = {
                entry.name.removeprefix(f"{name}/"): entry
                for entry in archive
                if entry.name.startswith(f"{name}/examples/") and not entry.isdir()
            }
            self.assertCountEqual(members, expected)
            for path, member in members.items():
                self.assertTrue(member.isfile(), path)
                self.assertEqual(archive.extractfile(member).read(), expected[path], path)
            self.assertTrue(members["examples/websocket/verify-all.sh"].mode & 0o111)


if __name__ == "__main__":
    unittest.main()
