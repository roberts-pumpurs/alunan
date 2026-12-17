"""Saved Alunan diagnostics for one document in a trusted package."""

import asyncio
import json
import sys
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import unquote, urlsplit


@dataclass(frozen=True)
class Document:
    uri: str
    version: int
    text: str

    def publish(self, diagnostics, message=None):
        send(method="textDocument/publishDiagnostics", params={
            "uri": self.uri, "version": self.version, "diagnostics": diagnostics,
        })
        if message:
            send(method="window/showMessage", params={"type": 1, "message": message})


def read_message():
    stream = sys.stdin.buffer
    length = None
    while line := stream.readline():
        if line == b"\r\n":
            if length is None or length < 0:
                raise ValueError("Invalid Content-Length")
            return json.loads(stream.read(length).decode())
        name, value = line.split(b":", 1)
        if name.lower() == b"content-length":
            length = int(value)


def send(**fields):
    body = json.dumps(dict(jsonrpc="2.0", **fields)).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
    sys.stdout.buffer.flush()


def local_path(uri):
    url = urlsplit(uri)
    if url.scheme != "file" or url.netloc or url.query or url.fragment or not url.path.startswith("/"):
        raise ValueError("Expected a local file URI")
    return Path(unquote(url.path, errors="strict")).resolve()


def read_source(root, path):
    if not path.is_relative_to(root) or path.suffix != ".alu" or not path.is_file():
        raise ValueError("Expected an .alu file under the trusted package root")
    return path.read_bytes()


def normalized(text):
    return text.replace("\r\n", "\n")


def source_range(source, label):
    start, end = label["start"], label["end"]
    if not 0 <= start <= end <= len(source):
        raise ValueError("Invalid diagnostic range")

    def position(offset):
        prefix = source[:offset]
        line = prefix.rsplit(b"\n", 1)[-1].decode().removesuffix("\r")
        return {"line": prefix.count(b"\n"), "character": len(line.encode("utf-16-le")) // 2}

    return {"start": position(start), "end": position(end)}


def translate(root, selected, source, errors, related):
    diagnostics = []
    elsewhere = []
    for error in errors:
        if (root / error["path"]).resolve() != selected:
            elsewhere.append(f"{error['path']}: {error['message']}")
            continue
        diagnostic = {
            "range": source_range(source, error),
            "message": error["message"], "severity": 1, "source": "alunan",
        }
        if related and error["related"]:
            locations = []
            for label in error["related"]:
                path = (root / label["path"]).resolve()
                if not path.is_relative_to(root):
                    continue
                data = source if path == selected else read_source(root, path)
                locations.append({
                    "location": {"uri": path.as_uri(), "range": source_range(data, label)},
                    "message": label["message"],
                })
            diagnostic["relatedInformation"] = locations
        diagnostics.append(diagnostic)
    return diagnostics, "\n".join(elsewhere)


async def run_check(compiler, root):
    manifest = (root / "alunan.toml").resolve()
    if not manifest.is_relative_to(root) or not manifest.is_file():
        raise ValueError("Expected alunan.toml in the trusted package root")
    proc = await asyncio.create_subprocess_exec(
        compiler, "check", "--json", "--locked", cwd=root,
        stdin=asyncio.subprocess.DEVNULL,
        stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE,
    )
    try:
        stdout, stderr = await proc.communicate()
    except asyncio.CancelledError:
        with suppress(ProcessLookupError):
            proc.kill()
        await proc.wait()
        raise
    return proc.returncode, stdout, stderr.decode(errors="replace").strip()


async def check(compiler, root, doc, related):
    try:
        path = local_path(doc.uri)
        source = read_source(root, path)
        if normalized(source.decode()) != normalized(doc.text):
            doc.publish([], "Buffer differs from the saved file. Save it to check again.")
            return
        status, stdout, detail = await run_check(compiler, root)
        if local_path(doc.uri) != path or read_source(root, path) != source:
            doc.publish([], "The saved file changed during the check. Save it to check again.")
            return
        if status not in (0, 1):
            doc.publish([], f"Alunan check failed (exit {status}): {detail}")
            return
        report = json.loads(stdout)
        errors = report["diagnostics"]
        if report["version"] != 1 or not isinstance(errors, list) or (status == 0 and errors):
            raise ValueError("Invalid Alunan check report")
        if status == 1 and not errors:
            doc.publish([], f"Alunan proof failed: {detail}")
        else:
            doc.publish(*translate(root, path, source, errors, related))
    except (OSError, ValueError, TypeError, KeyError) as error:
        doc.publish([], f"Alunan check failed: {error}")


async def serve(compiler, root):
    phase = "starting"
    doc = pending = None
    loop = asyncio.get_running_loop()
    while msg := await loop.run_in_executor(None, read_message):
        method = msg.get("method")
        params = msg.get("params") or {}
        if method == "exit":
            break
        if "id" in msg:
            request = msg["id"]
            if phase == "starting" and method == "initialize":
                try:
                    if local_path(params.get("rootUri") or "") != root:
                        raise ValueError("Expected the trusted package root")
                except (ValueError, OSError) as error:
                    send(id=request, error={"code": -32602, "message": str(error)})
                    continue
                caps = params.get("capabilities", {}).get("textDocument", {})
                related = caps.get("publishDiagnostics", {}).get("relatedInformation", False)
                phase = "running"
                send(id=request, result={"capabilities": {
                    "positionEncoding": "utf-16",
                    "textDocumentSync": {
                        "openClose": True, "change": 1, "save": {"includeText": True},
                    },
                }})
            elif phase == "running" and method == "shutdown":
                phase = "shutdown"
                if pending:
                    pending.cancel()
                send(id=request, result=None)
            elif phase == "starting":
                send(id=request, error={"code": -32002, "message": "Server not initialized"})
            elif phase == "shutdown" or method == "initialize":
                send(id=request, error={"code": -32600, "message": "Invalid request"})
            else:
                send(id=request, error={"code": -32601, "message": "Method not found"})
            continue

        if phase != "running" or method not in (
            "textDocument/didOpen", "textDocument/didChange",
            "textDocument/didSave", "textDocument/didClose",
        ):
            continue
        item = params["textDocument"]
        uri = item["uri"]
        if method == "textDocument/didOpen":
            if doc:
                continue
            doc = Document(uri, item["version"], item["text"])
        elif not doc or doc.uri != uri:
            continue
        if pending:
            pending.cancel()
            with suppress(asyncio.CancelledError):
                await pending
            pending = None
        if method == "textDocument/didClose":
            doc.publish([])
            doc = None
        elif method == "textDocument/didChange":
            doc = Document(uri, item["version"], params["contentChanges"][-1]["text"])
            doc.publish([])
        elif method == "textDocument/didSave" and (
            normalized(params.get("text", doc.text)) != normalized(doc.text)
        ):
            doc.publish([], "Saved text differs from the current buffer.")
        else:
            pending = asyncio.create_task(check(compiler, root, doc, related))
    return 0 if phase == "shutdown" else 1


if __name__ == "__main__":
    compiler, root = map(Path, sys.argv[1:])
    if not compiler.is_absolute() or not root.is_absolute() or not root.is_dir():
        sys.exit("Expected absolute paths to alunan and a trusted package root")
    sys.exit(asyncio.run(serve(compiler, root.resolve())))
