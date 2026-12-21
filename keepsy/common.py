from __future__ import annotations

import json
import logging
import random
import re
import threading
import time
from collections import deque
from typing import Any
from urllib.parse import urlparse

from prometheus_client import (
    CONTENT_TYPE_LATEST,
    CollectorRegistry,
    Counter,
    Gauge,
    Histogram,
    generate_latest,
)

REGISTRY = CollectorRegistry(auto_describe=False)

REQUESTS_TOTAL = Counter(
    "keepsy_requests_total", "Requests by domain and result", ["domain", "result"], registry=REGISTRY
)
REQUEST_LATENCY = Histogram(
    "keepsy_request_duration_seconds",
    "End to end request duration",
    ["domain"],
    buckets=(0.1, 0.25, 0.5, 1, 2, 5, 10, 20, 40, 60, 120, 240),
    registry=REGISTRY,
)
CHALLENGE_TOTAL = Counter(
    "keepsy_challenges_total", "Challenge outcomes by domain", ["domain", "outcome"], registry=REGISTRY
)
WORKER_MEMORY = Gauge("keepsy_worker_memory_bytes", "Worker resident memory", ["worker"], registry=REGISTRY)
WORKER_RESTARTS = Counter(
    "keepsy_worker_restarts_total", "Worker restarts by reason", ["worker", "reason"], registry=REGISTRY
)
WORKERS_ALIVE = Gauge("keepsy_workers_alive", "Number of alive workers", registry=REGISTRY)
CACHE_ENTRIES = Gauge("keepsy_cache_entries", "Cached clearance entries", registry=REGISTRY)
SESSION_COUNT = Gauge("keepsy_sessions", "Active sessions", registry=REGISTRY)
P50 = Gauge("keepsy_request_p50_seconds", "Rolling p50 latency", ["domain"], registry=REGISTRY)
P95 = Gauge("keepsy_request_p95_seconds", "Rolling p95 latency", ["domain"], registry=REGISTRY)


class _LatencyTracker:
    def __init__(self, size: int = 500):
        self.size = size
        self._series: dict[str, deque[float]] = {}
        self._lock = threading.Lock()

    def observe(self, domain: str, seconds: float) -> None:
        with self._lock:
            series = self._series.setdefault(domain, deque(maxlen=self.size))
            series.append(seconds)
            ordered = sorted(series)
            P50.labels(domain).set(ordered[int((len(ordered) - 1) * 0.50)])
            P95.labels(domain).set(ordered[int((len(ordered) - 1) * 0.95)])


LATENCY = _LatencyTracker()


class JsonFormatter(logging.Formatter):
    def format(self, record: logging.LogRecord) -> str:
        payload: dict[str, Any] = {
            "ts": time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(record.created))
            + f".{int(record.msecs):03d}Z",
            "level": record.levelname,
            "event": record.getMessage(),
        }
        fields = getattr(record, "fields", None)
        if isinstance(fields, dict):
            payload.update(fields)
        if record.exc_info:
            payload["exception"] = self.formatException(record.exc_info)
        return json.dumps(payload, ensure_ascii=False, default=str)


LOGGER = logging.getLogger("keepsy")


def setup_logging(level: str = "INFO", as_json: bool = True) -> None:
    LOGGER.handlers.clear()
    LOGGER.setLevel(getattr(logging, str(level).upper(), logging.INFO))
    LOGGER.propagate = False
    handler = logging.StreamHandler()
    handler.setFormatter(JsonFormatter() if as_json else logging.Formatter("%(asctime)s %(levelname)s %(message)s"))
    LOGGER.addHandler(handler)


def log(level: str, event: str, request_id: str | None = None, **fields: Any) -> None:
    if request_id is not None:
        fields["request_id"] = request_id
    LOGGER.log(getattr(logging, str(level).upper(), logging.INFO), event, extra={"fields": fields})


class KeepsyError(Exception):
    def __init__(self, message: str):
        super().__init__(message)
        self.message = message


def domain_of(url: str) -> str:
    return (urlparse(url).hostname or "").lower().rstrip(".")


def is_blacklisted(domain: str, patterns: list[str]) -> bool:
    for pattern in patterns or []:
        candidate = str(pattern).lower().lstrip("*").lstrip(".").rstrip(".")
        if not candidate:
            continue
        if domain == candidate or domain.endswith("." + candidate):
            return True
    return False


def proxy_string(proxy: Any) -> str:
    if not proxy:
        return ""
    if isinstance(proxy, dict):
        return str(proxy.get("server") or proxy.get("url") or "")
    return str(proxy)


def merge_cookies(*groups: list[dict] | None) -> list[dict]:
    merged: dict[tuple[str, str, str], dict] = {}
    for group in groups:
        for cookie in group or []:
            key = (str(cookie.get("name", "")), str(cookie.get("domain", "")), str(cookie.get("path", "/")))
            merged[key] = cookie
    return list(merged.values())


def jitter_sleep(mean_ms: float, sigma_ms: float) -> float:
    seconds = max(0.001, random.gauss(mean_ms, sigma_ms) / 1000.0)
    time.sleep(seconds)
    return seconds


def render_metrics() -> tuple[bytes, str]:
    return generate_latest(REGISTRY), CONTENT_TYPE_LATEST


IPV4_RE = re.compile(r"^(10\.|127\.|169\.254\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)")
