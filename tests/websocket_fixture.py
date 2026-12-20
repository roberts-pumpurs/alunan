"""Stage the WebSocket package with its locked source dependencies."""

import shutil
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "examples/websocket"


def copy_websocket(root):
    for package in (APP, APP.parent / "base64", APP.parent / "handshake-digest", APP.parent / "runtime"):
        dest = root / package.name
        shutil.copytree(package / "src", dest / "src")
        shutil.copy(package / "alunan.toml", dest)
    return root / APP.name
