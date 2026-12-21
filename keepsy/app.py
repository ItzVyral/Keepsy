from __future__ import annotations

import random
import time
import uuid
from contextlib import asynccontextmanager
from typing import Any
from urllib.parse import urlparse

from fastapi import FastAPI, Request
from fastapi.responses import JSONResponse, PlainTextResponse

from . import __version__
from .common import (
    CACHE_ENTRIES,
    CHALLENGE_TOTAL,
    LATENCY,
    REQUEST_LATENCY,
    REQUESTS_TOTAL,
    KeepsyError,
    domain_of,
    is_blacklisted,
    log,
    merge_cookies,
    proxy_string,
    render_metrics,
    setup_logging,
)
from .config import Config, load_config
from .dryrun import dryrun
from .state import ClearanceCache, SessionStore
from .supervisor import Supervisor

CONFIG: Config | None = None
CACHE: ClearanceCache | None = None
SESSIONS: SessionStore | None = None
SUPERVISOR: Supervisor | None = None
STARTED_AT = time.time()


@asynccontextmanager
async def lifespan(app: FastAPI):
    global CONFIG, CACHE, SESSIONS, SUPERVISOR, STARTED_AT
    CONFIG = load_config()
    setup_logging(str(CONFIG.get("logging.level", "INFO")), bool(CONFIG.get("logging.json", True)))
    CACHE = ClearanceCache(CONFIG)
    SESSIONS = SessionStore(CONFIG)
    SUPERVISOR = None if CONFIG.get("dry_run", False) else Supervisor(CONFIG)
    STARTED_AT = time.time()
    log(
        "info",
        "service_ready",
        engine=CONFIG.get("browser.engine", "camoufox"),
        pool=CONFIG.get("pool.size", 4),
        dry_run=bool(CONFIG.get("dry_run", False)),
    )
    try:
        yield
    finally:
        if SUPERVISOR is not None:
            await SUPERVISOR.shutdown()
        log("info", "service_stopped")


app = FastAPI(lifespan=lifespan, docs_url=None, redoc_url=None, openapi_url=None)


def _cfg() -> Config:
    assert CONFIG is not None
    return CONFIG


def _rid(request: Request) -> str:
    header = str(_cfg().get("server.request_id_header", "X-Request-ID"))
    return request.headers.get(header) or uuid.uuid4().hex


def _envelope(payload: dict, request_id: str | None = None) -> dict:
    envelope = {
        "version": str(_cfg().get("server.version", __version__)),
        "timestamp": int(time.time() * 1000),
    }
    envelope.update(payload)
    del request_id
    return envelope


def _ok(solution: dict, max_timeout: int) -> dict:
    return _envelope({"status": "ok", "maxTimeout": int(max_timeout), "solution": solution})


def _error(message: str) -> dict:
    if not str(message).startswith("Error:"):
        message = f"Error: {message}"
    return _envelope({"status": "error", "message": str(message)})


def _authorized(request: Request) -> bool:
    token = str(_cfg().get("admin.token", "") or "")
    return not token or request.headers.get("X-Admin-Token") == token


def _check_url(url: str) -> tuple[str, str]:
    parsed = urlparse(url)
    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        raise KeepsyError(f"Bad URL: {url}")
    domain = domain_of(url)
    cfg = _cfg()
    if is_blacklisted(domain, list(cfg.get("security.blacklist", []) or [])):
        raise KeepsyError(f"Blacklisted domain: {domain}")
    return url, domain


@app.get("/health")
async def health() -> JSONResponse:
    cfg = _cfg()
    alive = SUPERVISOR.status()["alive"] if SUPERVISOR is not None else 1
    body = {
        "status": "ok" if alive > 0 else "degraded",
        "engine": "dry_run" if cfg.get("dry_run") else cfg.get("browser.engine"),
        "workers_alive": alive,
        "workers_configured": int(cfg.get("pool.size", 4)) if SUPERVISOR is not None else 0,
        "uptime_seconds": round(time.time() - STARTED_AT, 2),
        "version": cfg.get("server.version", __version__),
    }
    return JSONResponse(body, status_code=200 if alive > 0 else 503)


