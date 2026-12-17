import hashlib
import json
import os
import select
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SERVER = Path(__file__).with_name("diagnostics.py").resolve()


class Protocol(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=SERVER.parent)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "my package"
        self.root.mkdir()
        (self.root / "alunan.toml").touch()
        self.source = self.root / "main file.alu"
        self.source.write_bytes("first\r\né😀bad\r\n".encode())
        self.uri = self.source.as_uri()
        self.text = self.source.read_text()
        self.error = {
            "path": self.source.name,
            "start": 13,
            "end": 16,
            "message": "unknown",
            "related": [],
        }
        self.compiler = Path(tmp.name) / "alunan"
        self.compiler.write_text(f"""#!{sys.executable} -I
from pathlib import Path
import os, sys, time
if sys.argv[1] == "editor":
    assert sys.argv[2] == "--locked"
    assert Path(sys.argv[4]) == Path.cwd() / "main file.alu"
    assert sys.argv[3::2] == Path("expected").read_text().splitlines()
else:
    assert sys.argv[1:] == ["check", "--json", "--locked"]
stdout = Path("stdout").read_text()
stderr = Path("stderr").read_text()
status = int(Path("exit").read_text())
Path("pid").write_text(str(os.getpid()))
Path("pid").replace("started")
while Path("wait").exists():
    time.sleep(0.01)
print(stdout)
print(stderr, file=sys.stderr)
sys.exit(status)
""")
        self.compiler.chmod(0o700)

    def start_server(self, *watch):
        self.server = subprocess.Popen(
            [sys.executable, "-I", SERVER, self.compiler, self.root, *watch],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            bufsize=0,
        )
        self.addCleanup(self.stop)

    def stop(self):
        self.server.stdin.close()
        try:
            self.server.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.server.kill()
            self.server.wait()
        self.server.stdout.close()

    def report(self, status, errors, stderr=""):
        (self.root / "exit").write_text(str(status))
        (self.root / "stderr").write_text(stderr)
        (self.root / "stdout").write_text(
            "" if status == 2 else json.dumps({"version": 1, "diagnostics": errors})
        )

    def send(self, method, params=None, request=None):
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if request is not None:
            msg["id"] = request
        body = json.dumps(msg, ensure_ascii=False).encode()
        self.server.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)

    def receive(self):
        stream = self.server.stdout
        self.assertTrue(select.select([stream], [], [], 5)[0], "no server reply")
        header = stream.readline()
        self.assertTrue(header.startswith(b"Content-Length: "), header)
        self.assertEqual(stream.readline(), b"\r\n")
        msg = json.loads(stream.read(int(header.split()[1])))
        self.assertEqual(msg["jsonrpc"], "2.0")
        return msg

    def initialize(self):
        self.send(
            "initialize",
            {
                "rootUri": self.root.as_uri(),
                "capabilities": {
                    "general": {"positionEncodings": ["utf-16"]},
                    "textDocument": {
                        "publishDiagnostics": {
                            "versionSupport": True,
                            "relatedInformation": True,
                        }
                    },
                },
            },
            1,
        )
        reply = self.receive()
        self.assertEqual(reply["id"], 1)
        caps = reply["result"]["capabilities"]
        self.assertEqual(caps["positionEncoding"], "utf-16")
        self.assertEqual(
            caps["textDocumentSync"],
            {
                "openClose": True,
                "change": 1,
                "save": {"includeText": True},
            },
        )
        self.send("initialized", {})

    def open(self):
        self.send(
            "textDocument/didOpen",
            {
                "textDocument": {
                    "uri": self.uri,
                    "languageId": "alunan",
                    "version": 1,
                    "text": self.text,
                }
            },
        )

    def change(self, text):
        self.send(
            "textDocument/didChange",
            {
                "textDocument": {"uri": self.uri, "version": 2},
                "contentChanges": [{"text": text}],
            },
        )

    def save(self, text):
        self.send("textDocument/didSave", {"textDocument": {"uri": self.uri}, "text": text})

    def diagnostics(self, version):
        msg = self.receive()
        self.assertEqual(msg["method"], "textDocument/publishDiagnostics")
        params = msg["params"]
        self.assertEqual((params["uri"], params["version"]), (self.uri, version))
        return params["diagnostics"]

    def message(self):
        msg = self.receive()
        self.assertEqual(msg["method"], "window/showMessage")
        return msg["params"]["message"]

    def shutdown(self):
        self.send("shutdown", request=2)
        self.assertEqual(self.receive(), {"jsonrpc": "2.0", "id": 2, "result": None})
        self.send("exit")
        self.assertEqual(self.server.wait(timeout=5), 0)
        self.assertEqual(self.server.stdout.read(), b"")

    def wait_for_compiler(self):
        started = self.root / "started"
        deadline = time.monotonic() + 5
        while not started.exists():
            self.assertLess(time.monotonic(), deadline, "compiler did not start")
            time.sleep(0.01)
        return int(started.read_text())


