"""Saved Alunan editor requests for one document in a trusted package."""

import asyncio
import hashlib
import json
import sys
from contextlib import suppress
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import unquote, urlsplit


class ContentChanged(Exception):
    pass


@dataclass(frozen=True)
class Document:
    uri: str
    version: int
    text: str

    def saved(self, root):
        path = local_path(self.uri)
        source = read_source(root, path)
        if normalized(source.decode()) != normalized(self.text):
            raise ContentChanged("Buffer differs from the saved file. Save it to check again.")
        return path, source

    def require_unchanged(self, root, path, source):
        if local_path(self.uri) != path or read_source(root, path) != source:
            raise ContentChanged("The saved file changed during the check. Save it to check again.")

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


def source_offset(source, position):
    line, character = position["line"], position["character"]
    if type(line) is not int or type(character) is not int or min(line, character) < 0:
        raise ValueError("Invalid UTF-16 position")
    lines = source.split(b"\n")
    if line >= len(lines):
        raise ValueError("Invalid line")
    text = lines[line].removesuffix(b"\r").decode().encode("utf-16-le")
    if 2 * character > len(text):
        raise ValueError("Invalid column")
    prefix = text[:2 * character].decode("utf-16-le")
    return sum(len(row) + 1 for row in lines[:line]) + len(prefix.encode())


def source_range(source, label):
    start, end = label["start"], label["end"]
    if not 0 <= start <= end <= len(source):
        raise ValueError("Invalid source range")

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


async def run(compiler, root, *args):
    manifest = (root / "alunan.toml").resolve()
    if not manifest.is_relative_to(root) or not manifest.is_file():
        raise ValueError("Expected alunan.toml in the trusted package root")
    proc = await asyncio.create_subprocess_exec(
        compiler, *args, cwd=root,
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
        path, source = doc.saved(root)
        status, stdout, detail = await run(compiler, root, "check", "--json", "--locked")
        doc.require_unchanged(root, path, source)
        if status not in (0, 1):
            return [], f"Alunan check failed (exit {status}): {detail}"
        report = json.loads(stdout)
        errors = report["diagnostics"]
        if report["version"] != 1 or not isinstance(errors, list) or (status == 0 and errors):
            raise ValueError("Invalid Alunan check report")
        if status == 1 and not errors:
            return [], f"Alunan proof failed: {detail}"
        return translate(root, path, source, errors, related)
    except ContentChanged as error:
        return [], str(error)
    except (OSError, ValueError, TypeError, KeyError) as error:
        return [], f"Alunan check failed: {error}"


def file_stamp(path):
    try:
        info = path.stat()
    except OSError:
        return None
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns


async def cancel(tasks):
    for task in tasks:
        task.cancel()
    if tasks:
        await asyncio.gather(*tasks, return_exceptions=True)


async def diagnostics(compiler, root, doc, related, watch):
    def snapshot():
        return tuple(map(file_stamp, watch))

    if not watch:
        doc.publish(*await check(compiler, root, doc, related))
        return

    while True:
        before = snapshot()
        task = asyncio.create_task(check(compiler, root, doc, related))
        try:
            while not task.done():
                await asyncio.wait([task], timeout=0.2)
                if snapshot() != before:
                    break
            else:
                errors, message = task.result()
                doc.publish(errors, message)
                while snapshot() == before:
                    await asyncio.sleep(0.2)
                if errors:
                    doc.publish([])
        finally:
            await cancel([task])


def definition(label):
    if label is None:
        return None
    target = Path(label["path"])
    if not target.is_absolute() or target.suffix != ".alu" or not target.is_file():
        raise ValueError("Expected an absolute .alu definition path")
    data = target.read_bytes()
    if hashlib.sha256(data).hexdigest() != label["sha256"]:
        raise ContentChanged("The definition changed during the check.")
    return {"uri": target.as_uri(), "range": source_range(data, label), "sha256": label["sha256"]}


async def query(compiler, root, doc, request, method, params):
    try:
        item = params["textDocument"]
        if not doc or item["uri"] != doc.uri or item.get("version", doc.version) != doc.version:
            raise ContentChanged("Expected the current document.")
        path, source = doc.saved(root)
        if method == "textDocument/definition":
            action, arg = "definition", str(source_offset(source, params["position"]))
        else:
            action, arg = "exports", params["module"]
            if not isinstance(arg, str) or not arg:
                raise ValueError("Expected a module path")
        status, stdout, detail = await run(compiler, root, "editor", "--locked", action, path, arg)
        doc.require_unchanged(root, path, source)
        if status:
            message = f"Alunan {action} failed (exit {status}): {detail}"
            send(id=request, error={"code": -32803, "message": message})
            return
        report = json.loads(stdout)
        if report["version"] != 1:
            raise ValueError("Invalid Alunan editor report")
        result = report[action]
        if action == "definition":
            result = definition(result)
        elif not isinstance(result, list) or not all(isinstance(name, str) for name in result):
            raise ValueError("Invalid Alunan exports")
        send(id=request, result=result)
    except asyncio.CancelledError:
        send(id=request, error={"code": -32801, "message": "The document changed."})
    except ContentChanged as error:
        send(id=request, error={"code": -32801, "message": str(error)})
    except (OSError, ValueError, TypeError, KeyError) as error:
        send(id=request, error={"code": -32602, "message": str(error)})


async def serve(compiler, root, watch):
    phase = "starting"
    doc = None
    pending = set()

    def start(coro):
        task = asyncio.create_task(coro)
        pending.add(task)
        task.add_done_callback(pending.discard)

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
                    "definitionProvider": True,
                    "textDocumentSync": {
                        "openClose": True, "change": 1, "save": {"includeText": True},
                    },
                }})
            elif phase == "running" and method == "shutdown":
                phase = "shutdown"
                await cancel(pending)
                send(id=request, result=None)
            elif phase == "starting":
                send(id=request, error={"code": -32002, "message": "Server not initialized"})
            elif phase == "shutdown" or method == "initialize":
                send(id=request, error={"code": -32600, "message": "Invalid request"})
            elif method in ("textDocument/definition", "alunan/exports"):
                start(query(compiler, root, doc, request, method, params))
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
        await cancel(pending)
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
            start(diagnostics(compiler, root, doc, related, watch))
    await cancel(pending)
    return 0 if phase == "shutdown" else 1


if __name__ == "__main__":
    compiler, root, *watch = map(Path, sys.argv[1:])
    if not compiler.is_absolute() or not root.is_absolute() or not root.is_dir():
        sys.exit("Expected absolute paths to alunan and a trusted package root")
    if any(not p.is_absolute() or p.suffix != ".alu" or not p.is_file() for p in watch):
        sys.exit("Expected absolute paths to .alu files to watch")
    sys.exit(asyncio.run(serve(compiler, root.resolve(), watch)))