@app.get("/metrics")
async def metrics() -> PlainTextResponse:
    body, content_type = render_metrics()
    return PlainTextResponse(body.decode("utf-8"), media_type=content_type)


@app.get("/admin/cache")
async def admin_cache(request: Request) -> JSONResponse:
    if not _authorized(request):
        return JSONResponse({"error": "unauthorized"}, status_code=401)
    return JSONResponse(CACHE.stats())


@app.post("/admin/cache/purge")
async def admin_cache_purge(request: Request) -> JSONResponse:
    if not _authorized(request):
        return JSONResponse({"error": "unauthorized"}, status_code=401)
    try:
        body = await request.json()
    except Exception:
        body = {}
    domain = str(body.get("domain", "") or "") or None
    removed = CACHE.purge(domain)
    log("info", "admin_cache_purge", _rid(request), domain=domain, removed=removed)
    return JSONResponse({"removed": removed, "cache": CACHE.stats()})


@app.get("/admin/sessions")
async def admin_sessions(request: Request) -> JSONResponse:
    if not _authorized(request):
        return JSONResponse({"error": "unauthorized"}, status_code=401)
    return JSONResponse(SESSIONS.stats())


@app.post("/admin/sessions/purge")
async def admin_sessions_purge(request: Request) -> JSONResponse:
    if not _authorized(request):
        return JSONResponse({"error": "unauthorized"}, status_code=401)
    removed = SESSIONS.purge()
    log("info", "admin_sessions_purge", _rid(request), removed=removed)
    return JSONResponse({"removed": removed})


@app.get("/admin/workers")
async def admin_workers(request: Request) -> JSONResponse:
    if not _authorized(request):
        return JSONResponse({"error": "unauthorized"}, status_code=401)
    return JSONResponse(SUPERVISOR.status() if SUPERVISOR is not None else {"configured": 0, "alive": 0})


@app.post("/v1")
async def v1(request: Request) -> JSONResponse:
    request_id = _rid(request)
    started = time.monotonic()
    try:
        body = await request.json()
    except Exception:
        log("warning", "invalid_json", request_id)
        return JSONResponse(_error("Invalid JSON body"))
    if not isinstance(body, dict):
        return JSONResponse(_error("Invalid JSON body"))

    cmd = str(body.get("cmd", ""))
    log(
        "info",
        "request_received",
        request_id,
        cmd=cmd,
        session=body.get("session") or "",
        url=body.get("url") or "",
    )

    if cmd == "sessions.create":
        return JSONResponse(_sessions_create(body, request_id))
    if cmd == "sessions.destroy":
        return JSONResponse(_sessions_destroy(body, request_id))
    if cmd == "sessions.list":
        return JSONResponse(_envelope({"status": "ok", "sessions": SESSIONS.list()}))
    if cmd not in ("request.get", "request.post"):
        return JSONResponse(_error(f"Unknown command: {cmd}"))

    try:
        return JSONResponse(await _request(body, cmd, request_id, started))
    except KeepsyError as exc:
        log("warning", "request_rejected", request_id, error=exc.message)
        return JSONResponse(_error(exc.message))
    except Exception as exc:
        log("error", "request_failed", request_id, error=str(exc))
        return JSONResponse(_error(f"Internal error: {exc}"))


def _sessions_create(body: dict, request_id: str) -> dict:
    session_id = str(body.get("session") or "").strip() or uuid.uuid4().hex
    if SESSIONS.get(session_id) is not None:
        return _error("Session already exists")
    ttl = body.get("session_ttl_minutes")
    SESSIONS.create(session_id, None if ttl in (None, "") else float(ttl))
    log("info", "session_created", request_id, session=session_id)
    return _envelope({"status": "ok", "session": session_id})


def _sessions_destroy(body: dict, request_id: str) -> dict:
    session_id = str(body.get("session") or "").strip()
    if not session_id:
        return _error("Session not found")
    if not SESSIONS.destroy(session_id):
        return _error("Session not found")
    log("info", "session_destroyed", request_id, session=session_id)
    return _envelope({"status": "ok", "session": session_id})


