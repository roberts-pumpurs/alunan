"""Run ALUNAN=/path/to/alunan python3 -B scripts/mlir/scalar/test_stdio.py."""

import os
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
import unittest
from pathlib import Path

import stdio
from bench_stdio import build_c, build_compiler


def run(cmd, args, data, **options):
    proc = sp.run(
        [*cmd, *args], input=data, stderr=sp.PIPE, timeout=30, check=False, **options
    )
    return proc.returncode, proc.stdout, proc.stderr


class Standalone(unittest.TestCase):
    def test_unsupported_host_operation(self):
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "write.alu"
            source.write_text("""use std::io::Stdout;
fn main() -> Int needs Stdout {
    discard Stdout.write(b"hello");
    0
}
""")
            with self.assertRaisesRegex(ValueError, "unsupported host request"):
                stdio.build(source, Path(work) / "out")

    def test_bounds_checked_before_lowering(self):
        with tempfile.TemporaryDirectory() as work:
            source = Path(work) / "invalid.alu"
            source.write_text(
                Path("examples/grep.alu").read_text().replace("argv[1]", "argv[2]")
            )
            out = Path(work) / "out"
            proc = sp.run(
                [sys.executable, "-B", stdio.__file__, source, out],
                capture_output=True,
                check=False,
            )
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn(b"cannot prove", proc.stderr)
            self.assertFalse((out / "program.mlir").exists())


class Examples(unittest.TestCase):
    def binaries(self, source, out):
        return [build_c(source, out / "c")], [stdio.build(source, out / "mlir")]

    def test_streams(self):
        for name in ("grep", "stream", "line", "capture"):
            source = Path(f"examples/{name}.alu")
            with tempfile.TemporaryDirectory() as work, self.subTest(name=name):
                c, mlir = self.binaries(source, Path(work) / name)
                interpreter = [os.environ["ALUNAN"], "run", source, "--"]
                for args, data in [
                    ([], b""),
                    ([b"a", b"b"], b""),
                    ([b""], b""),
                    ([b"a\n"], b""),
                    ([b"ark"], b""),
                    ([b"ark"], b"quiet\n"),
                    ([b"ark"], b"bark\nark ark\noak\n"),
                    ([b"ark"], b"ark\r\nark\0\n\nark\xff\nbark"),
                    ([b"\xff"], b"\x80\xff\n"),
                ]:
                    with self.subTest(args=args, data=data):
                        expected = run(c, args, data, stdout=sp.PIPE)
                        self.assertIn(expected[0], (0, 1, 2))
                        self.assertEqual(
                            run(mlir, args, data, stdout=sp.PIPE), expected
                        )
                        if name in ("grep", "stream"):
                            result = run(
                                interpreter,
                                args,
                                data,
                                stdout=sp.PIPE,
                                env=dict(os.environ, PATH=""),
                            )
                            self.assertEqual(result, expected)
                for n in (8188, 8189, 8191, 8192, 2_097_153):
                    data = b"x" * n + b"ark\nother\nark"
                    with self.subTest(prefix=n):
                        if name == "capture":
                            expected = (
                                (2, b"", b"write failed\n")
                                if n >= 8189
                                else (0, b"", b"")
                            )
                        else:
                            expected = (0, b"x" * n + b"ark\nark\n", b"")
                        for cmd in (c, mlir):
                            self.assertEqual(
                                run(cmd, [b"ark"], data, stdout=sp.PIPE), expected
                            )
                for cmd in (c, mlir):
                    with open(os.devnull, "wb") as write_only:
                        actual = run(
                            cmd, [b"ark"], None, stdin=write_only, stdout=sp.PIPE
                        )
                        self.assertEqual(
                            actual,
                            (
                                2,
                                b"",
                                b"grep: read failed\n"
                                if name == "grep"
                                else b"read failed\n",
                            ),
                        )
                    if name != "capture":
                        with open(os.devnull, "rb") as read_only:
                            actual = run(cmd, [b"ark"], b"ark\n", stdout=read_only)
                            self.assertEqual(
                                actual,
                                (
                                    2,
                                    None,
                                    b"grep: write failed\n"
                                    if name == "grep"
                                    else b"write failed\n",
                                ),
                            )

    def test_scheduler(self):
        package = Path("examples/task-graph")
        cases = runpy.run_path(str(package / "verify.py"))["cases"]
        with tempfile.TemporaryDirectory() as work:
            engines = self.binaries(package / "tests/caller", Path(work) / "scheduler")
            for data, events, status in cases():
                with self.subTest(data=data, events=events):
                    for cmd in engines:
                        result = run(cmd, [data, *events], b"", stdout=sp.PIPE)
                        self.assertEqual(result, (status, b"", b""))

    def test_packages(self):
        for name, cases in [
            ("byte-fields", [([], 0)]),
            ("handshake-digest", [([], 0)]),
            ("base64", [([], 0)]),
            (
                "search-filters",
                [
                    ([], 2),
                    ([b"a.alu", b"file", b"*.alu"], 0),
                    ([b"src/\xff.alu", b"file", b"?.alu"], 0),
                    ([b"src/\xfe.alu", b"file", b"\xff.alu"], 1),
                    ([b"src/\xff.alu", b"file", b"*.alu", b"src", b"\xff.alu"], 1),
                    ([b"src/x", b"file", b"[ab]"], 2),
                    ([b"src/x", b"file", b"", b"", b"[ab]\n!x"], 2),
                    ([b"a" * 64, b"file", b"*a" * 32 + b"b"], 1),
                ],
            ),
        ]:
            source = Path("examples") / name / "tests/caller"
            with tempfile.TemporaryDirectory() as work, self.subTest(name=name):
                c, mlir = self.binaries(source, Path(work) / name)
                for args, status in cases:
                    with self.subTest(args=args):
                        for cmd in (c, mlir):
                            self.assertEqual(
                                run(cmd, args, b"", stdout=sp.PIPE), (status, b"", b"")
                            )


