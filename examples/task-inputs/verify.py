"""Compare the native caller's task keys and output fingerprints with hashlib."""

import hashlib
import shutil
import subprocess
import sys
from graphlib import TopologicalSorter
from pathlib import Path
from tempfile import TemporaryDirectory

import tomllib

PACKAGE = Path(__file__).resolve().parent
CONFIG = PACKAGE.parent / "task-config"
MANIFEST = (CONFIG / "tasks.toml").read_text()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def field(state, tag, value):
    data = value.encode() if isinstance(value, str) else value
    state.update(tag + len(data).to_bytes(8, "big") + data)


def add_file(state, project, path):
    field(state, b"F", str(path.relative_to(project)))
    field(state, b"C", digest(path))


def reference(project, tools, name, task, keys):
    state = hashlib.sha256(b"alunan.task-key\x01")
    field(state, b"N", name)
    field(state, b"T", task["tool"])
    field(state, b"H", digest(tools / task["tool"]))
    for tag, group in [
        (b"A", "args"),
        (b"E", "env"),
        (b"I", "inputs"),
        (b"O", "outputs"),
    ]:
        for entry in task.get(group, []):
            field(state, tag, entry)

    seen = set()
    for entry in task.get("inputs", []):
        root = project / entry
        for path in sorted(root.rglob("*")) if root.is_dir() else [root]:
            if path in seen or path.is_dir():
                continue
            seen.add(path)
            if path.exists():
                add_file(state, project, path)
            else:
                field(state, b"M", entry)
    for dep in task.get("deps", []):
        field(state, b"D", dep)
        field(state, b"K", keys[dep])

    outputs = hashlib.sha256(b"alunan.task-outputs\x01")
    for entry in task.get("outputs", []):
        add_file(outputs, project, project / entry)
    return state.digest(), outputs.digest()


def grants(project, tools):
    return {
        "ALUNAN_DIR_LIST": f"managed:{project}",
        "ALUNAN_DIR_INSPECT": f"managed:{project}",
        "ALUNAN_DIR_DESCEND": f"managed:{project}",
        "ALUNAN_DIR_READ_Project": f"managed:{project}",
        "ALUNAN_DIR_READ_Tools": f"managed:{tools}",
        "ALUNAN_TOOL_alunan": str(tools / "alunan"),
    }


def compare(binary, project, tools, manifest):
    tasks = tomllib.loads(manifest)["tasks"]
    order = TopologicalSorter(
        {n: t.get("deps", []) for n, t in tasks.items()}
    ).static_order()
    keys = {}
    outputs = {}
    dependencies = bytearray()
    for name in order:
        task = tasks[name]
        for dep in task.get("deps", []):
            dependencies.extend(keys[dep])
        keys[name], outputs[name] = reference(project, tools, name, task, keys)
    result = subprocess.run(
        [binary, manifest, *keys],
        env=grants(project, tools),
        input=dependencies,
        capture_output=True,
        timeout=120,
        check=True,
    )
    expected = b"".join(keys[name] + outputs[name] for name in keys)
    if result.stdout != expected or result.stderr:
        raise AssertionError(
            (manifest, expected.hex(), result.stdout.hex(), result.stderr)
        )
    return keys, outputs


def verify_config(binary, tools):
    baseline, _ = compare(binary, CONFIG, tools, MANIFEST)
    (tools / "alunan").unlink()
    shutil.copy(binary, tools / "alunan")
    replaced, _ = compare(binary, CONFIG, tools, MANIFEST)
    assert all(baseline[name] != replaced[name] for name in baseline)
    checkout = shutil.copytree(CONFIG, tools.parent / "task-config")
    with (checkout / "src/lib.alu").open("ab") as source:
        source.write(b"\n")
    dirty, _ = compare(binary, checkout, tools, MANIFEST)
    assert {name for name in dirty if dirty[name] != replaced[name]} == {"test"}
    print(
        "Replacing alunan changed all four task-config keys. Editing src changed only test."
    )


