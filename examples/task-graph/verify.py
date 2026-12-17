"""Run python3 -B examples/task-graph/verify.py PATH_TO_ALUNAN."""

import subprocess
import sys
from graphlib import CycleError, TopologicalSorter
from itertools import permutations
from pathlib import Path
from tempfile import TemporaryDirectory

PACKAGE = Path(__file__).resolve().parent
CALLER = PACKAGE / "tests/caller"


def schedule(graph, *, fail=None, reverse=False, cancel=False):
    sorter = TopologicalSorter(graph)
    sorter.prepare()
    running = []
    events = []
    while True:
        ready = set(sorter.get_ready())
        for job in graph:
            if job in ready:
                events.append(">" + job)
                running.append(job)
        if not running:
            return [*events, "done"]
        if cancel:
            events.append("cancel")
        events.append("wait")
        job = running.pop(-1 if reverse else 0)
        if job == fail:
            events.append("-" + job)
        else:
            events.append("+" + job)
            if not cancel:
                sorter.done(job)


def graphs():
    names = ("check", "build", "test")
    edges = list(permutations(names, 2))
    for mask in range(1 << len(edges)):
        graph = {name: [] for name in names}
        for bit, (job, dependency) in enumerate(edges):
            if mask & (1 << bit):
                graph[job].append(dependency)
        yield graph


def cases():
    yield "", ["done"], 0
    yield "test missing", [], 3
    yield "test check check;check", [], 4
    yield "test test", [], 5
    yield "test ", [], 6
    yield "check;build check", ["+build"], 7
    yield "check", [">check", "+check", "-check"], 7
    yield "check", ["cancel", "done"], 0
    yield "verify build test;test check;build check;check", [
        ">check", "+check", ">test", ">build", "cancel", "+build", "wait", "+test", "done"
    ], 0
    diamond = {
        "verify": ["build", "test"],
        "test": ["check"],
        "build": ["check"],
        "check": [],
        "fmt": [],
    }
    for graph in [diamond, *graphs()]:
        data = ";".join(" ".join([job, *deps]) for job, deps in graph.items())
        try:
            normal = schedule(graph)
        except CycleError:
            yield data, [], 5
            continue
        yield data, normal, 0
        reverse = schedule(graph, reverse=True)
        if reverse != normal:
            yield data, reverse, 0
        yield data, schedule(graph, cancel=True), 0
        for job in graph:
            yield data, schedule(graph, fail=job), 0


def main(compiler):
    with TemporaryDirectory(dir=PACKAGE) as work:
        binary = Path(work) / "caller"
        subprocess.run(
            [compiler, "build", "--locked", "-o", binary], cwd=CALLER, check=True
        )
        for count, (data, events, expected) in enumerate(cases(), 1):
            for engine in ([compiler, "run", "--locked", "--"], [binary]):
                result = subprocess.run(
                    [*engine, data, *events], cwd=CALLER, capture_output=True, timeout=30, check=False
                )
                if result.returncode != expected or result.stdout or result.stderr:
                    raise AssertionError(
                        f"{data!r} {events} expected {expected}, got {result}"
                    )
        print(f"{count} cases passed in both engines")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
