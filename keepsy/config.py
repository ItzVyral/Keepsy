from __future__ import annotations

import copy
import json
import os
import re
from typing import Any

import yaml

ENV_RE = re.compile(r"\$\{([A-Z0-9_]+)(?::([^}]*))?\}")

ENV_MAP: dict[str, str] = {
    "KEEPSY_HOST": "server.host",
    "KEEPSY_PORT": "server.port",
    "KEEPSY_VERSION": "server.version",
    "KEEPSY_ENGINE": "browser.engine",
    "KEEPSY_HEADLESS": "browser.headless",
    "KEEPSY_EXECUTABLE_PATH": "browser.executable_path",
    "KEEPSY_LAUNCH_PROXY": "browser.launch_proxy",
    "KEEPSY_POOL_SIZE": "pool.size",
    "KEEPSY_POOL_MAX_REQUESTS": "pool.max_requests",
    "KEEPSY_POOL_MAX_MINUTES": "pool.max_minutes",
    "KEEPSY_POOL_MAX_MEMORY_MB": "pool.max_memory_mb",
    "KEEPSY_HEALTH_INTERVAL": "pool.health_interval_seconds",
    "KEEPSY_QUEUE_SIZE": "pool.queue_size",
    "KEEPSY_TIMEOUT_NAVIGATION": "timeouts.navigation",
    "KEEPSY_TIMEOUT_CHALLENGE": "timeouts.challenge",
    "KEEPSY_TIMEOUT_TOKEN": "timeouts.token_wait",
    "KEEPSY_TIMEOUT_SETTLE": "timeouts.settle",
    "KEEPSY_MAX_TIMEOUT": "timeouts.max_default",
    "KEEPSY_BLACKLIST": "security.blacklist",
    "KEEPSY_MAX_RESPONSE_BYTES": "security.max_response_bytes",
    "KEEPSY_SESSION_TTL_MINUTES": "sessions.ttl_minutes",
    "KEEPSY_SESSION_PERSIST": "sessions.persist",
    "KEEPSY_SESSION_PERSIST_PATH": "sessions.persist_path",
    "KEEPSY_CACHE_ENABLED": "cache.enabled",
    "KEEPSY_CACHE_MAX_ENTRIES": "cache.max_entries",
    "KEEPSY_CHALLENGE_ENABLED": "challenge.enabled",
    "KEEPSY_INTERACTIVE": "challenge.interactive",
    "KEEPSY_USER_AGENTS": "user_agents",
    "KEEPSY_PROXY": "proxies.default",
    "KEEPSY_PROXY_POOL": "proxies.pool",
    "KEEPSY_DRY_RUN": "dry_run",
    "KEEPSY_LOG_LEVEL": "logging.level",
    "KEEPSY_METRICS": "metrics.enabled",
    "KEEPSY_ADMIN_TOKEN": "admin.token",
}


def _expand(value: Any) -> Any:
    if isinstance(value, str):
        return ENV_RE.sub(
            lambda m: os.environ.get(m.group(1), m.group(2) if m.group(2) is not None else ""),
            value,
        )
    if isinstance(value, list):
        return [_expand(item) for item in value]
    if isinstance(value, dict):
        return {key: _expand(item) for key, item in value.items()}
    return value


def _coerce(value: Any) -> Any:
    if not isinstance(value, str):
        return value
    raw = value.strip()
    if raw.startswith(("[", "{")):
        try:
            return json.loads(raw)
        except json.JSONDecodeError:
            return value
    low = raw.lower()
    if low in ("true", "yes", "on", "1"):
        return True
    if low in ("false", "no", "off", "0"):
        return False
    if re.fullmatch(r"-?\d+", raw):
        return int(raw)
    if re.fullmatch(r"-?\d+\.\d+", raw):
        return float(raw)
    return value


def _set_path(data: dict, dotted: str, value: Any) -> None:
    parts = dotted.split(".")
    node = data
    for part in parts[:-1]:
        child = node.get(part)
        if not isinstance(child, dict):
            child = {}
            node[part] = child
        node = child
    node[parts[-1]] = value


def _deep_merge(base: dict, override: dict) -> dict:
    result = copy.deepcopy(base)
    for key, value in override.items():
        current = result.get(key)
        if isinstance(current, dict) and isinstance(value, dict):
            result[key] = _deep_merge(current, value)
        else:
            result[key] = copy.deepcopy(value)
    return result


class Config:
    def __init__(self, data: dict):
        self.data = data

    def get(self, dotted: str, default: Any = None) -> Any:
        node: Any = self.data
        for part in dotted.split("."):
            if not isinstance(node, dict) or part not in node:
                return default
            node = node[part]
        return node

    def dump(self) -> dict:
        return copy.deepcopy(self.data)


def load_config(path: str | None = None) -> Config:
    filename = path or os.environ.get("KEEPSY_CONFIG", "config.yaml")
    with open(filename, "r", encoding="utf-8") as handle:
        data = yaml.safe_load(handle) or {}
    if not isinstance(data, dict):
        raise RuntimeError("config root must be a mapping")
    data = _expand(data)
    for env_name, dotted in ENV_MAP.items():
        if env_name in os.environ:
            _set_path(data, dotted, _coerce(os.environ[env_name]))
    overrides = os.environ.get("KEEPSY_CONFIG_OVERRIDES")
    if overrides:
        data = _deep_merge(data, _expand(json.loads(overrides)))
    return Config(data)
