#!/bin/sh
set -eu
[ "$#" = 1 ] || { echo "usage: $0 PATH_TO_ALUNAN" >&2; exit 2; }
exec python3 -I -B - "$1" "$0" <<'PY'
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

cli = Path(sys.argv[1]).resolve(strict=True)
repo = Path(sys.argv[2]).resolve().parents[2]
target = "aarch64-apple-darwin"
source = "registry+https://github.com/rust-lang/crates.io-index"
registry = Path(os.getenv("CARGO_HOME", Path.home() / ".cargo")) / "registry"
toolchains = Path(os.getenv("RUSTUP_HOME", Path.home() / ".rustup")).resolve() / "toolchains"
sparse = "index.crates.io-1949cf8c6b5b557f"

# Package, version, active features, dependencies. A plus marks a build dependency.
graph = """
cc 1.2.41 - find-msvc-tools,shlex
cfg-if 1.0.4 - -
find-msvc-tools 0.1.4 - -
getrandom 0.2.17 - cfg-if,libc
libc 0.2.191 - -
once_cell 1.21.4 alloc,race,std -
ring 0.17.14 alloc,default,dev_urandom_fallback +cc,cfg-if,getrandom,libc,untrusted
rustls 0.23.46 ring,std,tls12 once_cell,ring,rustls-pki-types,rustls-webpki,subtle,zeroize
rustls-pki-types 1.16.0 alloc,default,std zeroize
rustls-webpki 0.103.17 alloc,ring,std ring,rustls-pki-types,untrusted
shlex 1.3.0 default,std -
subtle 2.6.1 - -
untrusted 0.9.0 - -
zeroize 1.9.0 alloc,default -
"""
expected = {name: (version, features, deps)
            for name, version, features, deps in (line.split() for line in graph.strip().splitlines())}
inactive = """wasi windows-sys windows-targets windows_aarch64_gnullvm windows_aarch64_msvc
windows_i686_gnu windows_i686_gnullvm windows_i686_msvc windows_x86_64_gnu
windows_x86_64_gnullvm windows_x86_64_msvc""".split()

def manifest(folder, name, dependencies):
    folder.mkdir()
    (folder / "lib.rs").write_text("#![no_std]\n")
    (folder / "Cargo.toml").write_text(f'''[package]
name = "{name}"
version = "0.0.0"
edition = "2021"
build = false
[lib]
path = "lib.rs"
[dependencies]
{dependencies}
''')

def check_graph(data, root):
    packages = {p["id"]: p for p in data["packages"]}
    found = {}
    scripts = set()
    for node in data["resolve"]["nodes"]:
        pkg = packages[node["id"]]
        name = pkg["name"]
        if name in ("alunan_bridge", "alunan_adapter_0"):
            continue
        if pkg["source"] != source or name in found:
            sys.exit(f"unexpected package: {pkg['id']}")
        if any("custom-build" in t["kind"] for t in pkg["targets"]):
            scripts.add(name)
        deps = sorted({
            ("+" if k["kind"] == "build" else "") + packages[d["pkg"]]["name"]
            for d in node["deps"] for k in d["dep_kinds"] if k["kind"] != "dev"
        })
        found[name] = (pkg["version"], ",".join(sorted(node["features"])) or "-", ",".join(deps) or "-")
        print(name, *found[name], end=" custom-build\n" if name in scripts else "\n")
    names = set(expected) if root == "rustls" else {
        "ring", "cc", "find-msvc-tools", "shlex", "cfg-if", "getrandom", "libc", "untrusted"}
    if found != {n: expected[n] for n in names} or scripts != names & {"rustls", "ring", "libc"}:
        sys.exit(f"{root}: unexpected Cargo graph")

