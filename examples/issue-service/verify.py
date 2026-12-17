"""Run python3 -B verify.py /absolute/path/to/alunan."""

import json
import shlex
import sqlite3
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory


def expect(actual, expected):
    if actual != expected:
        raise AssertionError((actual, expected))


def wire(issue_id, version, title, opened, event_id=None):
    fields = {"id": issue_id, "version": version, "title": title, "open": bool(opened)}
    if event_id is not None:
        fields["eventId"] = event_id
    return json.dumps(fields, ensure_ascii=False, separators=(",", ":")).encode()


def verify(binary, adapter, directory):
    database = directory / "issues.sqlite3"
    grants = {
        "ALUNAN_TOOLS": "1",
        "ALUNAN_TOOL_issue_store": str(adapter),
        "ALUNAN_ARGV_issue_store": "all",
    }

    def request(access, route, title="", env=grants):
        result = subprocess.run(
            [binary, access, *route], cwd=directory, env=env, input=title.encode(),
            capture_output=True, check=True, timeout=30,
        )
        expect(result.stderr, b"")
        return result.stdout

    def committed(issue, events):
        with closing(sqlite3.connect(database)) as db:
            rows = db.execute("SELECT id, version, title, open FROM issues").fetchall()
            history = db.execute("""
                SELECT issue_id, version, title, open, event_id FROM events ORDER BY event_id
            """).fetchall()
        expect(rows, [issue])
        expect(history, events)
        return rows[0], history

    post = ("POST", "/issues", "", "true")
    get = ("GET", "/issues/1", "", "")
    put = ("PUT", "/issues/1", '"1"', "false")
    invalid = ("PUT", "/issues/1", "1", "false")
    probe = binary.parent / "probe"
    probe.write_text("#!/bin/sh\n: > invoked\nexit 5\n")
    probe.chmod(0o700)
    watched = dict(grants, ALUNAN_TOOL_issue_store=str(probe))
    for route in (get, post, put, invalid, (*put, "decoded")):
        expect(request("denied", route, env=watched), b"Denied")
    for route in (post, put, (*put, "decoded")):
        expect(request("reader", route, env=watched), b"Forbidden")
    for access in ("reader", "editor"):
        expect(request(access, invalid, env=watched), b"BadRequest")
    missing_version = ("PUT", "/issues/1", "", "false", "decoded")
    expect(request("editor", missing_version, env=watched), b"BadRequest")
    expect(request("editor", ("GET", "/issues/01", "", ""), env=watched), b"BadRequest")
    expect(request("editor", post, "x" * 1025, env=watched), b"BadRequest")
    for route in (post, get, put):
        expect(request("editor", (*route, "short"), env=watched), b"Full")
    for key in ("ALUNAN_TOOL_issue_store", "ALUNAN_ARGV_issue_store"):
        limited = grants.copy()
        del limited[key]
        expect(request("editor", post, env=limited), b"Unavailable")
    expect(list(directory.iterdir()), [])
    expect(request("reader", get, env=watched), b"Unavailable")
    expect((directory / "invoked").read_bytes(), b"")

    title = 'Rīga "Save"\0'
    initial = (1, 1, title, 1)
    created = request("editor", post, title)
    issue, _ = committed(initial, [])
    expect(created, b"Created\n" + wire(*issue))
    expect(request("reader", get), b"Fetched\n" + wire(*issue))
    expect(request("reader", ("GET", "/issues/2", "", "")), b"Missing")
    expect(request("editor", ("PUT", "/issues/2", '"1"', "true")), b"Missing")
    committed(initial, [])

    with closing(sqlite3.connect(database)) as db:
        db.execute("""
            CREATE TRIGGER reject_event BEFORE INSERT ON events
            BEGIN SELECT RAISE(ABORT, 'event rejected'); END
        """)
    expect(request("editor", put, "rollback"), b"Uncertain")
    committed(initial, [])
    with closing(sqlite3.connect(database)) as db:
        db.execute("DROP TRIGGER reject_event")

    titles = ("left 🚀", "right 🐛")
    with ThreadPoolExecutor(max_workers=2) as pool:
        replies = list(pool.map(lambda title: request("editor", put, title), titles))
    expect(replies.count(b"Stale"), 1)
    winner = 1 - replies.index(b"Stale")
    edited = (1, 2, titles[winner], 0)
    issue, events = committed(edited, [(*edited, 1)])
    expect(replies[winner], b"Edited\n" + wire(*events[0]))
    expect(request("reader", get), b"Fetched\n" + wire(*issue))

    title = "\0" * 1024
    reply = request("editor", ("PUT", "/issues/1", '"2"', "true", "decoded"), title)
    reopened = (1, 3, title, 1)
    issue, events = committed(reopened, [*events, (*reopened, 2)])
    expect(reply, b"Edited\n" + wire(*events[1]))
    expect(request("reader", get), b"Fetched\n" + wire(*issue))

    probe.write_text(f'#!/bin/sh\n{shlex.quote(str(adapter))} "$@" >/dev/null || exit $?\nexit 5\n')
    close = ("PUT", "/issues/1", '"3"', "false")
    expect(request("editor", close, "lost reply", env=watched), b"Uncertain")
    closed = (1, 4, "lost reply", 0)
    issue, _ = committed(closed, [*events, (*closed, 3)])
    expect(request("reader", get), b"Fetched\n" + wire(*issue))


def main(compiler):
    package = Path(__file__).resolve().parent
    with TemporaryDirectory(dir=package) as work:
        binary = Path(work) / "caller"
        subprocess.run([compiler, "build", "--locked", "-o", binary],
                       cwd=package / "tests/caller", check=True)
        directory = Path(work) / "private"
        directory.mkdir(mode=0o700)
        verify(binary, package.parent / "issue-storage/adapter.py", directory)
    print("Authorized issue routes matched committed SQLite rows and events.")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
