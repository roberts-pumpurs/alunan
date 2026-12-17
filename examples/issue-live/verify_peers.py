# /// script
# requires-python = ">=3.11"
# dependencies = ["websockets==17.4"]
# ///
"""Exercise the event listener with independent loopback peers."""

import asyncio
import io
import logging
import socket
from collections import Counter
from contextlib import AsyncExitStack

from live import MAX_PEERS, QUEUE_SIZE, Subscribers
from websockets.asyncio.client import connect
from websockets.exceptions import ConnectionClosed, InvalidMessage, InvalidStatus

READER = b"Bearer test-reader"
EDITOR = b"Bearer test-editor"
AUTH = [("Authorization", READER.decode())]
EDITOR_AUTH = [("Authorization", EDITOR.decode())]
CLIENT_LOG = logging.getLogger("issue-live.test-client")
CLIENT_LOG.disabled = True


def subscribe(address, headers=AUTH, path="/events", **options):
    host, port = address
    return connect(
        f"ws://{host}:{port}{path}", additional_headers=headers,
        logger=CLIENT_LOG, proxy=None, close_timeout=1, **options,
    )


async def rejected(address, headers, status, path="/events"):
    try:
        async with subscribe(address, headers, path):
            raise AssertionError("unexpected upgrade")
    except InvalidStatus as error:
        if error.response.status_code != status or READER in error.response.body:
            raise AssertionError("wrong or unsafe rejection") from None


async def received(peer, body):
    message = await peer.recv()
    if not isinstance(message, str) or message.encode() != body:
        raise AssertionError("expected the next edit as an unchanged text frame")


async def disconnected(peer):
    try:
        await peer.recv()
    except ConnectionClosed:
        return
    raise AssertionError("unexpected event before disconnect")


async def sessions():
    allowed = {READER, EDITOR}

    async def authorize(field):
        if field == b"error":
            raise ValueError(READER)
        return field in allowed

    records = []
    events = Subscribers(record=records.append)
    async with events.listen(authorize) as address:
        await rejected(address, [], 401)
        await rejected(address, AUTH + [("authorization", READER.decode())], 401)
        await rejected(address, [("Authorization", "invalid")], 401)
        await rejected(address, [("Authorization", "error")], 401)
        await rejected(address, AUTH, 404, "/events?since=1")
        await rejected(address, AUTH, 404, "/other")
        events.publish(b"before")
        async with subscribe(address) as reader:
            events.publish(b"first")
            await received(reader, b"first")
            if "Sec-WebSocket-Extensions" in reader.response.headers:
                raise AssertionError("negotiated an extension")
            async with subscribe(address, EDITOR_AUTH) as editor:
                bodies = ['{ "title": "Rīga" }'.encode(), b"second", b"second", b"last"]
                for body in bodies:
                    events.publish(body)
                for body in bodies:
                    await received(reader, body)
                    await received(editor, body)
                allowed.remove(READER)
                events.publish(b"editor only")
                await disconnected(reader)
                await received(editor, b"editor only")
                await rejected(address, AUTH, 401)
                await editor.send("unexpected")
                await disconnected(editor)
    if Counter(records) != {"denied": 6, "subscribed": 2, "sent": 10}:
        raise AssertionError("incorrect authorization or delivery counts")


async def pending_authorization():
    pending = False

    async def authorize(field):
        if field == READER and pending:
            await asyncio.Future()
        return field in (READER, EDITOR)

    records = []
    events = Subscribers(record=records.append)
    async with (
        events.listen(authorize) as address,
        subscribe(address) as reader,
        subscribe(address, EDITOR_AUTH) as editor,
    ):
        pending = True
        for index in range(QUEUE_SIZE + 2):
            body = str(index).encode()
            events.publish(body)
            await received(editor, body)
        async with asyncio.timeout(1):
            await disconnected(reader)
        if records.count("slow") != 1:
            raise AssertionError("expected one slow reader")
        for _ in range(QUEUE_SIZE + 3):
            events.publish(b"burst")
        await disconnected(editor)
        if records.count("slow") != 2:
            raise AssertionError("expected one more slow peer after repeated overflow")


async def cancelled_authorization():
    async def authorize(field):
        raise asyncio.CancelledError

    records = []
    events = Subscribers(record=records.append)
    async with events.listen(authorize) as address, asyncio.timeout(3):
        try:
            async with subscribe(address):
                raise AssertionError("upgraded after cancellation")
        except (InvalidMessage, ConnectionError):
            pass
    if records:
        raise AssertionError("cancelled authorization produced a decision")


async def capacity():
    async def authorize(field):
        return field == READER

    events = Subscribers()
    async with events.listen(authorize) as address, AsyncExitStack() as stack:
        for _ in range(MAX_PEERS - 1):
            await stack.enter_async_context(subscribe(address))
        peer = await subscribe(address)
        try:
            async with subscribe(address):
                raise AssertionError("admitted an excess peer")
        except (InvalidMessage, OSError):
            pass
        peer.transport.abort()
        await peer.wait_closed()
        async with asyncio.timeout(2):
            while True:
                try:
                    replacement = await stack.enter_async_context(subscribe(address))
                    break
                except (InvalidMessage, OSError):
                    await asyncio.sleep(0.01)
        events.publish(b"after EOF")
        await received(replacement, b"after EOF")


async def paused_reader():
    async def authorize(field):
        return field in (READER, EDITOR)

    events = Subscribers()
    async with events.listen(authorize) as address:
        sock = socket.socket()
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1024)
        sock.setblocking(False)
        await asyncio.get_running_loop().sock_connect(sock, address)
        async with subscribe(address, sock=sock) as slow, subscribe(address) as fast:
            slow.transport.pause_reading()
            try:
                for index in range(1024):
                    body = str(index).encode().ljust(6254)
                    events.publish(body)
                    await received(fast, body)
            finally:
                slow.transport.resume_reading()
            while True:
                try:
                    await slow.recv()
                except ConnectionClosed:
                    break
            events.publish(b"still live")
            await received(fast, b"still live")


async def shutdown():
    async def authorize(field):
        return field == READER

    events = Subscribers()
    async with events.listen(authorize) as address:
        peer = await subscribe(address)
        peer.transport.pause_reading()
        reader, writer = await asyncio.open_connection(*address)
        writer.write(b"GET /events HTTP/1.1\r\n")
        events.publish(b"pending")
    peer.transport.resume_reading()
    await peer.wait_closed()
    if await reader.read():
        raise AssertionError("upgraded an incomplete handshake")
    writer.close()
    await writer.wait_closed()


async def main():
    log = io.StringIO()
    logging.basicConfig(level=logging.DEBUG, stream=log, force=True)
    async with asyncio.timeout(30):
        await sessions()
        await pending_authorization()
        await cancelled_authorization()
        await capacity()
        await paused_reader()
        await shutdown()
    if any(field.decode() in log.getvalue() for field in (READER, EDITOR)):
        raise AssertionError("credential in debug log")


if __name__ == "__main__":
    asyncio.run(main())