def probe(name, features, defaults, digest):
    version, active, _ = expected[name]
    request = [f'package = "{name}"', f'version = "={version}"',
               f'features = {json.dumps(features)}', f'default-features = {defaults}']
    dependency = ", ".join(request)
    workspace = home / name
    manifest(workspace, "alunan_bridge",
             'alunan_adapter_0 = { path = "alunan_adapter_0" }\n[workspace]\nresolver = "2"')
    manifest(workspace / "alunan_adapter_0", "alunan_adapter_0", f"alu_{name} = {{ {dependency} }}")
    subprocess.run([cargo, "generate-lockfile", "--offline"], cwd=workspace, env=env, check=True)
    lock = (workspace / "Cargo.lock").read_bytes()
    actual = hashlib.sha256(lock).hexdigest()
    print(name, "Cargo.lock SHA-256", actual)
    if actual != digest:
        sys.exit(f"{name}: unexpected Cargo.lock")
    data = subprocess.check_output([cargo, "metadata", "--frozen", "--format-version", "1",
                                    "--filter-platform", target], cwd=workspace, env=env)
    check_graph(json.loads(data), name)

    app = workspace / "app"
    (app / "src").mkdir(parents=True)
    main = app / "src/main.alu"
    main.write_text("fn main() -> Int { 0 }\n")
    (app / "alunan.toml").write_text(f'''[package]
name = "probe"
version = "0.1.0"

[rust]
allocator = "system"
native-std = true

[rust.dependencies]
{name} = {{ {dependency}, runtime = "std" }}
''')
    fields = "\n".join(request)
    selection = f'''version = 1

[[package]]
name = "probe"
version = "0.1.0"
source = "."

[package.dependencies]

[rust."src/main.alu"]
version = 1
resolver = 2
adapter = 1
cargo_lock = """
{lock.decode()}"""

[rust."src/main.alu".requests.".".{name}]
{fields}
runtime = "std"

[rust."src/main.alu".resolved.".".{name}]
package = "{name}"
version = "{version}"
target = "{name}"

[rust."src/main.alu".resolved.".".{name}.source]
registry = "{source}"
'''
    pinned = app / "alunan.lock"
    pinned.write_text(selection)
    run = subprocess.run([cli, "check", "--locked", "--target", target], cwd=app,
                         env=env, capture_output=True, text=True)
    reason = (f"./alunan.toml: rust.dependencies.{name} -> {name} {version} "
              f"[{active}]: Rust build script is not admitted")
    if (run.returncode, run.stdout, run.stderr) != (2, "", f"{main}: {reason}\n"):
        sys.exit(f"unexpected exit {run.returncode}: {run.stdout!r} {run.stderr!r}")
    if pinned.read_bytes() != selection.encode():
        sys.exit("alunan.lock changed")
    print(f"exit 2: src/main.alu: {reason}")

for ancestor in (repo, *repo.parents):
    for config in ("config", "config.toml"):
        if (ancestor / ".cargo" / config).exists():
            sys.exit("run from a checkout without ancestor Cargo configuration")

with tempfile.TemporaryDirectory(dir=repo, prefix=".tls-probe-") as directory:
    home = Path(directory)
    cache = home / ".cache/alunan/cargo-v1"
    for stable in toolchains.glob("stable-*"):
        link = home / ".rustup/toolchains" / stable.name
        link.parent.mkdir(parents=True, exist_ok=True)
        link.symlink_to(stable)
    if not (home / ".rustup/toolchains").is_dir():
        sys.exit("rustup needs an installed stable toolchain")
    rustup = shutil.which("rustup")
    if not rustup:
        sys.exit("rustup is required")
    env = dict(HOME=str(home), TMPDIR=str(home), CARGO_HOME=str(cache), CARGO_NET_OFFLINE="true",
               PATH=f"{Path(rustup).absolute().parent}:/usr/bin:/bin")
    cargo = Path(subprocess.check_output([rustup, "which", "--toolchain", "stable", "cargo"],
                                         env=env, text=True).strip())
    env["RUSTC"] = str(cargo.with_name("rustc"))
    subprocess.run([cargo, "--version"], cwd=home, env=env, check=True)
    index = Path("index") / sparse
    files = [index / "config.json"]
    for name in [*expected, *inactive]:
        prefix = "2" if name == "cc" else name[:2] + "/" + name[2:4]
        files.append(index / ".cache" / prefix / name)
        if name in expected:
            files.append(Path("cache") / sparse / f"{name}-{expected[name][0]}.crate")
    for path in files:
        dest = cache / "registry" / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        if not (registry / path).is_file():
            sys.exit(f"missing offline input: registry/{path}")
        shutil.copyfile(registry / path, dest)

    probe("rustls", ["ring", "std", "tls12"], "false",
          "6ee3e0247580a8296306bf6d945931492b09210d200ef7baea2872762b2147bd")
    probe("ring", [], "true",
          "20c589bf044ce88bca1c0424baea5c45bf41a6b2655ac55397be3cdbdc2a3046")
PY
