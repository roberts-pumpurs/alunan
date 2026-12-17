#!/usr/bin/python3 -I
import os
import re
import sqlite3
import sys
from contextlib import closing

DATABASE = "issues.sqlite3"
INVALID, MISSING, STALE, STORAGE = 2, 3, 4, 5


def positive(value):
    if not re.fullmatch("[1-9][0-9]{0,18}", value):
        sys.exit(INVALID)
    number = int(value)
    if number > 9223372036854775807:
        sys.exit(INVALID)
    return number


def parse(args):
    if len(args) < 2 or args[0] != "v1":
        sys.exit(INVALID)
    command = args[1]
    if command in ("fetch", "event") and len(args) == 3:
        return command, {"id": positive(args[2])}
    if command == "create" and len(args) == 4:
        params = {}
    elif command == "edit" and len(args) == 6:
        params = {"id": positive(args[2]), "version": positive(args[3])}
    else:
        sys.exit(INVALID)
    opened, encoded = args[-2:]
    if opened not in ("0", "1") or not re.fullmatch("(?:[0-9a-f]{2}){0,1024}", encoded):
        sys.exit(INVALID)
    try:
        title = bytes.fromhex(encoded).decode("utf-8")
    except UnicodeDecodeError:
        sys.exit(INVALID)
    params.update(open=int(opened), title=title)
    return command, params


def initialize(db):
    db.execute("""
        CREATE TABLE issues (
            id INTEGER PRIMARY KEY,
            version INTEGER NOT NULL CHECK (version > 0),
            open INTEGER NOT NULL CHECK (open IN (0, 1)),
            title TEXT NOT NULL
        ) STRICT
    """)
    db.execute("""
        CREATE TABLE events (
            event_id INTEGER PRIMARY KEY AUTOINCREMENT,
            issue_id INTEGER NOT NULL,
            version INTEGER NOT NULL,
            open INTEGER NOT NULL,
            title TEXT NOT NULL,
            UNIQUE (issue_id, version)
        ) STRICT
    """)
    db.execute("PRAGMA user_version = 1")


def execute(db, command, params):
    db.execute("BEGIN IMMEDIATE" if command in ("create", "edit") else "BEGIN")
    version = db.execute("PRAGMA user_version").fetchone()[0]
    if version == 0:
        if db.execute("SELECT 1 FROM sqlite_schema LIMIT 1").fetchone():
            sys.exit(STORAGE)
        if command != "create":
            sys.exit(MISSING)
        initialize(db)
    elif version != 1:
        sys.exit(STORAGE)

    if command == "create":
        return db.execute("""
            INSERT INTO issues (version, open, title) VALUES (1, :open, :title)
            RETURNING id, version, open, 0, title
        """, params).fetchone()
    if command == "edit":
        snapshot = db.execute("""
            UPDATE issues SET version = version + 1, open = :open, title = :title
            WHERE id = :id AND version = :version
            RETURNING id, version, open, title
        """, params).fetchone()
        if snapshot is None:
            exists = db.execute("SELECT 1 FROM issues WHERE id = :id", params).fetchone()
            sys.exit(STALE if exists else MISSING)
        return db.execute("""
            INSERT INTO events (issue_id, version, open, title) VALUES (?, ?, ?, ?)
            RETURNING issue_id, version, open, event_id, title
        """, snapshot).fetchone()
    if command == "fetch":
        row = db.execute("""
            SELECT id, version, open, 0, title FROM issues WHERE id = :id
        """, params).fetchone()
    else:
        row = db.execute("""
            SELECT issue_id, version, open, event_id, title FROM events WHERE event_id = :id
        """, params).fetchone()
    if row is None:
        sys.exit(MISSING)
    return row


def main():
    command, params = parse(sys.argv[1:])
    if os.path.islink(DATABASE):
        sys.exit(STORAGE)
    with closing(sqlite3.connect(DATABASE)) as db, db:
        row = execute(db, command, params)
        if row is None:
            sys.exit(STORAGE)
        issue, version, opened, event, title = row
        header = f"v1 {issue} {version} {opened} {event}\n".encode("ascii")
        output = header + title.encode("utf-8")
    sys.stdout.buffer.write(output)


if __name__ == "__main__":
    try:
        main()
    except (OSError, sqlite3.Error):
        sys.exit(STORAGE)
