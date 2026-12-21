from __future__ import annotations

import base64
import hashlib
import json
import os
import tempfile
import threading
import time
from collections import OrderedDict
from dataclasses import dataclass, field
from typing import Any

from .common import CACHE_ENTRIES, SESSION_COUNT
from .config import Config


class ClearanceCache:
    def __init__(self, cfg: Config):
        self.enabled = bool(cfg.get("cache.enabled", True))
        self.max_entries = max(1, int(cfg.get("cache.max_entries", 256)))
        self.min_ttl = float(cfg.get("cache.min_ttl_seconds", 30))
        self.max_ttl = float(cfg.get("cache.max_ttl_seconds", 86400))
        self._entries: OrderedDict[tuple[str, str, str], dict] = OrderedDict()
        self._lock = threading.RLock()

    @staticmethod
    def key(domain: str, proxy: str, user_agent: str) -> tuple[str, str, str]:
        return (str(domain).lower().rstrip("."), str(proxy or ""), str(user_agent))

    def get(self, key: tuple[str, str, str]) -> list[dict] | None:
        if not self.enabled:
            return None
        now = time.time()
        with self._lock:
            entry = self._entries.get(key)
            if entry is None:
                return None
            if float(entry["expires"]) <= now:
                del self._entries[key]
                CACHE_ENTRIES.set(len(self._entries))
                return None
            self._entries.move_to_end(key)
            return [dict(cookie) for cookie in entry["cookies"]]

    def put(self, key: tuple[str, str, str], cookies: list[dict], expires_at: float) -> None:
        if not self.enabled or not cookies:
            return
        now = time.time()
        expires = float(expires_at)
        if expires <= now:
            expires = now + self.max_ttl
        expires = min(max(expires, now + self.min_ttl), now + self.max_ttl)
        with self._lock:
            self._entries[key] = {"cookies": [dict(c) for c in cookies], "expires": expires}
            self._entries.move_to_end(key)
            while len(self._entries) > self.max_entries:
                self._entries.popitem(last=False)
            CACHE_ENTRIES.set(len(self._entries))

    def invalidate(self, domain: str | None = None, proxy: str | None = None, user_agent: str | None = None) -> int:
        removed = 0
        with self._lock:
            for key in list(self._entries):
                if domain is not None and key[0] != domain.lower().rstrip("."):
                    continue
                if proxy is not None and key[1] != proxy:
                    continue
                if user_agent is not None and key[2] != user_agent:
                    continue
                del self._entries[key]
                removed += 1
            CACHE_ENTRIES.set(len(self._entries))
        return removed

    def purge(self, domain: str | None = None) -> int:
        return self.invalidate(domain=domain)

    def stats(self) -> dict:
        with self._lock:
            now = time.time()
            return {
                "enabled": self.enabled,
                "entries": len(self._entries),
                "max_entries": self.max_entries,
                "domains": sorted({key[0] for key in self._entries}),
                "expires_in_seconds": {
                    f"{k[0]}|{k[1]}|{hashlib.sha1(k[2].encode()).hexdigest()[:8]}": max(
                        0, round(float(v["expires"]) - now, 2)
                    )
                    for k, v in self._entries.items()
                },
            }


@dataclass
class Session:
    id: str
    cookies: list[dict] = field(default_factory=list)
    proxy: str = ""
    user_agent: str = ""
    expires_at: float = 0.0
    created_at: float = field(default_factory=time.time)
    ttl: float = 0.0

    def to_dict(self) -> dict:
        return {
            "id": self.id,
            "cookies": self.cookies,
            "proxy": self.proxy,
            "user_agent": self.user_agent,
            "expires_at": self.expires_at,
            "created_at": self.created_at,
            "ttl": self.ttl,
        }

    @classmethod
    def from_dict(cls, data: dict) -> "Session":
        return cls(
            id=str(data.get("id", "")),
            cookies=list(data.get("cookies", []) or []),
            proxy=str(data.get("proxy", "") or ""),
            user_agent=str(data.get("user_agent", "") or ""),
            expires_at=float(data.get("expires_at", 0) or 0),
            created_at=float(data.get("created_at", time.time()) or time.time()),
            ttl=float(data.get("ttl", 0) or 0),
        )


