import json
import select
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SERVER = Path(__file__).with_name("diagnostics.py").resolve()


class Diagnostics(unittest.TestCase):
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
        compiler = Path(tmp.name) / "alunan"
        compiler.write_text(f"""#!{sys.executable} -I
from pathlib import Path
import sys, time
assert sys.argv[1:] == ["check", "--json", "--locked"]
Path("started").touch()
while Path("wait").exists():
    time.sleep(0.01)
print(Path("stdout").read_text())
print(Path("stderr").read_text(), file=sys.stderr)
sys.exit(int(Path("exit").read_text()))
""")
        compiler.chmod(0o700)
        self.server = subprocess.Popen(
            [sys.executable, "-I", SERVER, compiler, self.root],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            bufsize=0,
        )
        self.addCleanup(self.stop)

    def stop(self):
        if self.server.poll() is None:
            self.server.kill()
        self.server.wait()
        self.server.stdin.close()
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
        self.send("shutdown", request=2)
        self.assertEqual(self.receive(), {"jsonrpc": "2.0", "id": 2, "result": None})
        self.send("exit")
        self.assertEqual(self.server.wait(timeout=5), 0)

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
        deadline = time.monotonic() + 5
        while not (self.root / "started").exists():
            self.assertLess(time.monotonic(), deadline)
            time.sleep(0.01)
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


if __name__ == "__main__":
    unittest.main()
