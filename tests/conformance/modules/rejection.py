"""Check imports and locked package identities from the issue-auth caller."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
EXAMPLES = HERE.parents[2] / "examples"


def rejections(alunan):
    if not os.path.isabs(alunan):
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    with tempfile.TemporaryDirectory(dir=HERE) as work:
        env = dict(os.environ, HOME=work, TMPDIR=work, XDG_CACHE_HOME=work,
                   CLANG_MODULE_CACHE_PATH=f"{work}/clang", XCRUN_NO_CACHE="1",
                   ZIG_GLOBAL_CACHE_DIR=f"{work}/zig", ZIG_LOCAL_CACHE_DIR=f"{work}/local")
        auth = Path(work) / "issue-auth"
        codec = Path(work) / "base64"
        caller = auth / "tests/caller"
        for package in (auth, codec):
            shutil.copytree(EXAMPLES / package.name / "src", package / "src")
            shutil.copyfile(EXAMPLES / package.name / "alunan.toml", package / "alunan.toml")
        shutil.copytree(EXAMPLES / "issue-auth/tests/caller", caller)
        main = caller / "src/main.alu"
        lock = caller / "alunan.lock"
        original = lock.read_bytes()

        def check(*, error=None, stderr="", locked=True):
            flags = ["--locked"] if locked else []
            result = subprocess.run([alunan, "check", "--json", *flags], cwd=caller, env=env,
                                    input=b"", capture_output=True, timeout=120)
            status = 2 if stderr else 1 if error else 0
            if result.returncode != status or result.stderr != stderr.encode():
                raise AssertionError((status, stderr, result))
            if stderr:
                if result.stdout:
                    raise AssertionError(result)
                return
            diagnostics = []
            if error:
                start, token, message = error
                diagnostics.append(dict(path=str(main), start=start, end=start + len(token),
                                        message=message, related=[]))
            report = json.loads(result.stdout)
            if report != {"version": 1, "diagnostics": diagnostics}:
                raise AssertionError((diagnostics, report))

        source = "// café\n".encode() + main.read_bytes()
        main.write_bytes(source)
        check()

        library = auth / "src/lib.alu"
        public = library.read_bytes()
        library.write_bytes(public.replace(b"pub fn authorize", b"fn authorize"))
        check(error=(source.index(b"authorize"), b"authorize",
                     f"private item authorize in {library}"))
        library.write_bytes(public)

        transitive = source.replace(b"use issue_auth", b"use base64_codec::base64;\nuse issue_auth")
        main.write_bytes(transitive)
        check(error=(transitive.index(b"base64;"), b"base64", "unresolved name base64_codec"))
        main.write_bytes(source)

        manifest = auth / "alunan.toml"
        declared = manifest.read_bytes()
        manifest.write_bytes(declared.replace(b'package = "base64"', b'package = "base64_codec"'))
        dependency = codec / "alunan.toml"
        check(stderr=f"{caller}/alunan.toml: dependencies.issue_auth\n"
                     f"{manifest}: dependencies.base64_codec\n"
                     f"{dependency}: expected base64_codec, found base64\n")
        manifest.write_bytes(declared)
        check()

        old, new = b'version = "0.1.0"', b'version = "0.1.1"'
        dependency.write_bytes(dependency.read_bytes().replace(old, new))
        check(stderr=f"{lock} is missing or stale under --locked\n")
        if lock.read_bytes() != original:
            raise AssertionError("--locked changed the caller lock")
        check(locked=False)
        name = b'name = "base64"\n'
        updated = original.replace(name + old, name + new)
        if updated == original or lock.read_bytes() != updated:
            raise AssertionError(("expected only the base64 version to change", lock.read_bytes()))
        check()
    print("issue-auth caller rejected both imports, a wrong package name and a stale lock")


if __name__ == "__main__":
    rejections(os.environ.get("ALUNAN", ""))