class Diagnostics(Protocol):
    def setUp(self):
        super().setUp()
        self.start_server()

    def test_saved_ranges_use_original_bytes_and_each_files_utf16_positions(self):
        other = self.root / "lib.alu"
        other.write_bytes("😀\r\nπabc".encode())
        self.error["related"] = [
            {"path": str(other), "start": 8, "end": 11, "message": "defined here"}
        ]
        self.report(1, [self.error])
        self.initialize()
        self.open()
        (error,) = self.diagnostics(1)
        self.assertEqual(error["message"], "unknown")
        self.assertEqual(error["severity"], 1)
        self.assertEqual(
            error["range"],
            {
                "start": {"line": 1, "character": 3},
                "end": {"line": 1, "character": 6},
            },
        )
        self.assertEqual(
            error["relatedInformation"],
            [
                {
                    "message": "defined here",
                    "location": {
                        "uri": other.as_uri(),
                        "range": {
                            "start": {"line": 1, "character": 1},
                            "end": {"line": 1, "character": 4},
                        },
                    },
                }
            ],
        )
        self.change("fixed")
        self.assertEqual(self.diagnostics(2), [])
        self.source.write_text("fixed")
        self.report(0, [])
        self.save("fixed")
        self.assertEqual(self.diagnostics(2), [])
        self.send("textDocument/didClose", {"textDocument": {"uri": self.uri}})
        self.assertEqual(self.diagnostics(2), [])
        self.shutdown()

    def test_errors_without_a_selected_span_clear_marks_and_explain_why(self):
        self.initialize()
        self.report(1, [], "obligation failed")
        self.open()
        self.assertEqual(self.diagnostics(1), [])
        self.assertRegex(self.message(), "(?i)proof.*obligation failed")
        self.report(2, [], "stale lock")
        self.save(self.text)
        self.assertEqual(self.diagnostics(1), [])
        self.assertRegex(self.message(), "(?i)check.*stale lock")
        self.report(1, [dict(self.error, path="elsewhere.alu")])
        self.save(self.text)
        self.assertEqual(self.diagnostics(1), [])
        self.assertRegex(self.message(), "elsewhere.alu.*unknown")

    def open_during_slow_check(self):
        self.report(1, [self.error])
        wait = self.root / "wait"
        wait.touch()
        self.initialize()
        self.open()
        self.wait_for_compiler()
        return wait

    def test_external_write_during_check_discards_old_byte_offsets(self):
        wait = self.open_during_slow_check()
        self.source.write_text("changed\n" + self.text)
        wait.unlink()
        self.assertEqual(self.diagnostics(1), [])
        self.assertIn("changed", self.message())

    def test_change_during_check_discards_result_and_unsaved_text_cannot_restore_it(self):
        wait = self.open_during_slow_check()
        self.change("new")
        self.assertEqual(self.diagnostics(2), [])
        wait.unlink()
        self.save("new")
        self.assertEqual(self.diagnostics(2), [])
        self.assertIn("saved", self.message().lower())
        self.source.write_text("new")
        self.report(1, [dict(self.error, start=3, end=3, message="missing")])
        self.save("new")
        (error,) = self.diagnostics(2)
        self.assertEqual(error["message"], "missing")
        self.assertEqual(error["range"]["start"], error["range"]["end"])

    def start_queries(self):
        self.report(0, [])
        self.initialize()
        self.open()
        self.assertEqual(self.diagnostics(1), [])
        self.document = {"uri": self.uri, "version": 1}

    def query(self, method, argument, result, **params):
        (self.root / "started").unlink(missing_ok=True)
        (self.root / "expected").write_text(f"{method}\n{argument}")
        (self.root / "stdout").write_text(json.dumps({"version": 1, method: result}))
        self.send("textDocument/definition" if method == "definition" else "alunan/exports",
                  {"textDocument": self.document, **params}, 2)

    def test_definition_translates_both_files_and_checks_dependency_bytes(self):
        self.start_queries()
        target = self.root.parent / "dep #é.alu"
        data = "π\r\n😀pub fn bad()".encode()
        target.write_bytes(data)
        label = {"path": str(target), "start": 15, "end": 18,
                 "sha256": hashlib.sha256(data).hexdigest()}
        cursor = {"line": 1, "character": 4}
        self.query("definition", 14, label, position=cursor)
        self.assertEqual(self.receive()["result"], {
            "uri": target.as_uri(), "sha256": label["sha256"],
            "range": {"start": {"line": 1, "character": 9},
                      "end": {"line": 1, "character": 12}},
        })
        target.write_bytes(data.replace(b"bad", b"new"))
        self.query("definition", 14, label, position=cursor)
        self.assertEqual(self.receive()["error"]["code"], -32801)
        self.query("definition", 14, None, position=cursor)
        self.assertIsNone(self.receive()["result"])
        self.query("definition", 14, None, position={"line": 1, "character": 2})
        self.assertEqual(self.receive()["error"]["code"], -32602)
        self.assertFalse((self.root / "started").exists())

    def test_exports_require_a_current_document_and_a_successful_locked_check(self):
        self.start_queries()
        self.query("exports", "crate::routes", ["Route", "decode"], module="crate::routes")
        self.assertEqual(self.receive()["result"], ["Route", "decode"])
        (self.root / "exit").write_text("1")
        self.query("exports", "dep", ["old"], module="dep")
        self.assertIn("error", self.receive())
        self.document["version"] = 0
        self.query("exports", "dep", ["old"], module="dep")
        self.assertEqual(self.receive()["error"]["code"], -32801)
        self.assertFalse((self.root / "started").exists())

    def test_changed_source_discards_query_reply(self):
        self.start_queries()
        wait = self.root / "wait"
        wait.touch()
        self.query("exports", "dep", ["old"], module="dep")
        self.wait_for_compiler()
        self.source.write_text(self.text)
        wait.unlink()
        self.assertEqual(self.receive()["error"]["code"], -32801)

    def test_edit_invalidates_pending_definition_before_compiler_returns(self):
        self.start_queries()
        wait = self.root / "wait"
        wait.touch()
        self.addCleanup(wait.unlink)
        self.query("definition", 13, None, position={"line": 1, "character": 3})
        self.wait_for_compiler()
        self.change("edited")
        replies = [self.receive(), self.receive()]
        reply = next(m for m in replies if m.get("id") == 2)
        self.assertEqual(reply["error"]["code"], -32801)

    def test_missing_manifest_cannot_select_an_ancestor_package(self):
        (self.root / "alunan.toml").rename(self.root.parent / "alunan.toml")
        self.initialize()
        self.open()
        self.assertEqual(self.diagnostics(1), [])
        self.assertIn("alunan.toml", self.message())
        self.assertFalse((self.root / "started").exists())

    def test_root_must_match_and_document_cannot_follow_a_symlink_outside_it(self):
        self.send("initialize", {"rootUri": self.root.parent.as_uri()}, 1)
        self.assertEqual(self.receive()["error"]["code"], -32602)
        self.initialize()
        link = self.root / "link.alu"
        outside = self.root.parent / "outside.alu"
        outside.write_text(self.text)
        link.symlink_to(outside)
        self.uri = link.as_uri()
        self.open()
        self.assertEqual(self.diagnostics(1), [])
        self.assertIn("root", self.message().lower())
        self.assertFalse((self.root / "started").exists())


