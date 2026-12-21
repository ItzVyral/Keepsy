from __future__ import annotations

from abc import ABC, abstractmethod
from typing import Any

from .config import Config


class BrowserEngine(ABC):
    name = "base"

    def __init__(self, cfg: Config):
        self.cfg = cfg
        self.browser: Any = None

    @abstractmethod
    async def start(self) -> None:
        raise NotImplementedError

    @abstractmethod
    async def new_context(self, *, proxy: str = "", user_agent: str = "") -> Any:
        raise NotImplementedError

    @abstractmethod
    async def stop(self) -> None:
        raise NotImplementedError

    async def probe(self) -> bool:
        try:
            return bool(self.browser is not None and self.browser.is_connected())
        except Exception:
            return False


class CamoufoxEngine(BrowserEngine):
    name = "camoufox"

    def __init__(self, cfg: Config):
        super().__init__(cfg)
        self._manager: Any = None

    async def start(self) -> None:
        from camoufox.async_api import AsyncCamoufox

        options: dict[str, Any] = {
            "headless": bool(self.cfg.get("browser.headless", False)),
            "humanize": bool(self.cfg.get("browser.humanize", True)),
            "geoip": bool(self.cfg.get("browser.geoip", False)),
            "locale": self.cfg.get("browser.locale", "en-US"),
        }
        executable = self.cfg.get("browser.executable_path", "")
        if executable:
            options["executable_path"] = executable
        options.update(self.cfg.get("browser.camoufox_options", {}) or {})
        self._manager = AsyncCamoufox(**options)
        self.browser = await self._manager.__aenter__()

    async def new_context(self, *, proxy: str = "", user_agent: str = "") -> Any:
        options: dict[str, Any] = {}
        if user_agent:
            options["user_agent"] = user_agent
        if proxy:
            options["proxy"] = {"server": proxy}
        return await self.browser.new_context(**options)

    async def stop(self) -> None:
        if self._manager is not None:
            await self._manager.__aexit__(None, None, None)
            self._manager = None
        self.browser = None


class PatchrightEngine(BrowserEngine):
    name = "patchright"

    def __init__(self, cfg: Config):
        super().__init__(cfg)
        self._playwright: Any = None

    async def start(self) -> None:
        from patchright.async_api import async_playwright

        self._playwright = await async_playwright().start()
        options: dict[str, Any] = {
            "headless": bool(self.cfg.get("browser.headless", False)),
            "args": list(self.cfg.get("browser.args", []) or []),
        }
        executable = self.cfg.get("browser.executable_path", "")
        if executable:
            options["executable_path"] = executable
        launch_proxy = self.cfg.get("browser.launch_proxy", "")
        if launch_proxy:
            options["proxy"] = {"server": launch_proxy}
        options.update(self.cfg.get("browser.patchright_options", {}) or {})
        self.browser = await self._playwright.chromium.launch(**options)

    async def new_context(self, *, proxy: str = "", user_agent: str = "") -> Any:
        options: dict[str, Any] = {}
        if user_agent:
            options["user_agent"] = user_agent
        if proxy:
            options["proxy"] = {"server": proxy}
        return await self.browser.new_context(**options)

    async def stop(self) -> None:
        if self.browser is not None:
            await self.browser.close()
            self.browser = None
        if self._playwright is not None:
            await self._playwright.stop()
            self._playwright = None


def create_engine(cfg: Config) -> BrowserEngine:
    name = str(cfg.get("browser.engine", "camoufox")).lower()
    if name == "patchright":
        return PatchrightEngine(cfg)
    if name == "camoufox":
        return CamoufoxEngine(cfg)
    raise RuntimeError(f"Unknown browser engine: {name}")
