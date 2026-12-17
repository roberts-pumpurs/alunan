#!/usr/bin/env python3
"""Publish and restore local Alunan libraries. Run alunan check --locked
before review and after restore. Keep the receipt with the trusted lock.
"""

import argparse
import hashlib
import json
import os
import re
import stat
import sys
import tempfile
import tomllib
from graphlib import TopologicalSorter
from pathlib import Path

NUMBER = r"(?:0|[1-9][0-9]*)"
PRE = rf"(?:{NUMBER}|[0-9]*[A-Za-z-][A-Za-z0-9-]*)"
VERSION = re.compile(
    rf"{NUMBER}\.{NUMBER}\.{NUMBER}(?:-{PRE}(?:\.{PRE})*)?"
    r"(?:\+[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*)?"
)
COMPONENT = r"(?!\.{1,2}(?:/|$))[^/\\:\x00-\x1f]+"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def encode(data):
    return (json.dumps(data, sort_keys=True, indent=2) + "\n").encode()


def directory(path):
    require(stat.S_ISDIR(path.lstat().st_mode), f"expected directory without symlinks at {path}")
    return path


def read(path):
    require(stat.S_ISREG(path.lstat().st_mode), f"expected regular file at {path}")
    return path.read_bytes()


def identifier(name):
    require(
        re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_-]*", name)
        and name not in {"std", "core", "alloc", "self", "crate", "super"},
        f"invalid package name {name!r}",
    )
    return name.replace("-", "_")


def manifest(text, root=False):
    data = tomllib.loads(text)
    require(data.keys() <= {"package", "dependencies"}, "expected a standalone Alunan package")
    package = data["package"]
    require(package.keys() == {"name", "version"}, "expected package name and version")
    identifier(package["name"])
    require(VERSION.fullmatch(package["version"]), "invalid package version")
    edges = {}
    prefix = "vendor/" if root else "../"
    for alias, dep in data.get("dependencies", {}).items():
        key = identifier(alias)
        require(
            key not in edges and dep.keys() <= {"path", "package", "vendored"},
            f"invalid dependency {alias}",
        )
        vendored = dep.get("vendored", False)
        require(type(vendored) is bool and (vendored or not root), f"expected vendored {alias}")
        path = dep["path"]
        require(re.fullmatch(re.escape(prefix) + COMPONENT, path), f"unexpected source {path!r}")
        name = dep.get("package", alias)
        identifier(name)
        edges[key] = ("vendor/" + path.removeprefix(prefix), name)
    return package, edges


def snapshot(package):
    files = {"alunan.toml": read(directory(package) / "alunan.toml").decode()}

    def collect(folder):
        for path in directory(folder).iterdir():
            mode = path.lstat().st_mode
            if stat.S_ISDIR(mode):
                collect(path)
            elif not stat.S_ISREG(mode):
                raise ValueError(f"unexpected source file {path}")
            elif path.suffix == ".alu":
                files[path.relative_to(package).as_posix()] = path.read_bytes().decode()

    collect(package / "src")
    return files


def archive(files):
    require("src/lib.alu" in files, "missing src/lib.alu")
    for path, text in files.items():
        if path != "alunan.toml":
            require(
                re.fullmatch(rf"src/(?:{COMPONENT}/)*{COMPONENT}\.alu", path),
                f"unexpected archive path {path!r}",
            )
        require(isinstance(text, str), f"expected UTF-8 text in {path}")
    return encode({"version": 1, "files": files})


def publish(index, package):
    files = snapshot(package)
    identity, _ = manifest(files["alunan.toml"])
    data = archive(files)
    index.mkdir(parents=True, exist_ok=True)
    folder = directory(index) / identity["name"]
    folder.mkdir(exist_ok=True)
    target = directory(folder) / (identity["version"] + ".json")
    with tempfile.NamedTemporaryFile(dir=folder) as temp:
        temp.write(data)
        temp.flush()
        try:
            os.link(temp.name, target)
        except FileExistsError:
            require(read(target) == data, f"conflicting archive at {target}")


def versions(index, name):
    identifier(name)
    folder = directory(index) / name
    if not os.path.lexists(folder):
        return
    for path in sorted(directory(folder).glob("*.json")):
        require(
            VERSION.fullmatch(path.stem) and stat.S_ISREG(path.lstat().st_mode),
            f"invalid index entry {path}",
        )
        print(path.stem)


