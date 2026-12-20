"""Compare default and selected backend builds without running the examples.

Set ALUNAN to an absolute compiler path. With no patterns, build all
tracked examples. Both builds must succeed, except for the HTTP probe
that must report the worker supervision error. Rust examples need
installed toolchains and a populated Alunan Cargo cache. Builds run offline.

    python3 scripts/mlir/examples.py --list
    python3 scripts/mlir/examples.py 'search/*' tasks/src/bin/run.alu
"""

import argparse
import os
import shlex
import shutil
import subprocess
import sys
from fnmatch import fnmatchcase
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import NamedTuple

import tomllib

ROOT = Path(__file__).resolve().parents[2]
EXAMPLES = ROOT / "examples"
ARM = ("--target", "thumbv6m-none-eabi")


class Target(NamedTuple):
    source: Path
    cwd: Path
    args: tuple[str, ...]
    rejection: str = ""


def targets(files):
    for source in files:
        if source.suffix != ".alu":
            continue
        # Match binaries() in src/adr_0068_packages.rs.
        if source.match("src/main.alu"):
            package = source.parents[1]
            manifest = tomllib.loads((EXAMPLES / package / "alunan.toml").read_text())
            name = manifest["package"]["name"]
        elif source.match("src/bin/*.alu"):
            package = source.parents[2]
            name = source.stem
        elif source.match("src/bin/*/main.alu"):
            package = source.parents[3]
            name = source.parent.name
        elif source.parent == Path(".") or source == Path("store-publication/reader/hold.alu"):
            yield Target(source, source.parent, (source.name,))
            continue
        elif source.parent == Path("weather"):
            yield Target(source, source.parent, (source.name, *ARM))
            continue
        elif source == Path("issue-http/probes/serve-tool.alu"):
            yield Target(
                source, source.parent, (source.name,), "a worker cannot supervise a child process"
            )
            continue
        else:
            continue
        flags = ARM if package == Path("weather/firmware") else ()
        yield Target(source, package, ("--locked", "--bin", name, *flags))


def build(compiler, target, backend, work, env):
    flags = ("--backend", backend) if backend != "default" else ()
    output = work / "out" / backend / target.source.with_suffix(".out")
    output.parent.mkdir(parents=True, exist_ok=True)
    command = [compiler, "build", *flags, *target.args]
    result = subprocess.run(
        [*command, "-o", output],
        cwd=work / backend / target.cwd,
        capture_output=True,
        text=True,
        check=False,
        env=env,
    )
    if target.rejection:
        if result.returncode == 2 and target.rejection in result.stderr:
            return True
        expected = f"expected rejection containing {target.rejection!r}"
    else:
        if result.returncode == 0 and output.is_file() and output.stat().st_size:
            return True
        expected = "expected a successful build and nonempty output"
    print(f"FAIL {target.source} [{backend}] exit {result.returncode}, {expected}", file=sys.stderr)
    print(shlex.join(command), file=sys.stderr)
    print(result.stdout + result.stderr, file=sys.stderr)
    return False


def compare(compiler, selected, files, work, candidate):
    for backend in ("default", candidate):
        for path in files:
            dest = work / backend / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(EXAMPLES / path, dest)

    registry = Path(".cache/alunan/cargo-v1/registry")
    if (Path.home() / registry).is_dir():
        shutil.copytree(Path.home() / registry, work / registry)
    env = dict(
        os.environ, HOME=work, XDG_CACHE_HOME=work / ".cache", TMPDIR=work, CARGO_NET_OFFLINE="true"
    )
    env.setdefault("RUSTUP_HOME", Path.home() / ".rustup")
    failures = 0
    for target in selected:
        default = build(compiler, target, "default", work, env)
        other = build(compiler, target, candidate, work, env)
        if default and other:
            print("PASS", target.source, flush=True)
        else:
            failures += 1
            rerun = shlex.join([sys.executable, __file__, "--backend", candidate, str(target.source)])
            print(f"Rerun: ALUNAN={shlex.quote(compiler)} {rerun}", file=sys.stderr)
    print(f"{len(selected)} targets, {failures} failed")
    return int(failures != 0)


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--backend", choices=("mlir", "llvm"), default="mlir")
    parser.add_argument("--list", action="store_true", help="list sources and build arguments")
    parser.add_argument(
        "patterns", nargs="*", help="source paths or quoted globs relative to examples/"
    )
    args = parser.parse_args()
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=EXAMPLES, text=True)
    files = [Path(name) for name in tracked.split("\0") if name]
    available = list(targets(files))
    matched = set()
    for pattern in args.patterns or ["*"]:
        matches = [t for t in available if fnmatchcase(str(t.source), pattern)]
        if not matches:
            parser.error(f"no examples match {pattern!r}")
        matched.update(matches)
    selected = [target for target in available if target in matched]
    if args.list:
        for target in selected:
            note = f" (must reject with {target.rejection!r})" if target.rejection else ""
            print(f"{target.source}\t{shlex.join(target.args)}{note}")
        return 0

    compiler = os.environ.get("ALUNAN", "")
    if not (os.path.isabs(compiler) and os.path.isfile(compiler) and os.access(compiler, os.X_OK)):
        parser.error("set ALUNAN to the absolute path of an executable compiler")
    out = ROOT / "target"
    out.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="mlir-examples-", dir=out) as directory:
        return compare(compiler, selected, files, Path(directory), args.backend)


if __name__ == "__main__":
    sys.exit(main())
