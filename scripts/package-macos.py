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

LLVM_TOOLS = ("alunan-opt", "mlir-translate", "llvm-link", "opt", "llc")


def output(*args):
    return sp.check_output(args, text=True).strip()


def llvm_notices(src, dest):
    dest.mkdir()
    support = src / "llvm/lib/Support"
    shutil.copyfile(src / "llvm/LICENSE.TXT", dest / "LICENSE-LLVM")
    shutil.copyfile(src / "mlir/LICENSE.TXT", dest / "LICENSE-MLIR")
    shutil.copyfile(src / "third-party/boost-math/LICENSE", dest / "LICENSE-Boost")
    shutil.copyfile(support / "BLAKE3/LICENSE", dest / "LICENSE-BLAKE3")
    shutil.copy(support / "COPYRIGHT.regex", dest)
    # These LLVM files carry their third-party notices in the source header.
    for name in ("regcomp.c", "regstrlcpy.c", "xxhash.cpp", "MD5.cpp", "ConvertUTF.cpp",
                 "UnicodeNameToCodepointGenerated.cpp"):
        source = (support / name).read_text()
        end = source.index("*/", source.index("Copyright")) + 2
        (dest / f"{name}.txt").write_text(source[:end] + "\n")


def notices(dest):
    dest.mkdir()
    llvm_notices(Path(os.environ["LLVM_SOURCE_DIR"]), dest / "llvm-project")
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
        if not any(directory.glob("LICENSE*")):
            if "Apache-2.0" not in package["license"].replace("/", " OR ").split(" OR "):
                raise SystemExit(f"missing license for {name} {version}")
            shutil.copyfile(rust / "licenses/Apache-2.0.txt", directory / "LICENSE-APACHE")


def check_output(command, args, data, expected, cwd, env):
    result = sp.run([*command, *args], input=data, capture_output=True, cwd=cwd,
                    env=env, timeout=60)
    if (result.returncode, result.stdout, result.stderr) != expected:
        raise SystemExit(f"{command} {args} failed on {len(data)} bytes, "
                         f"status {result.returncode}, stdout {len(result.stdout)} bytes, "
                         f"stderr {result.stderr[:256]!r}")


def verify(package):
    package = package.resolve()
    compiler = package / "bin/alunan"
    pilot = package / "examples/grep.alu"
    env = dict(HOME=str(package.parent), PATH="/nonexistent", LC_ALL="C")
    sp.run([compiler, "check", pilot], cwd=package, env=env, check=True)
    # Exercise the same indirection as ~/.local/bin/alunan after an upgrade.
    link = package.parent / ".local/bin/alunan"
    link.parent.mkdir(parents=True)
    link.symlink_to(compiler)
    compiler = link
    native = package.parent / "grep"
    build = sp.run([compiler, "build", pilot, "-o", native, "--trace"], cwd=package.parent,
                   env=dict(env, PATH="/usr/bin:/bin"), stderr=sp.PIPE, text=True)
    if build.returncode:
        raise SystemExit(build.stderr)
    for tool in LLVM_TOOLS:
        path = package / "libexec/alunan" / tool
        if str(path) not in build.stderr:
            raise SystemExit(f"build did not use {path}\n{build.stderr}")
    check_binary(native)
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


def check_binary(binary):
    if output("/usr/bin/xcrun", "lipo", "-archs", binary) != "arm64":
        raise SystemExit(f"{binary}: expected an arm64 executable")
    for line in output("/usr/bin/xcrun", "otool", "-L", binary).splitlines()[1:]:
        if not line.strip().startswith(("/usr/lib/", "/System/Library/")):
            raise SystemExit(f"{binary}: non-system dependency {line}")
    data = binary.read_bytes()
    if os.fsencode(Path.home()) in data or b"/nix/store/" in data:
        raise SystemExit(f"{binary}: contains a build user's home or Nix store path")


def install_tools(dest):
    dest.mkdir(parents=True)
    versions = Path("scripts/macos-toolchain.txt").read_text().splitlines()
    expected, = [line for line in versions if line.startswith("LLVM version ")]
    for tool in LLVM_TOOLS:
        src = shutil.which(tool)
        if not src:
            raise SystemExit(f"missing {tool} on PATH")
        binary = dest / tool
        shutil.copy(src, binary)
        check_binary(binary)
        version = output(binary, "--version")
        if expected not in map(str.strip, version.splitlines()):
            raise SystemExit(f"{tool}: expected {expected}, got {version}")


def package(binary):
    check_binary(binary)
    name = "alunan-arm64-macos"
    with tempfile.TemporaryDirectory() as work:
        root = Path(work) / name
        (root / "bin").mkdir(parents=True)
        shutil.copy(binary, root / "bin/alunan")
        install_tools(root / "libexec/alunan")
        for license in ("LICENSE-MIT", "LICENSE-APACHE"):
            shutil.copy(license, root)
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
        archive.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=archive.parent) as stage:
            candidate = Path(stage) / archive.name
            with gzip.GzipFile(candidate, "wb", compresslevel=6, mtime=0) as compressed:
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
