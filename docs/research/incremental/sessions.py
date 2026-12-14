"""Run after cargo build --release --locked in this directory."""

from pathlib import Path
from signal import SIGSTOP
from statistics import median
from subprocess import PIPE, Popen, run
from tempfile import TemporaryDirectory
from time import perf_counter_ns

BINARY = Path(__file__).resolve().parent / "target/release/edits"
EXPECTED = {
    "original": "Accepted { constant: true, valid_pattern: false }",
    "prefix": "Accepted { constant: false, valid_pattern: true }",
    "broken": "HiddenDiagnostic { line: 109 }",
}


def request(target, edit):
    start = perf_counter_ns()
    if isinstance(target, Popen):
        target.stdin.write(edit + "\n")
        target.stdin.flush()
        reply = target.stdout.readline()
    else:
        reply = run(
            target, input=edit + "\n", text=True, stdout=PIPE, check=True, timeout=5
        ).stdout
    elapsed = (perf_counter_ns() - start) / 1000
    count, result = reply.strip().split(" ", 1)
    assert result == EXPECTED[edit], (result, edit)
    return int(count), elapsed


def exercise(directory):
    cache = directory / "snapshot"
    fresh = [BINARY]
    disk = [BINARY, cache]
    with Popen(fresh, stdin=PIPE, stdout=PIPE, text=True) as live:
        try:
            modes = (fresh, disk, live)
            for edit, expected in [
                ("original", [7, 7, 7]),
                ("original", [7, 0, 0]),
                ("prefix", [7, 7, 5]),
                ("original", [7, 7, 5]),
                ("broken", [5, 5, 3]),
                ("original", [7, 7, 5]),
            ]:
                counts = [request(mode, edit)[0] for mode in modes]
                print(edit, counts)
                assert counts == expected

            print("snapshot bytes", cache.stat().st_size)
            for data in (b"other-version", cache.read_bytes()[:50]):
                cache.write_bytes(data)
                assert request(disk, "original")[0] == 7
                assert request(disk, "original")[0] == 0
            cache.unlink()
            assert request(disk, "original")[0] == 7

            for workload in ("unchanged", "alternating"):
                samples = [[], [], []]
                for i in range(111):
                    edit = (
                        "prefix"
                        if workload == "alternating" and i % 2 == 0
                        else "original"
                    )
                    for offset in range(3):
                        index = (i + offset) % 3
                        _, elapsed = request(modes[index], edit)
                        if i >= 10:
                            samples[index].append(elapsed)
                print(workload, "median us", [round(median(s), 1) for s in samples])
            live.send_signal(SIGSTOP)
            assert request(fresh, "broken")[0] == 5
            assert request(disk, "prefix")[0] == 0
        finally:
            live.kill()
            live.wait()

    assert request(disk, "original")[0] == 7
    assert request(fresh, "original")[0] == 7


if __name__ == "__main__":
    with TemporaryDirectory() as work:
        exercise(Path(work))