def locked_packages(app):
    raw = read(directory(app) / "alunan.lock")
    lock = tomllib.loads(raw.decode())
    require(
        lock.keys() == {"version", "package"}
        and type(lock["version"]) is int
        and lock["version"] == 1,
        "expected standalone version 1 lock",
    )
    packages = {}
    for entry in lock["package"]:
        source = entry["source"]
        require(source not in packages, f"duplicate lock source {source}")
        fields = {"source", "name", "version", "dependencies"}
        if source != ".":
            fields.add("blake3")
            require(re.fullmatch("vendor/" + COMPONENT, source), f"unexpected source {source!r}")
            require(re.fullmatch("[0-9a-f]{64}", entry["blake3"]), f"invalid pin at {source}")
        require(entry.keys() == fields, f"unexpected lock fields at {source}")
        identifier(entry["name"])
        require(VERSION.fullmatch(entry["version"]), f"invalid version at {source}")
        packages[source] = entry
    require("." in packages, "missing root lock entry")
    return hashlib.sha256(raw).hexdigest(), packages


def verify_graph(app, packages, files):
    graph = TopologicalSorter()
    targets = set()
    for source, entry in packages.items():
        root = source == "."
        text = read(app / "alunan.toml").decode() if root else files[source]["alunan.toml"]
        identity, edges = manifest(text, root)
        require(
            all(entry[key] == value for key, value in identity.items()),
            f"wrong package at {source}",
        )
        paths = {alias: path for alias, (path, _) in edges.items()}
        require(paths == entry["dependencies"], f"lock dependencies differ at {source}")
        for path, name in edges.values():
            require(
                path in packages and packages[path]["name"] == name,
                f"missing lock entry for {name} at {path}",
            )
        graph.add(source, *paths.values())
        targets.update(paths.values())
    graph.prepare()
    require(targets == packages.keys() - {"."}, "unexpected source in lock")


def verify(index, app, receipt=None):
    lock_hash, packages = locked_packages(app)
    sources = sorted(packages.keys() - {"."})
    archives = {}
    rows = []
    for source in sources:
        entry = packages[source]
        folder = directory(directory(index) / entry["name"])
        data = read(folder / (entry["version"] + ".json"))
        archives[source] = data
        rows.append(dict(entry, sha256=hashlib.sha256(data).hexdigest()))
    expected = encode(
        {"version": 1, "lock_sha256": lock_hash, "root": packages["."], "packages": rows}
    )
    if receipt is not None:
        require(read(receipt) == expected, "receipt does not match lock or archives")
    elif sources or os.path.lexists(app / "vendor"):
        actual = {f"vendor/{p.name}" for p in directory(app / "vendor").iterdir()}
        require(actual == set(sources), "missing or unexpected vendor source")

    files = {}
    for source, data in archives.items():
        contents = snapshot(app / source) if receipt is None else json.loads(data)["files"]
        require(archive(contents) == data, f"archive differs from source at {source}")
        files[source] = contents
    verify_graph(app, packages, files)
    return expected, files


def review(index, app):
    receipt, _ = verify(index, app)
    sys.stdout.buffer.write(receipt)


def restore(index, app, receipt):
    vendor = app / "vendor"
    require(not os.path.lexists(vendor), f"{vendor} already exists")
    _, files = verify(index, app, receipt)
    with tempfile.TemporaryDirectory(dir=app) as temp:
        stage = Path(temp) / "vendor"
        stage.mkdir()
        for source, contents in files.items():
            package = Path(temp) / source
            package.mkdir()
            for path, text in contents.items():
                target = package / path
                target.parent.mkdir(parents=True, exist_ok=True)
                with target.open("xb") as output:
                    output.write(text.encode())
        stage.rename(vendor)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    for action, args in [
        (publish, ["package"]),
        (versions, ["name"]),
        (review, ["app"]),
        (restore, ["app", "receipt"]),
    ]:
        command = commands.add_parser(action.__name__)
        command.set_defaults(action=action)
        for arg in ["index", *args]:
            command.add_argument(arg, type=str if arg == "name" else Path, metavar=arg.upper())
    args = vars(parser.parse_args())
    action = args.pop("action")
    try:
        action(**args)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError) as error:
        parser.exit(1, f"package index: {error}\n")


if __name__ == "__main__":
    main()
