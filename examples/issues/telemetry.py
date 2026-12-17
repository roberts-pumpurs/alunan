"""Local counts and recent events for one tracker's event loop."""

from collections import Counter, deque

_EVENTS = frozenset({
    "started", "stopped", "failed", "http_busy", "http_abandoned",
    "http_200", "http_201", "http_400", "http_401", "http_403",
    "http_404", "http_412", "http_500", "http_503", "edited",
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
