"""Export one public project or check a finished submission in a private copy."""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PUBLIC = ROOT / "public"
TASKS = tuple(f"{i:02}" for i in range(1, 11))
BUILDS = {
    "alunan": ["alunan", "build", "--locked", "-o", "solution"],
    "rust": ["rustc", "--edition=2021", "main.rs", "-o", "solution"],
    "go": ["go", "build", "-o", "solution", "main.go"],
}
SOURCES = {"alunan": "src/**/*.alu", "rust": "**/*.rs", "go": "main.go"}
OBSERVATIONS = {
    "elapsed_ms": int,
    "tokens": int,
    "compiler_iterations": int,
    "first_build_success": bool,
    "first_diagnostic": str,
    "repair_diff": str,
    "apparent_success": bool,
    "workarounds": str,
}


def plan():
    languages = tuple(BUILDS)
    for index, task in enumerate(TASKS):
        start = index % len(languages)
        for language in languages[start:] + languages[:start]:
            yield task, language


def starter(task, language):
    return PUBLIC / ("repair" if task == "10" else "starters") / language


def export(task, language, dest):
    prompt = PUBLIC / "tasks" / task
    dest.mkdir()
    shutil.copyfile(prompt / "README.md", dest / "README.md")
    shutil.copytree(prompt / "examples", dest / "examples")
    shutil.copytree(starter(task, language), dest, dirs_exist_ok=True)
    if language == "alunan" and (prompt / "alunan.md").exists():
        with (dest / "BUILD.md").open("a") as instructions:
            instructions.write("\n" + (prompt / "alunan.md").read_text())


def submission(task, language, project, dest):
    if language == "alunan":
        for name in ("alunan.toml", "alunan.lock"):
            shutil.copyfile(starter(task, language) / name, dest / name)
    for source in project.glob(SOURCES[language]):
        if source.is_symlink() or not source.is_file() or source.resolve() != source:
            raise ValueError(f"expected regular source file: {source}")
        target = dest / source.relative_to(project)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)


def invoke(command, cwd, env, seconds):
    with subprocess.Popen(
        command,
        cwd=cwd,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    ) as process:
        try:
            output, _ = process.communicate(timeout=seconds)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            output, _ = process.communicate()
            return None, output.decode(errors="replace")
        return process.returncode, output.decode(errors="replace")


def check(task, language, project):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        project = project.resolve(strict=True)
        if root.is_relative_to(project):
            raise ValueError("use a private TMPDIR outside the submission")
        build = root / "build"
        build.mkdir()
        submission(task, language, project, build)
        env = {
            "PATH": os.environ["PATH"],
            "HOME": str(root),
            "TMPDIR": str(root),
            "GOTOOLCHAIN": "local",
            "GOENV": "off",
            "GOPROXY": "off",
            "GOTELEMETRY": "off",
            "GOCACHE": str(root / "go-cache"),
        }
        code, output = invoke(BUILDS[language], build, env, 60)
        if code is None:
            return "build_timeout", output
        if code:
            return "build_failed", output
        executable = root / "solution"
        (build / "solution").rename(executable)
        checker = (ROOT / "private/check.py").resolve(strict=True)
        command = [sys.executable, "-B", checker, task, executable]
        code, output = invoke(command, root, env, 60)
        return {
            0: "passed",
            1: "check_failed",
            2: "check_timeout",
            None: "check_timeout",
        }.get(code, "runner_error"), output


def observations(path):
    observed = dict.fromkeys(OBSERVATIONS)
    if not path:
        return observed, None
    try:
        data = json.loads(path.read_text())
    except (OSError, ValueError) as exc:
        return observed, str(exc)
    if not isinstance(data, dict):
        return observed, "expected an object"
    invalid = []
    for key, value in data.items():
        if (
            key not in observed
            or (value is not None and type(value) != OBSERVATIONS[key])
            or type(value) is int
            and value < 0
        ):
            invalid.append(key)
        else:
            observed[key] = value
    return observed, "invalid fields: " + ", ".join(invalid) if invalid else None


def record(args):
    folder = args.results.resolve()
    if args.action == "check" and folder.is_relative_to(args.project.resolve()):
        raise ValueError("keep results outside the submission")
    folder.mkdir(parents=True, exist_ok=True)
    name = f"{args.task}-{args.language}-{args.repeat}.json"
    with (folder / name).open("x") as result:
        observed, error = observations(args.observations)
        status, detail, private_ms = args.action, "", None
        if args.action == "check":
            start = time.monotonic_ns()
            try:
                status, detail = check(args.task, args.language, args.project)
            except (OSError, ValueError) as exc:
                status, detail = "runner_error", str(exc)
            private_ms = (time.monotonic_ns() - start) // 1_000_000
        row = {
            "version": 1,
            "task": args.task,
            "language": args.language,
            "repeat": args.repeat,
            "status": status,
            "detail": detail,
            "private_ms": private_ms,
            "observations": observed,
            "observation_error": error,
        }
        json.dump(row, result, indent=2)
        result.write("\n")
    print(folder / name, status)
    if error:
        print(error, file=sys.stderr)
    return 0 if status == "passed" and not error else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    actions.add_parser("plan")
    for action in ("export", "check", "timeout", "failed"):
        command = actions.add_parser(action)
        command.add_argument("task", choices=TASKS)
        command.add_argument("language", choices=BUILDS)
        if action in ("export", "check"):
            command.add_argument("project", type=Path)
        if action != "export":
            command.add_argument("results", type=Path)
            command.add_argument("--observations", type=Path)
            command.add_argument("--repeat", type=int, default=0)
    args = parser.parse_args()
    if args.action == "plan":
        for pair in plan():
            print(*pair)
    elif args.action == "export":
        export(args.task, args.language, args.project)
    elif args.repeat < 0:
        parser.error("repeat must be nonnegative")
    else:
        return record(args)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError) as exc:
        sys.exit(str(exc))
