"""Run python3 -B tests/tls-provider/test_admission.py BUILD_PARENT."""

import os
import platform
import shutil
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

FIXTURE = Path(__file__).resolve().parent
RELEASE = "openssl-3.5.10"
TARGET = "aarch64-apple-darwin"
APPROVAL = "openssl-3.5.10-memory-v1"
SUPPORTED = (platform.system(), platform.machine()) == ("Darwin", "arm64")

FIXTURE_CHANGES = (
    ("client.c", "SSL_VERIFY_PEER", "SSL_VERIFY_NONE"),
    ("client.h", "response[128]", "response[256]"),
    (f"{RELEASE}-memory.patch", "+    return NULL;", "+    return getenv(name);"),
    ("build.sh", "no-sock", "enable-sock"),
    ("memory-client.imports", "_getpid", "_getenv"),
    ("admission-inputs.sha256", "bin/clang", "bin/other"),
)
BUILD_CHANGES = (
    ("Makefile", "PLATFORM=darwin64-arm64-cc", "PLATFORM=darwin64-x86_64-cc"),
    ("Makefile", "CFLAGS=-O3 -Wall", "CFLAGS=-O0 -Wall"),
    ("Makefile", "crypto/libcrypto-lib-provider_conf.d", "crypto/other.d"),
    ("include/openssl/configuration.h", "define OPENSSL_NO_SOCK", "undef OPENSSL_NO_SOCK"),
    ("include/openssl/ssl.h", "#define SSL_VERIFY_PEER 0x01", "#define SSL_VERIFY_PEER 0x00"),
    ("crypto/time.c", "gettimeofday(&t, NULL)", "gettimeofday(NULL, NULL)"),
    ("crypto/getenv.c", "return NULL;", "return getenv(name);"),
    ("crypto/armcap.c", "sys_value == 1", "sys_value == 0"),
    ("crypto/info.c", "OPENSSL_armcap=0x%x", "OPENSSL_armcap=0x00"),
    ("ssl/ssl_conf.c", '"requestCAStore"', '"requestCAPath"'),
    ("providers/implementations/build.info", "encode_decode kem", "encode_decode storemgmt kem"),
    ("providers/stores.inc", "#ifndef OPENSSL_NO_WINSTORE",
     'STORE("file", "yes", ossl_file_store_functions)\n#ifndef OPENSSL_NO_WINSTORE'),
)


class AdmissionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        private = TemporaryDirectory()
        cls.addClassCleanup(private.cleanup)
        cls.work = Path(private.name)
        cls.fixture = cls.work / "tests/tls-provider"
        cls.build = cls.work / "build"
        cls.lib = cls.build / RELEASE
        shutil.copytree(FIXTURE, cls.fixture)
        shutil.copytree(build_parent / RELEASE, cls.lib)
        for name, _, _ in BUILD_CHANGES:
            (cls.lib / name).parent.chmod(0o700)
        shutil.copy2(build_parent / f"{RELEASE}.tar.gz", cls.build)

    def admit(self, approval=APPROVAL, target=TARGET):
        env = dict(PATH=os.environ["PATH"], HOME=str(self.work), TMPDIR=str(self.work))
        if approval is not None:
            env["ALUNAN_TLS_APPROVAL"] = approval
        return subprocess.run(
            [sys.executable, "-B", self.fixture / "admit.py", self.build, target],
            cwd=self.work, env=env, capture_output=True, text=True,
        )

    def assert_refused(self, name, **options):
        result = self.admit(**options)
        self.assertGreater(result.returncode, 0, result.stdout)
        self.assertIn(name, result.stderr)
        self.assertNotIn("Traceback", result.stderr)
        self.assertEqual(result.stdout.strip(), "")

    @unittest.skipIf(SUPPORTED, "requires a different host")
    def test_target_cannot_override_host(self):
        self.assert_refused("host")

    @unittest.skipUnless(SUPPORTED, "requires arm64 macOS")
    def test_provider_and_caller_authority(self):
        result = self.admit()
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        caller = [line for line in lines if "caller" in line.lower()]
        self.assertRegex("\n".join(caller), r"(?i)verif\w*.*time|time.*verif")
        provider = "\n".join(line for line in lines if line not in caller)
        self.assertRegex(provider, r"(?i)provider|openssl")
        self.assertRegex(provider, r"\b_?pthread")
        for symbol in ("CCRandomGenerateBytes", "time", "gettimeofday", "sysctlbyname", "malloc"):
            with self.subTest(symbol=symbol):
                self.assertRegex(provider, rf"\b_?{symbol}\b")

    @unittest.skipUnless(SUPPORTED, "requires arm64 macOS")
    def test_explicit_approval(self):
        for approval in (None, "openssl-3.5.10-memory-v2"):
            with self.subTest(approval=approval):
                self.assert_refused("ALUNAN_TLS_APPROVAL", approval=approval)

    @unittest.skipUnless(SUPPORTED, "requires arm64 macOS")
    def test_other_targets(self):
        for target in ("x86_64-apple-darwin", "aarch64-unknown-linux-gnu"):
            with self.subTest(target=target):
                self.assert_refused("target", target=target)

    @unittest.skipUnless(SUPPORTED, "requires arm64 macOS")
    def test_changed_inputs(self):
        for root, changes in ((self.fixture, FIXTURE_CHANGES), (self.lib, BUILD_CHANGES)):
            for name, old, new in changes:
                path = root / name
                with self.subTest(path=name):
                    original = path.read_text()
                    self.assertIn(old, original)
                    backup = path.rename(self.work / "original")
                    try:
                        path.write_text(original.replace(old, new, 1))
                        shutil.copymode(backup, path)
                        self.assert_refused(path.name)
                    finally:
                        backup.replace(path)

    @unittest.skipUnless(SUPPORTED, "requires arm64 macOS")
    def test_changed_archive_bytes(self):
        tar = self.build / f"{RELEASE}.tar.gz"
        for path in (tar, self.lib / "libssl.a", self.lib / "libcrypto.a"):
            with self.subTest(path=path.name):
                mode = path.stat().st_mode
                path.chmod(0o600)
                with path.open("r+b", buffering=0) as archive:
                    path.chmod(mode)
                    offset = path.stat().st_size // 2
                    original = os.pread(archive.fileno(), 1, offset)
                    os.pwrite(archive.fileno(), bytes([original[0] ^ 1]), offset)
                    try:
                        self.assert_refused(path.name)
                    finally:
                        os.pwrite(archive.fileno(), original, offset)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    build_parent = Path(sys.argv.pop()).resolve()
    unittest.main()
