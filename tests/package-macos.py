"""Run from the repo root with python3 -B tests/package-macos.py."""

import hashlib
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
    def test_rejects_mismatched_llvm_patch_release(self):
        with tempfile.TemporaryDirectory() as work:
            dest = Path(work) / "libexec/alunan"
            with patch.object(packager.shutil, "which", return_value=sys.executable), \
                 patch.object(packager, "check_binary"), \
                 patch.object(packager, "output", return_value="  LLVM version 23.1.80"):
                with self.assertRaisesRegex(SystemExit, "expected LLVM version 23.1.8"):
                    packager.install_tools(dest)

    def test_rejects_tools_linked_to_the_build_machine(self):
        for path in ("/nix/store/llvm/lib/libLLVM.dylib", "@rpath/libMLIR.dylib"):
            with self.subTest(path=path), patch.object(
                packager, "output", side_effect=["arm64", f"llc:\n\t{path} (version 1)"]
            ):
                with self.assertRaisesRegex(SystemExit, "non-system dependency"):
                    packager.check_binary(Path("llc"))

    def test_archive_includes_tools_licenses_and_only_committed_examples_and_vim_script(self):
        toolchain = Path("scripts/macos-toolchain.txt").read_bytes()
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
        Path("scripts/macos-toolchain.txt").write_bytes(toolchain)
        tools = ("alunan-opt", "mlir-translate", "llvm-link", "opt", "llc")
        for tool in tools:
            path = Path("target") / tool
            path.write_text(f"#!/bin/sh\n# {tool}\necho '  LLVM version 23.1.8'\n")
            path.chmod(0o755)
        for license in ("LICENSE-MIT", "LICENSE-APACHE"):
            Path(license).write_text(license)
        with patch.dict(os.environ, PATH=f"{Path('target').resolve()}:{os.environ['PATH']}"), \
             patch.object(packager, "check_binary"), \
             patch.object(packager, "notices"), patch.object(packager, "verify"):
            packager.package(binary)

        name = "alunan-arm64-macos"
        path = Path(f"target/{name}.tar.gz")
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        self.assertEqual(Path(f"{path}.sha256").read_text(), f"{digest}  {path.name}\n")
        with tarfile.open(path) as archive:
            self.assertEqual(archive.extractfile(f"{name}/bin/alunan").read(), b"fixture")
            for tool in tools:
                entry = archive.getmember(f"{name}/libexec/alunan/{tool}")
                self.assertTrue(entry.isfile() and entry.mode & 0o111)
                expected_tool = (Path("target") / tool).read_bytes()
                self.assertEqual(archive.extractfile(entry).read(), expected_tool)
            for license in ("LICENSE-MIT", "LICENSE-APACHE"):
                self.assertEqual(archive.extractfile(f"{name}/{license}").read(), license.encode())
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
