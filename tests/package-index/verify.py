"""Review the caller upgrade, restore its pinned sources and build without the index."""

import difflib
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
BASE64 = ROOT / "examples/base64"
AUTH = ROOT / "examples/issue-auth"
INDEX = (sys.executable, "-B", ROOT / "scripts/package-index/index.py")


def run(cwd, *args, reject=False):
    result = subprocess.run(args, cwd=cwd, text=True, capture_output=True, check=False)
    if result.returncode < 0 or bool(result.returncode) != reject:
        raise AssertionError((args, result.returncode, result.stdout, result.stderr))
    return result.stderr if reject else result.stdout


def copy_package(source, dest):
    shutil.copytree(source / "src", dest / "src")
    shutil.copyfile(source / "alunan.toml", dest / "alunan.toml")


def caller(compiler, app, example):
    copy_package(example / "tests/caller", app)
    copy_package(BASE64, app / "vendor/old")
    manifest = app / "alunan.toml"
    deps = 'base64 = { path = "vendor/old", vendored = true }\n'
    if example == AUTH:
        deps += 'issue_auth = { path = "vendor/issue-auth", vendored = true }\n'
        copy_package(AUTH, app / "vendor/issue-auth")
        copy_package(BASE64, app / "vendor/base64")
        version = app / "vendor/base64/alunan.toml"
        version.write_text(version.read_text().replace("0.1.0", "0.2.0"))
    header = manifest.read_text().partition("[dependencies]")[0]
    manifest.write_text(header + "[dependencies]\n" + deps)
    run(app, compiler, "check")
    run(app, compiler, "check", "--locked")
    report = run(app, compiler, "explain", "--host", "--locked")
    return [
        line.replace(f"{app}/", "") for line in report.splitlines(True)
        if line.startswith(("request ", "binding "))
    ]


def show_upgrade(before, after, old_requests, new_requests):
    assert not old_requests
    for operation in ("Entropy.fill", "MonoNow.now"):
        assert any(operation in line for line in new_requests), new_requests

    def diff(name, old, new):
        sys.stdout.writelines(difflib.unified_diff(
            old, new, f"current/{name}", f"proposed/{name}", n=8
        ))

    diff("host", old_requests, new_requests)
    for name in ("alunan.lock", "src/main.alu"):
        diff(name, (before / name).read_text().splitlines(True),
             (after / name).read_text().splitlines(True))
    sys.stdout.flush()


def files(tree):
    return {p.relative_to(tree): p.read_bytes() for p in tree.rglob("*") if p.is_file()}


def review(index, app):
    original = files(app)
    receipt = run(app, *INDEX, "review", index, app)
    assert receipt == run(app, *INDEX, "review", index, app)
    assert files(app) == original
    lock = (app / "alunan.lock").read_bytes()
    reviewed = json.loads(receipt)
    assert reviewed["version"] == 1
    assert reviewed["lock_sha256"] == hashlib.sha256(lock).hexdigest()
    packages = []
    for package in tomllib.loads(lock.decode())["package"]:
        if package["source"] == ".":
            assert reviewed["root"] == package
            continue
        archive = index / package["name"] / (package["version"] + ".json")
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        packages.append(dict(package, sha256=digest))
    assert reviewed["packages"] == packages
    return receipt


def restore(index, trusted, app, receipt, previous):
    command = (*INDEX, "restore", index, app)

    def refused(proof=receipt):
        original = files(app)
        run(app, *command, proof, reject=True)
        assert files(app) == original and not (app / "vendor").exists()

    refused(previous)
    extra = trusted / "vendor/base64/src/unexpected.alu"
    extra.write_text("fn unexpected() -> Int { 0 }\n")
    run(trusted, *INDEX, "review", index, trusted, reject=True)
    extra.unlink()

    archive = index / "base64/0.2.0.json"
    saved = archive.read_bytes()
    shutil.copyfile(index / "base64/0.1.0.json", archive)
    run(trusted, *INDEX, "review", index, trusted, reject=True)
    archive.write_bytes(saved + b"\n")
    refused()
    archive.unlink()
    refused()
    archive.write_bytes(saved)

    lock = app / "alunan.lock"
    original = lock.read_text()
    source = 'source = "vendor/base64"'
    entries = original.split("[[package]]")
    for changed in (
        original.replace(source, 'source = "vendor/unexpected"'),
        "[[package]]".join(entry for entry in entries if source not in entry),
    ):
        lock.write_text(changed)
        refused()
        (trusted / "alunan.lock").write_text(changed)
        run(trusted, *INDEX, "review", index, trusted, reject=True)
    (trusted / "alunan.lock").write_text(original)
    lock.write_text(original)

    copy_package(trusted / "vendor/old", app / "vendor/old")
    partial = files(app)
    run(app, *command, receipt, reject=True)
    assert files(app) == partial
    shutil.rmtree(app / "vendor")
    run(app, *command, receipt)
    assert files(app) == files(trusted)


def offline(compiler, app):
    run(app, compiler, "check", "--locked")
    run(app, compiler, "build", "--locked", "-o", "caller")
    run(app, app / "caller", "live")
    main = app / "src/main.alu"
    source = main.read_text()
    for deny, keep in (("Entropy", "MonoNow"), ("MonoNow", "Entropy")):
        main.write_text(source.replace("needs Entropy, MonoNow", f"needs {keep}"))
        error = run(app, compiler, "build", "--locked", "-o", "invalid", reject=True)
        assert f"issue requires {deny}" in error and not (app / "invalid").exists(), error
    main.write_text(source)


def main(compiler):
    with TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        os.environ.update(
            HOME=tmp, TMPDIR=tmp, XDG_CACHE_HOME=tmp, CLANG_MODULE_CACHE_PATH=tmp + "/modules"
        )
        before, after = work / "current", work / "proposed"
        old_requests = caller(compiler, before, BASE64)
        new_requests = caller(compiler, after, AUTH)
        index = work / "index"
        index.mkdir()
        for package in sorted((after / "vendor").iterdir()):
            run(work, *INDEX, "publish", index, package)
        assert run(work, *INDEX, "versions", index, "base64").splitlines() == ["0.1.0", "0.2.0"]
        published = files(index)
        conflict = work / "conflict"
        copy_package(BASE64, conflict)
        source = conflict / "src/lib.alu"
        source.write_text(source.read_text() + "\n")
        run(work, *INDEX, "publish", index, conflict, reject=True)
        assert files(index) == published

        previous = work / "previous.json"
        previous.write_text(review(index, before))
        receipt = work / "receipt.json"
        receipt.write_text(review(index, after))
        assert files(index) == published
        show_upgrade(before, after, old_requests, new_requests)
        app = work / "clean"
        copy_package(after, app)
        shutil.copyfile(after / "alunan.lock", app / "alunan.lock")
        run(app, compiler, "check", "--locked", reject=True)
        restore(index, after, app, receipt, previous)
        moved = app.rename(work / "relocated")
        for directory in (before, after, index):
            shutil.rmtree(directory)
        offline(compiler, moved)
        print("The restored caller ran offline. The compiler refused each missing grant.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
