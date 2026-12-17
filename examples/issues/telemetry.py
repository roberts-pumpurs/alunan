"""Local counts and recent events for one tracker's event loop."""

from collections import Counter, deque

HTTP_EVENTS = {
    b"200": "http_200",
    b"201": "http_201",
    b"400": "http_400",
    b"401": "http_401",
    b"403": "http_403",
    b"404": "http_404",
    b"412": "http_412",
    b"500": "http_500",
    b"503": "http_503",
}

_EVENTS = frozenset({
    "started", "stopped", "failed", "http_busy", "http_abandoned",
    *HTTP_EVENTS.values(), "edited",
    "subscribed", "denied", "sent", "slow",
})


class Telemetry:
    def __init__(self):
        self._counts = Counter()
        self._recent = deque(maxlen=64)

    def record(self, name: str) -> None:
        if type(name) is not str or name not in _EVENTS:
            raise ValueError("unknown tracker event")
        self._counts[name] += 1
        self._recent.append(name)

    def snapshot(self):
        return {
            "counts": dict(self._counts),
            "recent": [{"event": name} for name in self._recent],
        }
