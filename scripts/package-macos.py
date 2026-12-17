"""Assemble and verify a local arm64 macOS compiler archive."""

import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tarfile
import tempfile


def output(*args):
    return sp.check_output(args, text=True).strip()


def notices(dest):
    dest.mkdir()
    rust = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust"
    shutil.copyfile(rust / "COPYRIGHT-library.html", dest / "rust-library.html")
    metadata = json.loads(output("cargo", "metadata", "--locked", "--format-version=1",
                                 "--filter-platform", "aarch64-apple-darwin"))
    normal = output("cargo", "tree", "--locked", "--edges", "normal", "--prefix", "none")
    packages = {tuple(line.split()[:2]) for line in normal.splitlines()}
    for package in metadata["packages"]:
        name, version = package["name"], package["version"]
        if name == "alunan" or ((name, "v" + version) not in packages and name != "z3-src"):
            continue
        src = Path(package["manifest_path"]).parent
        directory = dest / f"{name}-{version}"
        directory.mkdir()
        (directory / "crate.txt").write_text(f"{name} {version}\n{package['license']}\n")
        if name == "z3-src":
            src /= "z3"
        for pattern in ["LICENSE*", "NOTICE*", "COPYING*"]:
            for path in src.glob(pattern):
                if path.is_file():
                    shutil.copy(path, directory)
        if name == "la-arena":
            shutil.copyfile(rust / "licenses/Apache-2.0.txt", directory / "LICENSE-APACHE")


def check_output(command, args, data, expected, cwd, env):
    result = sp.run([*command, *args], input=data, capture_output=True, cwd=cwd,
                    env=env, timeout=60)
    if (result.returncode, result.stdout, result.stderr) != expected:
        raise SystemExit(f"{command} {args} failed on {len(data)} bytes, "
                         f"status {result.returncode}, stdout {len(result.stdout)} bytes, "
                         f"stderr {result.stderr[:256]!r}")


def verify(package):
    compiler = package / "bin/alunan"
    pilot = package / "examples/grep.alu"
    env = dict(HOME=str(package.parent), PATH="/nonexistent", LC_ALL="C")
    sp.run([compiler, "check", pilot], cwd=package, env=env, check=True)
    native = package.parent / "grep"
    sp.run([compiler, "build", pilot, "-o", native], cwd=package,
           env=dict(env, PATH="/usr/bin:/bin"), check=True)
    commands = [[compiler, "run", pilot], [native]]
    for data in [
        b"", b"quiet\n", b"bark\nark ark\noak\n", b"bark", b"ark\r\n",
        b"ark\x00\n", b"ark\nark\n", b"ark\nbark", b"xxxxxxxarkyyyyyyy\n",
        b"ark\n\n\nark\xff\n", b"x" * 8191 + b"ark\n", b"x" * 1000000 + b"ark\n",
        b"x" * 1000000 + b"oak\n", b"x" * 2097153 + b"ark\n",
    ]:
        ref = sp.run(["/usr/bin/grep", "-a", "-F", "ark"], input=data,
                     capture_output=True, env=env)
        if ref.returncode != 1:
            ref.check_returncode()
        for command in commands:
            check_output(command, ["ark"], data, (ref.returncode, ref.stdout, ref.stderr),
                         package, env)
    for command in commands:
        usage = b"usage: grep PATTERN\n"
        invalid = b"grep: expected a nonempty pattern without a newline\n"
        for args, message in [([], usage), (["a", "b"], usage), ([""], invalid),
                              (["ark\n"], invalid)]:
            check_output(command, args, b"ark\n", (2, b"", message), package, env)
        for pattern in [b"-", b"\xff"]:
            line = pattern + b"\n"
            check_output(command, [pattern], b"abc\n" + line, (0, line, b""), package, env)


def anonymous(info):
    info.uid = info.gid = info.mtime = 0
    info.uname = info.gname = ""
    return info


def package(binary):
    if output("xcrun", "lipo", "-archs", binary) != "arm64":
        raise SystemExit("expected an arm64 executable")
    for line in output("xcrun", "otool", "-L", binary).splitlines()[1:]:
        if not line.strip().startswith(("/usr/lib/", "/System/Library/")):
            raise SystemExit(f"non-system dependency {line}")
    if os.fsencode(Path.home()) in binary.read_bytes():
        raise SystemExit("compiler contains the build user's home path")
    name = "alunan-arm64-macos"
    with tempfile.TemporaryDirectory() as work:
        root = Path(work) / name
        (root / "bin").mkdir(parents=True)
        shutil.copy(binary, root / "bin/alunan")
        files = sp.check_output(["git", "-c", "tar.umask=0022", "archive", "HEAD",
                                 "examples", "editors/vim/alunan.vim"])
        with tarfile.open(fileobj=io.BytesIO(files)) as sources:
            if hasattr(tarfile, "data_filter"):
                sources.extraction_filter = tarfile.data_filter
            sources.extractall(root, members=(entry for entry in sources if entry.isfile()))
        shutil.copy("scripts/macos-toolchain.txt", root)
        shutil.copyfile("scripts/installed.md", root / "README.md")
        notices(root / "notices")
        archive = Path("target") / f"{name}.tar.gz"
        with tempfile.TemporaryDirectory(dir=archive.parent) as stage:
            candidate = Path(stage) / archive.name
            with gzip.GzipFile(candidate, "wb", mtime=0) as compressed:
                with tarfile.open(fileobj=compressed, mode="w") as tar:
                    tar.add(root, arcname=name, filter=anonymous)
            extracted = Path(work) / "test install"
            extracted.mkdir()
            sp.run(["tar", "-xzf", candidate, "-C", extracted], check=True)
            verify(extracted / name)
            candidate.replace(archive)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n")
        print(archive, archive.stat().st_size, "bytes", digest)


if __name__ == "__main__":
    package(Path(sys.argv[1]).resolve())
