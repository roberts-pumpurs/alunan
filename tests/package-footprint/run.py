"""Run on arm64 macOS with ALUNAN=/absolute/compiler python3 -B tests/package-footprint/run.py."""

import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CLIENT = ROOT / "tests/conformance/modules/client"
RELEASES = {"0.1.0": b"cmVhZA==", "0.2.0": b"dmlldw=="}
PROFILE = """
(version 1)
(allow default)
(deny network*)
(deny file-read* (subpath (param "CHECKOUT")))
(deny file-write*)
(allow file-write* (subpath (param "WORK")) (literal "/dev/null"))
"""


def run(home, cwd, *args, tools=False, status=0, error=b""):
    env = dict(HOME=home, TMPDIR=home, XDG_CACHE_HOME=home, LC_ALL="C",
               CLANG_MODULE_CACHE_PATH=home / "clang", XCRUN_NO_CACHE="1",
               PATH="/usr/bin:/bin" if tools else "/nonexistent")
    command = ["/usr/bin/sandbox-exec", "-D", f"CHECKOUT={ROOT}", "-D", f"WORK={home.parent}",
               "-p", PROFILE, *args]
    result = subprocess.run(command, cwd=cwd, env=env, input=b"", capture_output=True, timeout=120)
    matched = error in result.stderr if error else not result.stderr
    if result.returncode != status or not matched or (status and result.stdout):
        raise AssertionError((args, result.returncode, result.stdout, result.stderr))
    return result.stdout


def copy_package(source, dest):
    shutil.copytree(source / "src", dest / "src")
    shutil.copyfile(source / "alunan.toml", dest / "alunan.toml")


def index(home, kit, action, *args, **expected):
    return run(home, kit, sys.executable, "-B", "index.py", action, "index", *args, **expected)


def prepare(work, compiler):
    kit = work / "kit"
    (kit / "bin").mkdir(parents=True)
    shutil.copy(compiler, kit / "bin/alunan")
    shutil.copyfile(ROOT / "scripts/package-index/index.py", kit / "index.py")
    home = work / "publisher"
    home.mkdir()
    for version in RELEASES:
        app = home / version
        copy_package(CLIENT, app)
        manifest = app / "alunan.toml"
        manifest.write_text(manifest.read_text().replace(
            'path = "roles"', 'path = "vendor/roles", vendored = true'
        ))
        vendor = app / "vendor"
        roles = vendor / "roles"
        copy_package(CLIENT / "roles", roles)
        manifest = roles / "alunan.toml"
        siblings = manifest.read_text().replace("../../../../../examples/", "../")
        manifest.write_text(siblings.replace("0.1.0", version))
        if version == "0.2.0":
            library = roles / "src/lib.alu"
            library.write_bytes(library.read_bytes().replace(b'b"read"', b'b"view"'))
        for name in ("base64", "issue-auth"):
            copy_package(ROOT / "examples" / name, vendor / name)
        for package in sorted(vendor.iterdir()):
            index(home, kit, "publish", package)
        run(home, app, kit / "bin/alunan", "check")
        run(home, app, kit / "bin/alunan", "check", "--locked")
        dest = kit / version
        copy_package(app, dest)
        shutil.copyfile(app / "alunan.lock", dest / "alunan.lock")
        (dest / "receipt.json").write_bytes(index(home, kit, "review", app))

    archive = work / "offline.tar"
    with tarfile.open(archive, "w") as tar:
        tar.add(kit, arcname="installation")
    shutil.rmtree(home)
    shutil.rmtree(kit)
    with tarfile.open(archive) as tar:
        tar.extractall(work, filter="data")
    archive.unlink()
    return work / "installation"