class SessionStore:
    def __init__(self, cfg: Config):
        self.cfg = cfg
        self.ttl = float(cfg.get("sessions.ttl_minutes", 60)) * 60.0
        self.sliding = bool(cfg.get("sessions.sliding_ttl", True))
        self.max_sessions = max(1, int(cfg.get("sessions.max_sessions", 128)))
        self.persist = bool(cfg.get("sessions.persist", False))
        self.path = str(cfg.get("sessions.persist_path", "data/sessions.enc"))
        self._sessions: dict[str, Session] = {}
        self._lock = threading.RLock()
        self._fernet = self._load_key() if self.persist else None
        if self.persist:
            self._load()

    def _load_key(self) -> Any:
        from cryptography.fernet import Fernet

        env_name = str(self.cfg.get("sessions.encryption_key_env", "KEEPSY_SESSION_KEY"))
        raw = os.environ.get(env_name)
        if raw:
            try:
                Fernet(raw.encode())
                return Fernet(raw.encode())
            except Exception:
                digest = hashlib.sha256(raw.encode()).digest()
                return Fernet(base64.urlsafe_b64encode(digest))
        directory = os.path.dirname(self.path) or "data"
        os.makedirs(directory, exist_ok=True)
        key_path = os.path.join(directory, ".key")
        if os.path.exists(key_path):
            with open(key_path, "rb") as handle:
                return Fernet(handle.read().strip())
        key = Fernet.generate_key()
        with open(key_path, "wb") as handle:
            handle.write(key)
        return Fernet(key)

    def _refresh(self, session: Session) -> None:
        if self.sliding:
            session.expires_at = time.time() + session.ttl

    def create(self, session_id: str, ttl_minutes: float | None = None) -> Session:
        ttl = float(ttl_minutes) * 60.0 if ttl_minutes is not None else self.ttl
        session = Session(
            id=session_id,
            ttl=ttl,
            expires_at=time.time() + ttl,
            created_at=time.time(),
        )
        with self._lock:
            self.purge_expired()
            if len(self._sessions) >= self.max_sessions:
                oldest = min(self._sessions.values(), key=lambda item: item.created_at)
                del self._sessions[oldest.id]
            self._sessions[session_id] = session
            SESSION_COUNT.set(len(self._sessions))
            self._save()
        return session

    def get(self, session_id: str | None) -> Session | None:
        if not session_id:
            return None
        with self._lock:
            session = self._sessions.get(session_id)
            if session is None:
                return None
            if session.expires_at <= time.time():
                del self._sessions[session_id]
                SESSION_COUNT.set(len(self._sessions))
                self._save()
                return None
            self._refresh(session)
            return session

    def destroy(self, session_id: str) -> bool:
        with self._lock:
            existed = self._sessions.pop(session_id, None) is not None
            SESSION_COUNT.set(len(self._sessions))
            if existed:
                self._save()
            return existed

    def update(self, session_id: str, cookies: list[dict], proxy: str = "", user_agent: str = "") -> None:
        with self._lock:
            session = self._sessions.get(session_id)
            if session is None:
                return
            session.cookies = [dict(cookie) for cookie in cookies]
            if proxy:
                session.proxy = proxy
            if user_agent:
                session.user_agent = user_agent
            self._refresh(session)
            self._save()

    def list(self) -> list[str]:
        with self._lock:
            self.purge_expired()
            return sorted(self._sessions)

    def purge_expired(self) -> int:
        now = time.time()
        removed = 0
        with self._lock:
            for session_id in list(self._sessions):
                if self._sessions[session_id].expires_at <= now:
                    del self._sessions[session_id]
                    removed += 1
            SESSION_COUNT.set(len(self._sessions))
        return removed

    def purge(self) -> int:
        with self._lock:
            count = len(self._sessions)
            self._sessions.clear()
            SESSION_COUNT.set(0)
            self._save()
            return count

    def stats(self) -> dict:
        with self._lock:
            return {
                "count": len(self._sessions),
                "persist": self.persist,
                "sessions": [
                    {
                        "id": session.id,
                        "proxy": session.proxy,
                        "expires_in_seconds": max(0, round(session.expires_at - time.time(), 2)),
                        "cookies": len(session.cookies),
                    }
                    for session in self._sessions.values()
                ],
            }

    def _save(self) -> None:
        if not self.persist or self._fernet is None:
            return
        payload = json.dumps(
            {"sessions": [session.to_dict() for session in self._sessions.values()]},
            ensure_ascii=False,
        ).encode("utf-8")
        token = self._fernet.encrypt(payload)
        directory = os.path.dirname(self.path) or "data"
        os.makedirs(directory, exist_ok=True)
        descriptor, temporary = tempfile.mkstemp(dir=directory, prefix=".sessions-", suffix=".tmp")
        try:
            with os.fdopen(descriptor, "wb") as handle:
                handle.write(token)
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, self.path)
        finally:
            if os.path.exists(temporary):
                os.unlink(temporary)

    def _load(self) -> None:
        if self._fernet is None or not os.path.exists(self.path):
            return
        try:
            with open(self.path, "rb") as handle:
                payload = json.loads(self._fernet.decrypt(handle.read()).decode("utf-8"))
            for raw in payload.get("sessions", []):
                session = Session.from_dict(raw)
                if session.expires_at > time.time() and session.id:
                    self._sessions[session.id] = session
            SESSION_COUNT.set(len(self._sessions))
        except Exception as exc:
            from .common import log

            log("error", "session_store_load_failed", error=str(exc))
