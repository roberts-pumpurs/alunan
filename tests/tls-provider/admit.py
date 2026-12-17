"""Check the current ADR 0523 inputs and isolated C link. Never run the client."""

import os
import sys

# Exclude sibling Python modules and PYTHONPATH before loading the checker.
if __name__ == "__main__" and not sys.flags.isolated:
    os.execv(sys.executable, [sys.executable, "-IBS", *sys.argv])

import hashlib
import io
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile


FIXTURE = Path(__file__).resolve().parent
RELEASE = "openssl-3.5.10"
TARGET = "aarch64-apple-darwin"
APPROVAL = "openssl-3.5.10-memory-v1"
PINS = "dea46570fcd6e8aed30b9256fabf325b288fea51298b655c34b415ab6baeaa3d"
XCODE = Path("/Applications/Xcode.app/Contents/Developer")
TOOLS = XCODE / "Toolchains/XcodeDefault.xctoolchain/usr"
SDK = XCODE / "Platforms/MacOSX.platform/Developer/SDKs/MacOSX27.2.sdk"
ROOTS = ("_start", "_step", "_end_input", "_release")


def read(path):
    if not path.is_file():
        raise ValueError(f"expected a regular file at {path}")
    return path.read_bytes()


def verify(path, data, expected):
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"SHA-256 mismatch for {path}")


def stage(work, name, data):
    dest = work / name
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(data)


def check_sources(build, release, pins, work):
    # The verified tar supplies the original sources. The table overrides
    # the six patched files and adds the generated files.
    with tarfile.open(fileobj=io.BytesIO(release), mode="r:gz") as archive:
        for member in archive:
            if not member.isfile():
                continue
            _, name = member.name.split("/", 1)
            if "build/" + name in pins:
                continue
            if name.split("/")[0] not in {
                "Configure", "VERSION.dat", "build.info", "Configurations",
                "crypto", "engines", "external", "include", "providers", "ssl", "util",
            }:
                continue
            data = archive.extractfile(member).read()
            if read(build / name) != data:
                raise ValueError(f"{name} differs from {RELEASE}.tar.gz")
            if name.startswith("include/"):
                stage(work / "build", name, data)

    for path in (build / "include").rglob("*"):
        if not (work / "build" / path.relative_to(build)).exists():
            raise ValueError(f"unexpected include path {path}")


def check_config(build, pins):
    # Configure emits the same dependency names in a different order each run.
    makefile = build / "Makefile"
    before, marker, tail = read(makefile).partition(b"\nDEPS=")
    deps, separator, after = tail.partition(b"\n\n")
    names = deps.replace(b" \\\n     ", b" ").split(b" ")
    normalized = before + marker + b" ".join(sorted(names)) + separator + after
    verify(makefile, normalized, pins.pop("build/Makefile"))

    # A copied build retains the original directory in both Perl files.
    # Compare all other bytes and never evaluate the files.
    config = read(build / "configdata.pm")
    match = re.search(rb"use lib '(/[^'\n]+/openssl-3\.5\.10)/util/perl';", config)
    if not match:
        raise ValueError("missing build path in configdata.pm")
    for name, data in [
        ("configdata.pm", config),
        ("builddata.pm", read(build / "builddata.pm")),
    ]:
        normalized = data.replace(match[1], b"@BUILD@")
        verify(build / name, normalized, pins.pop("build/" + name))


def check_inputs(parent, work):
    build = parent / RELEASE
    roots = {
        "fixture": FIXTURE, "build": build,
        "host": Path("/"), "bin": TOOLS / "bin",
        "resource": TOOLS / "lib/clang/21/include", "sdk": SDK,
    }
    table = FIXTURE / "admission-inputs.sha256"
    contents = read(table)
    verify(table, contents, PINS)
    pins = {}
    for line in contents.decode().splitlines():
        digest, key = line.split("  ")
        pins[key] = digest

    tar = parent / (RELEASE + ".tar.gz")
    release = read(tar)
    verify(tar, release, pins.pop("parent/" + tar.name))
    check_config(build, pins)
    for key, digest in pins.items():
        group, name = key.split("/", 1)
        path = roots[group] / name
        data = read(path)
        verify(path, data, digest)
        if key.startswith(("sdk/", "resource/", "build/include/")) or name in (
            "client.c", "client.h", "memory-client.imports", "libssl.a", "libcrypto.a",
        ):
            stage(work, key, data)

    check_sources(build, release, pins, work)


def check_link(work):
    def run(tool, *args):
        return subprocess.run(
            [TOOLS / "bin" / tool, *args], cwd=work, check=True,
            env={"HOME": str(work), "TMPDIR": str(work), "LC_ALL": "C"},
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        ).stdout

    (work / "main.c").write_text("int main(void) { return 0; }\n")
    run("clang", "--no-default-config", "-arch", "arm64", "-O2",
        "-isysroot", work / "sdk", "-nostdinc", "-Ibuild/include",
        "-isystem", "resource", "-isystem", "sdk/usr/include",
        "-c", "fixture/client.c", "main.c")
    keep = [arg for symbol in ROOTS for arg in ("-u", symbol)]
    run("ld", "-arch", "arm64", "-platform_version", "macos", "27.0", "27.2",
        "-dead_strip", *keep, "main.o", "client.o", "build/libssl.a",
        "build/libcrypto.a", "sdk/usr/lib/libSystem.tbd", "-o", "client")

    defined = run("llvm-nm", "-gUj", "client").decode().splitlines()
    for symbol in ROOTS:
        if symbol not in defined:
            raise ValueError(f"client link lost {symbol}")
    output = run("llvm-objdump", "--macho", "--dylibs-used", "client").decode()
    libraries = [line.split()[0] for line in output.splitlines()[1:] if line.strip()]
    if libraries != ["/usr/lib/libSystem.B.dylib"]:
        raise ValueError(f"unexpected client libraries in {libraries}")
    imports = run("llvm-nm", "-guj", "client")
    if imports != (work / "fixture/memory-client.imports").read_bytes():
        raise ValueError("client imports differ from memory-client.imports")
    return len(imports.splitlines())


def main():
    if len(sys.argv) != 3:
        raise ValueError("usage: python3 -B tests/tls-provider/admit.py BUILD_PARENT TARGET")
    if sys.argv[2] != TARGET:
        raise ValueError(f"unsupported target {sys.argv[2]!r}, expected {TARGET}")
    if sys.platform != "darwin" or os.uname().machine != "arm64":
        raise ValueError(f"{TARGET} requires a Darwin arm64 host")
    if os.environ.get("ALUNAN_TLS_APPROVAL") != APPROVAL:
        raise ValueError(f"requires ALUNAN_TLS_APPROVAL={APPROVAL}")

    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        check_inputs(Path(sys.argv[1]), work)
        count = check_link(work)
    print(f"Standalone {APPROVAL} check passed for {TARGET}. "
          f"The C link has {count} reviewed direct imports from libSystem only.")
    print("Provider authority includes OS entropy via CCRandomGenerateBytes, internal "
          "clocks via time and gettimeofday, CPU queries via sysctlbyname, "
          "malloc and other memory operations, pthread state and synchronization, "
          "process identity, execution contexts, cleanup and abort.")
    print("The caller supplies certificate verification time separately. "
          "No Rust entropy grant authorizes this provider. "
          "This check establishes neither build provenance nor compiler admission.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"TLS provider check failed: {error}")
