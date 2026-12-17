"""Loopback WebSocket delivery for the tracker's synchronous edit callback."""

import asyncio
import logging
from collections.abc import Callable
from contextlib import asynccontextmanager

from websockets.asyncio.server import ServerConnection, serve
from websockets.exceptions import ConnectionClosed

MAX_PEERS = 32
QUEUE_SIZE = 16
PEER_SECONDS = 2

_LOG = logging.Logger("issue-live")  # noqa: LOG001 - Keep header traces outside the logging registry.
_LOG.disabled = True


class Subscribers:
    def __init__(self, *, record: Callable[[str], None] = lambda _: None):
        self._peers = set()
        self._record = record

    def publish(self, body: bytes):
        for peer in self._peers:
            try:
                peer.queue.put_nowait(body)
            except asyncio.QueueFull:
                peer.abort_slow()

    @asynccontextmanager
    async def listen(self, authorize_live):
        peers = self._peers
        record = self._record

        class Peer(ServerConnection):
            deadline = None

            def connection_made(self, transport):
                super().connection_made(transport)
                # websockets 17.4 registers the handler before reading the handshake.
                if len(self.server.handler_tasks) > MAX_PEERS:
                    transport.abort()

            def abort_slow(self):
                if not self.transport.is_closing():
                    self.transport.abort()
                    record("slow")

            def pause_writing(self):
                super().pause_writing()
                self.deadline = self.loop.call_later(PEER_SECONDS, self.abort_slow)

            def resume_writing(self):
                self.deadline.cancel()
                super().resume_writing()

            def connection_lost(self, exc):
                if self.deadline is not None:
                    self.deadline.cancel()
                peers.discard(self)
                super().connection_lost(exc)

        async def authorized(peer):
            try:
                async with asyncio.timeout(PEER_SECONDS):
                    return await authorize_live(peer.field) is True
            except asyncio.CancelledError:
                peer.transport.abort()
                raise
            except Exception:  # noqa: BLE001 - Deny on any callback failure without logging credentials.
                return False

        async def subscribe(peer, request, response):
            fields = request.headers.get_all("Authorization")
            if fields:
                del request.headers["Authorization"]
            if request.path != "/events":
                return peer.respond(404, "Not found\n")
            if response.status_code != 101:
                return response
            peer.field = fields[0].encode("latin-1") if len(fields) == 1 else b""
            if not peer.field or not await authorized(peer):
                record("denied")
                denied = peer.respond(401, "Unauthorized\n")
                denied.headers["WWW-Authenticate"] = "Bearer"
                return denied
            if not peer.transport.is_closing():
                peer.queue = asyncio.Queue(QUEUE_SIZE)
                peers.add(peer)
                record("subscribed")
            return response

        async def send_edits(peer):
            try:
                while True:
                    body = await peer.queue.get()
                    if not await authorized(peer):
                        record("denied")
                        await peer.close(1008)
                        return
                    await peer.send(body, text=True)
                    record("sent")
            except ConnectionClosed:
                pass

        async def session(peer):
            async with asyncio.TaskGroup() as tasks:
                sender = tasks.create_task(send_edits(peer))
                try:
                    async for _ in peer.recv_streaming(decode=False):
                        await peer.close(1008)
                        break
                except ConnectionClosed:
                    pass
                finally:
                    sender.cancel()

        async with serve(
            session, "127.0.0.1", 0, create_connection=Peer, process_response=subscribe,
            compression=None, logger=_LOG, open_timeout=PEER_SECONDS, close_timeout=1,
            max_size=1024, max_queue=1, backlog=MAX_PEERS,
        ) as server:
            yield server.sockets[0].getsockname()
