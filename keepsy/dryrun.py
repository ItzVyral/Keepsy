from __future__ import annotations

import random
from typing import Any
from urllib.parse import urlparse

import httpx

from .config import Config


async def dryrun(payload: dict, cfg: Config) -> dict:
    url = str(payload.get("url", ""))
    method = str(payload.get("method", "GET")).upper()
    user_agents = cfg.get("user_agents", []) or [""]
    user_agent = str(payload.get("user_agent") or random.choice(user_agents))
    headers = {"User-Agent": user_agent}
    headers.update(payload.get("headers") or {})
    proxy = str(payload.get("proxy") or cfg.get("proxies.default", "") or "") or None
    timeout = float(cfg.get("timeouts.navigation", 25000)) / 1000.0
    cookies = {
        str(cookie.get("name", "")): str(cookie.get("value", ""))
        for cookie in (payload.get("cookies") or [])
        if cookie.get("name")
    }
    async with httpx.AsyncClient(
        proxy=proxy,
        follow_redirects=True,
        timeout=timeout,
        headers=headers,
        cookies=cookies,
    ) as client:
        response = await client.request(
            method,
            url,
            content=payload.get("postData", "") if method != "GET" else None,
        )
    domain = urlparse(url).hostname or ""
    return {
        "url": str(response.url),
        "status": int(response.status_code),
        "cookies": [
            {
                "name": name,
                "value": value,
                "domain": domain,
                "path": "/",
                "secure": False,
                "httpOnly": False,
                "sameSite": "Lax",
            }
            for name, value in response.cookies.items()
        ],
        "userAgent": user_agent,
        "response": response.text,
        "challenge_outcome": "dry_run",
        "interactive_url": "",
    }
