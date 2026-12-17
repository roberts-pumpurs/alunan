"""Check which task keys change in the task-config example."""

import hashlib
import subprocess
import sys
from graphlib import TopologicalSorter
from pathlib import Path
from tempfile import TemporaryDirectory

import tomllib

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"
CONFIG = PACKAGE.parent / "task-config"
MANIFEST = (CONFIG / "tasks.toml").read_text()


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").digest()


def observations(inputs, changes):
    files = {}
    for entry in inputs:
        root = CONFIG / entry
        paths = sorted(root.rglob("*")) if root.is_dir() else [root]
        for path in paths:
            if path.is_file():
                name = str(path.relative_to(CONFIG))
                files[name] = changes[name] if name in changes else digest(path)
    return files


def reference_key(name, task, tool, files, dependencies):
    key = hashlib.sha256(b"alunan.task-key\x01")

    def field(tag, data):
        value = data.encode() if isinstance(data, str) else data
        key.update(tag + len(value).to_bytes(8, "big") + value)

    field(b"N", name)
    field(b"T", task["tool"])
    field(b"H", tool)
    for tag, group in [(b"A", "args"), (b"E", "env"), (b"I", "inputs"), (b"O", "outputs")]:
        for value in task.get(group, []):
            field(tag, value)
    for path, digest in files.items():
        field(b"F", path)
        field(b"C", digest)
    for dep, digest in dependencies.items():
        field(b"D", dep)
        field(b"K", digest)
    return key.digest()


def keys(command, manifest, tool, changes):
    tasks = tomllib.loads(manifest)["tasks"]
    graph = {name: task.get("deps", []) for name, task in tasks.items()}
    result = {}
    for name in TopologicalSorter(graph).static_order():
        observed = observations(tasks[name].get("inputs", []), changes)
        dependencies = {dep: result[dep] for dep in graph[name]}
        expected = reference_key(name, tasks[name], tool, observed, dependencies)
        subprocess.run(
            [*command, manifest, name, *observed],
            cwd=CALLER,
            input=b"".join([tool, *observed.values(), *dependencies.values(), expected]),
            check=True,
            timeout=60,
        )
        result[name] = expected
    return result


def verify(compiler, binary):
    tool = digest(compiler)
    baseline = keys([binary], MANIFEST, tool, {})
    keys([compiler, "run", "--locked", "--"], MANIFEST, tool, {})

    def changed(expected, manifest=MANIFEST, executable=tool, observed=None):
        actual = keys([binary], manifest, executable, observed or {})
        diff = {name for name in baseline if baseline[name] != actual[name]}
        if diff != expected:
            raise AssertionError((expected, diff, manifest))

    changed(set(), "# comment\n" + MANIFEST.replace("env = []", ""))
    changed({"test"}, MANIFEST.replace('"test", "--locked"', '"test", "--locked", ""'))
    changed({"test"}, MANIFEST.replace("env = []", 'env = ["EMPTY="]'))
    changed({"test"}, MANIFEST.replace("env = []", 'outputs = ["build/log"]'))
    changed({"test"}, MANIFEST.replace('"src", "tests"', '"./src", "tests"'))
    changed({"check", "test"}, MANIFEST.replace('"check", "--locked"', '"check"'))
    renamed = MANIFEST.replace('[tasks.lint]\ntool = "alunan"', '[tasks.lint]\ntool = "other"')
    changed({"lint", "test"}, renamed)
    changed(set(baseline), executable=hashlib.sha256(b"replacement").digest())
    changed({"test"}, observed={"src/lib.alu": hashlib.sha256(b"").digest()})
    print("Both engines agreed on four task keys. Nine edits changed exactly the expected tasks.")


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "manifest_key"
        subprocess.run([compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True)
        verify(compiler, binary)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