class WatchedDiagnostics(Protocol):
    def setUp(self):
        super().setUp()
        self.dependency = self.root.parent / "dep #é.alu"
        self.dependency.write_text("original")
        self.start_server(self.dependency)
        self.initialize()

    def replace_dependency(self, text):
        replacement = self.dependency.with_suffix(".tmp")
        replacement.write_text(text)
        replacement.replace(self.dependency)

    def assert_cancelled(self, pid):
        deadline = time.monotonic() + 5
        while True:
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                return
            self.assertLess(time.monotonic(), deadline, f"compiler {pid} still running")
            time.sleep(0.01)

    def test_dependency_change_supersedes_a_pending_check_at_the_same_version(self):
        self.report(1, [self.error])
        wait = self.root / "wait"
        wait.touch()
        self.open()
        pending = self.wait_for_compiler()
        (self.root / "started").unlink()
        self.report(1, [dict(self.error, message="new signature")])
        self.replace_dependency("modified")
        self.assertNotEqual(pending, self.wait_for_compiler())
        self.assert_cancelled(pending)
        wait.unlink()
        errors = self.diagnostics(1)
        if not errors:
            errors = self.diagnostics(1)
        self.assertEqual([e["message"] for e in errors], ["new signature"])
        self.shutdown()

    def test_close_cancels_the_watched_recheck_without_a_late_message(self):
        self.report(0, [])
        self.open()
        self.assertEqual(self.diagnostics(1), [])
        (self.root / "started").unlink()
        self.report(2, [], "stale failure")
        (self.root / "wait").touch()
        self.replace_dependency("modified")
        pending = self.wait_for_compiler()
        if select.select([self.server.stdout], [], [], 0)[0]:
            self.assertEqual(self.diagnostics(1), [])
        self.send("textDocument/didClose", {"textDocument": {"uri": self.uri}})
        self.assertEqual(self.diagnostics(1), [])
        self.assert_cancelled(pending)
        (self.root / "wait").unlink()
        (self.root / "started").unlink()
        self.replace_dependency("closed")
        self.assertFalse(select.select([self.server.stdout], [], [], 0.5)[0])
        self.shutdown()
        self.assertFalse((self.root / "started").exists())


if __name__ == "__main__":
    unittest.main()
