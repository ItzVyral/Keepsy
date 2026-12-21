from __future__ import annotations

import asyncio
import random
import time
from typing import Any

from .config import Config

CHALLENGE_SELECTORS = [
    'iframe[src*="challenges.cloudflare.com"]',
    'iframe[src*="turnstile"]',
    ".cf-turnstile iframe",
    "#cf-challenge-running",
    ".cf-browser-verification",
    ".cf-captcha-container",
    "#challenge-running",
]


async def is_challenged(page: Any) -> tuple[bool, str]:
    for selector in CHALLENGE_SELECTORS:
        try:
            if await page.locator(selector).count() > 0:
                return True, selector
        except Exception:
            continue
    try:
        title = (await page.title()).lower()
        if "just a moment" in title or "attention required" in title or "checking your browser" in title:
            return True, "title"
    except Exception:
        pass
    return False, ""


async def noisy_click(page: Any, box: dict, cfg: Config) -> None:
    lo, hi = cfg.get("challenge.click_offset_ratio", [0.35, 0.65])
    target_x = box["x"] + box["width"] * random.uniform(float(lo), float(hi))
    target_y = box["y"] + box["height"] * random.uniform(float(lo), float(hi))
    start_x = target_x + random.uniform(-90, 90)
    start_y = target_y + random.uniform(-70, 70)
    noise = float(cfg.get("challenge.mouse_noise_px", 3.0))
    mean_ms = float(cfg.get("challenge.gaussian_mean_ms", 90))
    sigma_ms = float(cfg.get("challenge.gaussian_sigma_ms", 35))
    steps = max(2, int(cfg.get("challenge.mouse_steps", 24)))
    await page.mouse.move(start_x, start_y)
    x, y = start_x, start_y
    for step in range(1, steps + 1):
        ratio = step / steps
        x = start_x + (target_x - start_x) * ratio + random.gauss(0, noise)
        y = start_y + (target_y - start_y) * ratio + random.gauss(0, noise)
        await page.mouse.move(x, y)
        await asyncio.sleep(max(0.001, random.gauss(mean_ms, sigma_ms) / 1000.0))
    await page.mouse.click(target_x, target_y)


async def wait_for_clearance(page: Any, context: Any, url: str, cfg: Config, deadline: float) -> bool:
    interval = max(0.02, float(cfg.get("challenge.poll_interval_ms", 250)) / 1000.0)
    while time.monotonic() < deadline:
        try:
            cookies = await context.cookies([url])
            if any(cookie.get("name") == "cf_clearance" for cookie in cookies):
                return True
        except Exception:
            pass
        await asyncio.sleep(interval)
    return False


async def solve(page: Any, context: Any, url: str, cfg: Config, request_id: str) -> tuple[bool, str]:
    from .common import log

    if not cfg.get("challenge.enabled", True):
        return False, "disabled"

    deadline = time.monotonic() + float(cfg.get("timeouts.challenge", 45000)) / 1000.0
    token_budget = float(cfg.get("timeouts.token_wait", 20000)) / 1000.0
    max_clicks = max(0, int(cfg.get("challenge.max_clicks", 3)))
    clicks = 0

    while time.monotonic() < deadline:
        challenged, selector = await is_challenged(page)
        if not challenged:
            solved = await wait_for_clearance(page, context, url, cfg, min(deadline, time.monotonic() + token_budget))
            log("info", "challenge_token_wait", request_id, selector="dom", solved=solved)
            return solved, "token" if solved else "no_token"

        box: dict | None = None
        for candidate in CHALLENGE_SELECTORS:
            try:
                locator = page.locator(candidate).first
                if await locator.count() > 0:
                    box = await locator.bounding_box()
                    if box and box.get("width", 0) > 0 and box.get("height", 0) > 0:
                        selector = candidate
                        break
            except Exception:
                continue

        if box and clicks < max_clicks:
            await noisy_click(page, box, cfg)
            clicks += 1
            log("info", "challenge_click", request_id, selector=selector, click=clicks)
        await asyncio.sleep(0.15)

    log("warning", "challenge_timeout", request_id, selector=selector, clicks=clicks)
    return False, "timeout"