def verify_tree(binary, project, tools):
    manifest = """[tasks.build]
tool = "alunan"
args = ["a", "", "bc"]
env = ["LANG=C"]
inputs = ["src", "src/a", "src/a/file", "empty", "optional"]
outputs = ["out/log", "out/result"]
[tasks.sibling]
tool = "alunan"
inputs = ["src-old"]
"""
    for directory in ("src/a", "src/.hidden", "empty", "src-old", "out"):
        (project / directory).mkdir(parents=True)
    for name in (
        "src/a-",
        "src/a/file",
        "src/.hidden/file",
        "out/result",
        "out/log",
        "src-old/file",
    ):
        (project / name).write_bytes(name.encode())
    (project / "src/large").write_bytes(bytes(range(256)) * 8192 + b"\x00")
    (project / "unrelated").symlink_to(tools)

    def check():
        return compare(binary, project, tools, manifest)

    baseline, outputs = check()
    (project / "unrelated-file").write_bytes(b"ignored")
    assert check() == (baseline, outputs)

    def changed(task):
        keys, current = check()
        assert {name for name in keys if keys[name] != baseline[name]} == {task}
        assert current == outputs

    for name in ("src/.hidden/file", "src/a/file", "src-old/file"):
        path = project / name
        original = path.read_bytes()
        path.write_bytes(b"dirty")
        owner = "sibling" if name.startswith("src-old/") else "build"
        changed(owner)
        path.unlink()
        changed(owner)
        path.write_bytes(original)
        assert check() == (baseline, outputs)
    (project / "empty").rmdir()
    changed("build")
    (project / "empty").mkdir()
    (project / "optional").touch()
    changed("build")
    (project / "optional").unlink()
    (project / "out/result").write_bytes(b"edited")
    keys, edited = check()
    assert keys == baseline and edited["build"] != outputs["build"]
    assert edited["sibling"] == outputs["sibling"]
    print(
        "Input edits and removals affected only the owner. Output edits changed only its fingerprint."
    )


def verify_failures(binary, project, tools):
    def reject(field, path, status, omit=None):
        env = grants(project, tools)
        if omit:
            del env[omit]
        manifest = f'[tasks.build]\ntool = "alunan"\n{field} = ["{path}"]\n'
        result = subprocess.run(
            [binary, manifest, "build"],
            env=env,
            capture_output=True,
            timeout=10,
            check=False,
        )
        if result.returncode != status or result.stdout:
            raise AssertionError((field, path, omit, result))

    for grant in ("LIST", "INSPECT", "DESCEND", "READ_Project", "READ_Tools"):
        reject("inputs", "src", 2, "ALUNAN_DIR_" + grant)
    (project / "out/log").unlink()
    for name in ("out/log", "out", "unrelated/alunan", "../tools/alunan"):
        reject("outputs", name, 5)
    (project / "out/log").symlink_to("result")
    reject("outputs", "out/log", 5)
    (project / "src/link").symlink_to(tools / "alunan")
    for name in (
        "src",
        "src/link",
        "unrelated",
        "unrelated/alunan",
        "../tools/alunan",
        "/absolute",
        "src//file",
        "src/a/file/child",
        "./src",
        "src/../other",
        "",
        "src/",
    ):
        reject("inputs", name, 4)
    denied = project / "src/a/file"
    denied.chmod(0)
    try:
        reject("inputs", "src/a", 4)
    finally:
        denied.chmod(0o600)
    print(
        "Missing grants, denied reads, links, escapes and absent outputs produced no digest."
    )


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        root = Path(work)
        binary = root / "observe"
        subprocess.run(
            [compiler, "build", "--locked", "-o", binary],
            cwd=PACKAGE / "tests/caller",
            check=True,
        )
        project, tools = root / "project", root / "tools"
        project.mkdir()
        tools.mkdir()
        shutil.copy(compiler, tools / "alunan")
        verify_config(binary, tools)
        verify_tree(binary, project, tools)
        verify_failures(binary, project, tools)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