async def _request(body: dict, cmd: str, request_id: str, started: float) -> dict:
    cfg = _cfg()
    url, domain = _check_url(str(body.get("url") or ""))
    max_timeout = int(body.get("maxTimeout") or cfg.get("timeouts.max_default", 180000))
    max_timeout = max(int(cfg.get("timeouts.min_default", 1000)), min(max_timeout, int(cfg.get("timeouts.max_default", 180000))))

    session_id = str(body.get("session") or "").strip()
    session = SESSIONS.get(session_id) if session_id else None
    if session_id and session is None:
        raise KeepsyError("Session not found")

    proxy = proxy_string(session.proxy if session and session.proxy else body.get("proxy"))
    proxy = proxy or proxy_string(cfg.get("proxies.default", ""))
    user_agents = list(cfg.get("user_agents", []) or [""])
    user_agent = (
        (session.user_agent if session else "")
        or str(body.get("user_agent") or "")
        or random.choice(user_agents)
    )

    cache_key = ClearanceCache.key(domain, proxy, user_agent)
    cached_cookies = CACHE.get(cache_key) if cfg.get("cache.enabled", True) else None
    cookies = merge_cookies(session.cookies if session else [], cached_cookies)

    headers = body.get("headers") or {}
    if not isinstance(headers, dict):
        headers = {}
    payload = {
        "url": url,
        "method": "POST" if cmd == "request.post" else "GET",
        "postData": str(body.get("postData", "") or ""),
        "headers": {str(key): str(value) for key, value in headers.items()},
        "proxy": proxy,
        "user_agent": user_agent,
        "cookies": cookies,
    }

    if cfg.get("dry_run", False):
        result = await dryrun(payload, cfg)
    else:
        timeout_seconds = max_timeout / 1000.0 + float(cfg.get("timeouts.rpc_margin", 5))
        result = await SUPERVISOR.submit(payload, timeout_seconds)

    if isinstance(result, dict) and result.get("error"):
        raise KeepsyError(str(result["error"]))

    elapsed = time.monotonic() - started
    status = int(result.get("status", 0))
    outcome = str(result.get("challenge_outcome", "none") or "none")
    REQUESTS_TOTAL.labels(domain, "success" if status < 400 else "http_error").inc()
    REQUEST_LATENCY.labels(domain).observe(elapsed)
    LATENCY.observe(domain, elapsed)
    if outcome != "none":
        CHALLENGE_TOTAL.labels(domain, outcome).inc()

    response_cookies = list(result.get("cookies") or [])
    clearance = [cookie for cookie in response_cookies if cookie.get("name") == "cf_clearance"]
    if clearance:
        expiry = max(float(cookie.get("expires", 0) or 0) for cookie in clearance)
        CACHE.put(cache_key, clearance, expiry)
    if status in {int(code) for code in cfg.get("cache.invalidate_statuses", [403, 503])}:
        CACHE.invalidate(domain=domain)
        log("warning", "clearance_invalidated", request_id, domain=domain, status=status)
    if session is not None:
        SESSIONS.update(session_id, response_cookies, proxy=proxy, user_agent=user_agent)

    max_bytes = int(cfg.get("security.max_response_bytes", 12000000))
    content = str(result.get("response") or "")
    if len(content.encode("utf-8", "ignore")) > max_bytes:
        content = content[:max_bytes] + "\n[truncated]"

    log(
        "info",
        "request_completed",
        request_id,
        domain=domain,
        status=status,
        challenge=outcome,
        elapsed_ms=int(elapsed * 1000),
        cache_hit=bool(cached_cookies and clearance and not outcome == "solved"),
    )

    if cfg.get("challenge.interactive", True) and outcome == "failed":
        interactive_url = str(result.get("interactive_url") or result.get("url") or url)
        solution = {
            "url": interactive_url,
            "status": status,
            "cookies": response_cookies,
            "userAgent": user_agent,
            "response": interactive_url,
            "message": f"Interactive challenge required: {interactive_url}",
        }
        return _ok(solution, max_timeout)

    solution = {
        "url": str(result.get("url") or url),
        "status": status,
        "cookies": response_cookies,
        "userAgent": user_agent,
        "response": "" if body.get("returnOnlyCookies") else content,
    }
    return _ok(solution, max_timeout)
