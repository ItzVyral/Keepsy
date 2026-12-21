from __future__ import annotations

import asyncio
import random
import time
from collections import OrderedDict
from typing import Any

from .challenge import is_challenged, solve
from .common import log
from .config import Config
from .engines import BrowserEngine, create_engine


class Worker:
    def __init__(self, wid: int, cfg: Config, tasks: Any, results: Any):
        self.wid = wid
        self.cfg = cfg
        self.tasks = tasks
        self.results = results
        self.engine: BrowserEngine = create_engine(cfg)
        self.contexts: OrderedDict[tuple[str, str], dict] = OrderedDict()
        self.max_requests = max(1, int(cfg.get("pool.max_requests", 25)))
        self.max_seconds = float(cfg.get("pool.max_minutes", 30)) * 60.0

    async def run(self) -> None:
        await self.engine.start()
        log("info", "worker_ready", worker=self.wid, engine=self.engine.name)
        while True:
            task = await asyncio.to_thread(self.tasks.get)
            if not isinstance(task, dict) or task.get("cmd") == "shutdown":
                break
            started = time.monotonic()
            request_id = task.get("request_id")
            try:
                result = await self._handle(task.get("payload") or {}, request_id)
            except Exception as exc:
                log("error", "worker_task_error", request_id, worker=self.wid, error=str(exc))
                result = {"error": str(exc)}
            result["elapsed_ms"] = int((time.monotonic() - started) * 1000)
            result["worker"] = self.wid
            await asyncio.to_thread(self.results.put, {"id": task.get("id"), "wid": self.wid, "result": result})
        await self._close_all()
        await self.engine.stop()
        log("info", "worker_stopped", worker=self.wid)

    async def _acquire(self, proxy: str, user_agent: str) -> dict:
        key = (proxy, user_agent)
        entry = self.contexts.get(key)
        now = time.monotonic()
        if entry is None or entry["count"] >= self.max_requests or now - entry["created"] >= self.max_seconds:
            if entry is not None:
                await self._close_entry(key, entry, "recycled")
            context = await self.engine.new_context(proxy=proxy, user_agent=user_agent)
            entry = {"context": context, "count": 0, "created": now}
            self.contexts[key] = entry
        self.contexts.move_to_end(key)
        entry["count"] += 1
        return entry

    async def _release(self, key: tuple[str, str], entry: dict) -> None:
        if entry["count"] >= self.max_requests or time.monotonic() - entry["created"] >= self.max_seconds:
            await self._close_entry(key, entry, "recycled")

    async def _close_entry(self, key: tuple[str, str], entry: dict, reason: str) -> None:
        try:
            await entry["context"].close()
        except Exception as exc:
            log("warning", "context_close_error", worker=self.wid, reason=reason, error=str(exc))
        self.contexts.pop(key, None)

    async def _close_all(self) -> None:
        for key, entry in list(self.contexts.items()):
            await self._close_entry(key, entry, "shutdown")

    async def _handle(self, payload: dict, request_id: str | None) -> dict:
        url = str(payload.get("url", ""))
        method = str(payload.get("method", "GET")).upper()
        proxy = str(payload.get("proxy", "") or "")
        user_agents = self.cfg.get("user_agents", []) or [""]
        user_agent = str(payload.get("user_agent") or random.choice(user_agents))
        entry = await self._acquire(proxy, user_agent)
        context = entry["context"]
        page = None
        try:
            cookies = payload.get("cookies") or []
            if cookies:
                try:
                    await context.add_cookies(cookies)
                except Exception as exc:
                    log("warning", "cookie_inject_failed", request_id, worker=self.wid, error=str(exc))
            page = await context.new_page()
            status, body, final_url, outcome = await self._fetch_with_challenge(
                page, context, method, url, payload, request_id
            )
            try:
                final_cookies = await context.cookies([url])
            except Exception:
                final_cookies = []
            return {
                "url": final_url or url,
                "status": int(status),
                "cookies": final_cookies,
                "userAgent": user_agent,
                "response": body,
                "challenge_outcome": outcome,
                "interactive_url": final_url or url if outcome == "failed" else "",
            }
        finally:
            if page is not None:
                try:
                    await page.close()
                except Exception:
                    pass
            await self._release((proxy, user_agent), entry)

    async def _fetch_with_challenge(
        self,
        page: Any,
        context: Any,
        method: str,
        url: str,
        payload: dict,
        request_id: str | None,
    ) -> tuple[int, str, str, str]:
        attempts = max(0, int(self.cfg.get("challenge.resume_attempts", 2))) if self.cfg.get("challenge.enabled", True) else 0
        outcome = "none"
        for attempt in range(attempts + 1):
            status, body, final_url = await self._perform(page, context, method, url, payload)
            challenged, selector = await is_challenged(page)
            if not challenged:
                outcome = "none" if attempt == 0 else "recovered"
                break
            solved, reason = await solve(page, context, url, self.cfg, request_id or "")
            outcome = "solved" if solved else "failed"
            if solved and attempt < attempts:
                log("info", "challenge_resume", request_id, worker=self.wid, attempt=attempt + 1, selector=selector)
                await page.wait_for_timeout(int(self.cfg.get("challenge.settle_after_solve", 1200)))
                continue
            if solved:
                outcome = "solved"
            else:
                log("warning", "challenge_unsolved", request_id, worker=self.wid, reason=reason, selector=selector)
            break
        return status, body, final_url, outcome

    async def _perform(self, page: Any, context: Any, method: str, url: str, payload: dict) -> tuple[int, str, str]:
        nav_ms = int(self.cfg.get("timeouts.navigation", 25000))
        settle_ms = int(self.cfg.get("timeouts.settle", 1500))
        headers = payload.get("headers") or {}
        if method == "GET":
            response = await page.goto(
                url,
                wait_until="domcontentloaded",
                timeout=nav_ms,
                headers=headers or None,
            )
            status = int(response.status) if response is not None else 0
            final_url = page.url
            await page.wait_for_timeout(max(0, settle_ms // 4))
            body = await page.content()
            return status, body, final_url

        api_response = await context.request.post(
            url,
            data=payload.get("postData", ""),
            headers=headers or {},
            timeout=nav_ms / 1000.0,
        )
        status = int(api_response.status)
        final_url = str(api_response.url or url)
        body = await api_response.text()
        await page.goto(url, wait_until="domcontentloaded", timeout=nav_ms)
        if await is_challenged(page):
            return status, body, final_url
        return status, body, final_url


def worker_process(wid: int, cfg_data: dict, tasks: Any, results: Any) -> None:
    cfg = Config(cfg_data)
    worker = Worker(wid, cfg, tasks, results)
    asyncio.run(worker.run())
