"""Run from the repo root with python3 -B tests/install.py."""

import hashlib
from pathlib import Path
import subprocess as sp
import tarfile
import tempfile
import unittest

INSTALLER = Path("scripts/install.sh").read_bytes()
NAME = "alunan-arm64-macos"
ARCHIVE = f"{NAME}.tar.gz"


def script(path, body):
    path.write_text(f"#!/bin/sh\nset -eu\n{body}\n")
    path.chmod(0o755)


def package(dist, version, missing=None):
    root = dist / NAME
    (root / "bin").mkdir(parents=True)
    tools = root / "libexec/alunan"
    tools.mkdir(parents=True)
    script(root / "bin/alunan", 'exec "$(dirname "$(readlink "$0")")/../libexec/alunan/llc"')
    for tool in ("alunan-opt", "mlir-translate", "llvm-link", "opt", "llc"):
        if tool != missing:
            script(tools / tool, f"echo {version}")
    archive = dist / ARCHIVE
    with tarfile.open(archive, "w:gz") as tar:
        tar.add(root, arcname=NAME)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (dist / f"{ARCHIVE}.sha256").write_text(f"{digest}  {ARCHIVE}\n")


class InstallTest(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(prefix="alunan install ")
        self.addCleanup(work.cleanup)
        self.home = Path(work.name)
        self.command = self.home / ".local/bin/alunan"
        self.old = self.home / "old dist"
        package(self.old, "old")
        script(self.home / "uname", 'case "$1" in -s) echo Darwin;; -m) echo arm64;; esac')
        script(self.home / "sw_vers", "echo 27.0.1")
        script(self.home / "xcrun", "exit 0")
        script(self.home / "curl", "exit 1")
        self.env = dict(HOME=work.name, PATH=f"{work.name}:/usr/bin:/bin")

    def install(self, dist, *args, error=None):
        env = self.env.copy()
        if dist:
            env["ALUNAN_DIST_DIR"] = str(dist)
        result = sp.run(["/bin/sh", "-s", "--", *args], input=INSTALLER,
                        cwd=self.home, env=env, capture_output=True, timeout=15)
        if error:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr.decode())
        else:
            self.assertEqual(result.returncode, 0, result.stderr)

    def active(self):
        return sp.check_output([self.command], cwd=self.home, env=self.env, text=True).strip()

    def test_upgrade_and_rollback_preserve_the_matching_tools(self):
        new = self.home / "new"
        package(new, "new")
        self.install(self.old)
        original = self.command.resolve()
        self.assertEqual(self.active(), "old")
        self.install(new)
        self.assertEqual(self.active(), "new")
        self.assertTrue(original.is_file())
        self.install(self.old)
        self.assertEqual(self.command.resolve(), original)
        self.assertEqual(self.active(), "old")

    def test_failed_upgrade_keeps_the_old_command(self):
        self.install(self.old)
        bad = self.home / "bad"
        package(bad, "bad", missing="opt")
        with (bad / ARCHIVE).open("ab") as archive:
            archive.write(b"changed")
        self.install(bad, error="SHA-256 mismatch")
        self.assertEqual(self.active(), "old")
        incomplete = self.home / "incomplete"
        package(incomplete, "incomplete", missing="opt")
        self.install(incomplete, error="missing executable libexec/alunan/opt")
        self.assertEqual(self.active(), "old")
        script(self.home / "mv", """
for arg do
    if [ "$arg" = "$HOME/.local/bin/alunan" ]; then echo "rename failed" >&2; exit 1; fi
done
exec /bin/mv "$@"
""")
        new = self.home / "new"
        package(new, "new")
        self.install(new, error="rename failed")
        self.assertEqual(self.active(), "old")

    def test_refuses_to_reactivate_a_modified_release(self):
        self.install(self.old)
        helper = self.command.resolve().parents[1] / "libexec/alunan/llc"
        new = self.home / "new"
        package(new, "new")
        self.install(new)
        script(helper, "echo modified")
        self.install(self.old, error="installed executable differs")
        self.assertEqual(self.active(), "new")

    def test_downloads_the_archive_and_checksum_for_the_requested_release(self):
        script(self.home / "curl", """
while [ "$1" != -o ]; do shift; done
echo "$3" >> requests
cp "old dist/${3##*/}" "$2"
""")
        self.install(None)
        self.env["ALUNAN_VERSION"] = "v0.2.0"
        self.install(None)
        self.install(None, "v0.1.0")
        self.install(None, "v0.1.0/other", error="invalid release tag")
        base = "https://github.com/roberts-pumpurs/alunan/releases"
        self.assertEqual((self.home / "requests").read_text().splitlines(), [
            f"{base}/{path}/{file}"
            for path in ("latest/download", "download/v0.2.0", "download/v0.1.0")
            for file in (ARCHIVE, f"{ARCHIVE}.sha256")
        ])

    def test_rejects_unsupported_hosts_before_installing(self):
        script(self.home / "xcrun", 'test "$1" != --sdk')
        self.install(self.old, error="xcode-select --install")
        script(self.home / "sw_vers", "echo 26.9.1")
        self.install(self.old, error="macOS 27 or later")
        script(self.home / "uname", 'case "$1" in -s) echo Darwin;; -m) echo x86_64;; esac')
        self.install(self.old, error="Apple silicon")
        self.assertFalse(self.command.is_symlink())

    def test_leaves_unrelated_commands_alone(self):
        self.command.parent.mkdir(parents=True)
        self.command.write_text("mine")
        self.install(self.old, error="refusing to replace")
        self.assertEqual(self.command.read_text(), "mine")
        self.command.unlink()
        self.command.symlink_to("another-install")
        self.install(self.old, error="refusing to replace")
        self.assertEqual(str(self.command.readlink()), "another-install")


if __name__ == "__main__":
    unittest.main()