def restore(work, kit):
    home = work / "installer"
    home.mkdir()
    old = kit / "0.1.0"
    new = kit / "0.2.0"
    archive = kit / "index/base64/0.1.0.json"
    saved = archive.read_bytes()
    archive.unlink()
    index(home, kit, "restore", old, old / "receipt.json", status=1, error=b"base64/0.1.0.json")
    archive.write_bytes(saved)
    index(home, kit, "restore", new, old / "receipt.json", status=1, error=b"receipt does not match")
    print("Restore rejected a missing Base64 archive and the old receipt for the upgrade.")
    for version in RELEASES:
        app = kit / version
        index(home, kit, "restore", app, app / "receipt.json")
    shutil.rmtree(kit / "index")
    (kit / "index.py").unlink()
    shutil.rmtree(home)
    return kit.rename(work / "relocated installation")


def missing_inputs(home, compiler, app):
    lock = app / "alunan.lock"
    original = lock.read_bytes()
    lock.unlink()
    run(home, app, compiler, "check", "--locked", status=2, error=b"alunan.lock is missing")
    if lock.exists():
        raise AssertionError("--locked created a missing lock")
    lock.write_bytes(original)
    codec = app / "vendor/base64"
    missing = codec.rename(home / "base64")
    run(home, app, compiler, "check", "--locked", status=2, error=b"vendor/base64:")
    missing.rename(codec)
    if lock.read_bytes() != original:
        raise AssertionError("Missing package changed the lock")
    print("Locked checks rejected a missing lock and a missing vendored Base64 package separately.")


def verify(work, install):
    home = work / "builder"
    home.mkdir()
    compiler = install / "bin/alunan"
    print(f"Installed compiler: {compiler.stat().st_size} bytes")
    missing_inputs(home, compiler, install / "0.1.0")
    developer = Path(run(home, work, "/usr/bin/xcode-select", "-p").decode().strip())
    xcode = developer / "Toolchains/XcodeDefault.xctoolchain"
    otool = (xcode if xcode.is_dir() else developer) / "usr/bin/otool"
    for version, expected in RELEASES.items():
        app = install / version
        lock = app / "alunan.lock"
        original = lock.read_bytes()
        run(home, app, compiler, "check", "--locked")
        for value in RELEASES.values():
            run(home, app, compiler, "run", "--locked", "--bin", "compare", "--", value,
                status=0 if value == expected else 1)
        plan = run(home, app, compiler, "explain", "--host", "--locked", "--bin", "client").splitlines()
        requests = [line.partition(b" at ")[0].split()[-1] for line in plan if line.startswith(b"request ")]
        bindings = [line.split()[1:4] for line in plan if line.startswith(b"binding ")]
        if requests != [b"Stdout.line"] or bindings != [[b"Stdout.line", b"inherited", b"stdout"]]:
            raise AssertionError((version, plan))
        print(f"roles {version}: only Stdout.line through inherited stdout")
        native = work / f"client-{version}"
        run(home, app, compiler, "build", "--backend", "c", "--locked", "--bin", "client", "-o", native, tools=True)
        if lock.read_bytes() != original:
            raise AssertionError(f"Locked commands changed {lock}")
        size = sum(p.stat().st_size for p in (app / "vendor").rglob("*") if p.is_file())
        print(f"roles {version}: {size} vendored bytes, {native.stat().st_size} native bytes")
        print(run(home, work, otool, "-L", native).decode().rstrip())

    shutil.rmtree(install)
    shutil.rmtree(home)
    home = work / "runtime"
    home.mkdir()
    for version, expected in RELEASES.items():
        output = run(home, home, work / f"client-{version}")
        if output != expected + b"\n":
            raise AssertionError((version, output, expected))
        print(f"roles {version}: interpreter matched {expected!r}, standalone client printed {output!r}")


if __name__ == "__main__":
    compiler = Path(os.environ.get("ALUNAN", ""))
    if not compiler.is_absolute():
        raise SystemExit("Set ALUNAN to the absolute path of the compiler")
    if (sys.platform, os.uname().machine) != ("darwin", "arm64"):
        raise SystemExit("Expected arm64 macOS")
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        work = Path(tmp)
        kit = prepare(work, compiler)
        install = restore(work, kit)
        verify(work, install)