class Compiler(Examples):
    backend = "mlir"

    def binaries(self, source, out):
        return [[build_compiler(source, out / b, b)] for b in ("c", self.backend)]

    def test_build_without_c_compiler(self):
        source = Path("scripts/mlir/scalar/fixtures/dynamic-slices.alu").resolve()
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            tools = ["llvm-link", "opt", "llc"]
            if self.backend == "mlir":
                tools.extend(["alunan-opt", "mlir-translate"])
            for name in tools:
                (root / name).symlink_to(shutil.which(name))
            # The Darwin linker and SDK queries are the only external tools
            # this build should obtain through xcrun.
            xcrun = root / "xcrun"
            xcrun.write_text("""#!/bin/sh
case "$*" in
  "--find ld"|"--sdk macosx --show-sdk-path"|"--sdk macosx --show-sdk-version")
    exec /usr/bin/xcrun "$@" ;;
  *) exit 99 ;;
esac
""")
            xcrun.chmod(0o755)
            exe = root / "scan"
            cmd = [os.environ["ALUNAN"], "build", "--backend", self.backend, source, "-o", exe]
            env = dict(os.environ, PATH=work, HOME=work, XDG_CACHE_HOME=work)
            sp.run(cmd, check=True, env=env, capture_output=True)
            for arg, expected in [(b"KEY=x:y", 3), (b"=:x", 0), (b"\xff:abc", 1)]:
                self.assertEqual(run([exe], [arg], b"", stdout=sp.PIPE), (expected, b"", b""))
            missing = "mlir-translate" if self.backend == "mlir" else "llc"
            (root / missing).unlink()
            failed = sp.run(cmd, env=env, capture_output=True)
            self.assertEqual(failed.returncode, 2)
            self.assertIn(missing.encode(), failed.stderr)
            self.assertEqual(run([exe], [b"abc=:"], b"", stdout=sp.PIPE), (3, b"", b""))

    def test_checked_offsets(self):
        with tempfile.TemporaryDirectory() as work:
            for cmd in self.binaries(Path("tests/programs/checked-offsets.alu"), Path(work)):
                self.assertEqual(
                    run(cmd, [], b"", stdout=sp.PIPE),
                    (0, b"last\nbounds\nbounds\noverflow\nbounds\nother\n", b""),
                )


class LLVM(Compiler):
    backend = "llvm"


if __name__ == "__main__":
    unittest.main()
