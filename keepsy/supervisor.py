from __future__ import annotations

import asyncio
import os
import queue
import signal
import time
import uuid
from multiprocessing import Manager, Process
from typing import Any

import psutil

from .common import KeepsyError, WORKER_MEMORY, WORKERS_ALIVE, WORKER_RESTARTS, log
from .config import Config
from .worker import worker_process


class Supervisor:
    def __init__(self, cfg: Config):
        self.cfg = cfg
        self.manager = Manager()
        self.tasks = self.manager.Queue(maxsize=max(1, int(cfg.get("pool.queue_size", 256))))
        self.results = self.manager.Queue()
        self.workers: dict[int, dict] = {}
        self.pending: dict[str, dict] = {}
        self._stopping = False
        self._cfg_data = cfg.dump()
        for wid in range(max(1, int(cfg.get("pool.size", 4)))):
            self._spawn(wid)
        self._collector = asyncio.create_task(self._collect_results())
        self._monitor = asyncio.create_task(self._monitor_loop())

    def _spawn(self, wid: int) -> None:
        process = Process(
            target=worker_process,
            args=(wid, self._cfg_data, self.tasks, self.results),
            name=f"keepsy-worker-{wid}",
            daemon=True,
        )
        process.start()
        self.workers[wid] = {
            "proc": process,
            "started": time.monotonic(),
            "last_seen": time.monotonic(),
            "restarts": 0,
        }
        WORKERS_ALIVE.set(sum(1 for item in self.workers.values() if item["proc"].is_alive()))
        log("info", "worker_spawned", worker=wid, pid=process.pid)

    def _kill(self, wid: int) -> None:
        item = self.workers.get(wid)
        if item is None:
            return
        process = item["proc"]
        try:
            if process.pid and process.is_alive():
                os.kill(process.pid, getattr(signal, "SIGKILL", signal.SIGTERM))
        except (ProcessLookupError, PermissionError, OSError):
            pass
        try:
            process.join(timeout=2)
        except Exception:
            pass

    async def submit(self, payload: dict, timeout_seconds: float) -> dict:
        task_id = uuid.uuid4().hex
        loop = asyncio.get_running_loop()
        future: asyncio.Future = loop.create_future()
        self.pending[task_id] = {
            "future": future,
            "deadline": time.monotonic() + timeout_seconds,
            "attempts": 0,
            "payload": payload,
        }
        task = {"id": task_id, "cmd": "request", "payload": payload, "submitted": time.time()}
        try:
            await asyncio.to_thread(lambda: self.tasks.put(task, timeout=2))
        except Exception as exc:
            self.pending.pop(task_id, None)
            raise KeepsyError(f"Error: Queue full: {exc}") from exc
        try:
            return await asyncio.wait_for(future, timeout=timeout_seconds + 2)
        except asyncio.TimeoutError as exc:
            self.pending.pop(task_id, None)
            raise KeepsyError("Error: Max timeout exceeded") from exc

    async def _collect_results(self) -> None:
        while not self._stopping:
            try:
                item = await asyncio.to_thread(lambda: self.results.get(timeout=1))
            except queue.Empty:
                continue
            except Exception as exc:
                log("error", "result_queue_error", error=str(exc))
                await asyncio.sleep(0.5)
                continue
            wid = item.get("wid")
            if wid in self.workers:
                self.workers[wid]["last_seen"] = time.monotonic()
            record = self.pending.pop(item.get("id"), None)
            if record is not None and not record["future"].done():
                record["future"].set_result(item.get("result") or {})

    async def _monitor_loop(self) -> None:
        interval = max(1.0, float(self.cfg.get("pool.health_interval_seconds", 5)))
        memory_limit = float(self.cfg.get("pool.max_memory_mb", 900)) * 1024 * 1024
        stale_limit = float(self.cfg.get("pool.stale_after_seconds", 120))
        while not self._stopping:
            await asyncio.sleep(interval)
            for wid, item in list(self.workers.items()):
                process = item["proc"]
                resident = 0
                try:
                    resident = int(psutil.Process(process.pid).memory_info().rss)
                except (psutil.NoSuchProcess, psutil.AccessDenied):
                    pass
                WORKER_MEMORY.labels(str(wid)).set(resident)
                reason = ""
                if not process.is_alive():
                    reason = "crash"
                elif memory_limit > 0 and resident > memory_limit:
                    reason = "memory"
                elif stale_limit > 0 and time.monotonic() - item["last_seen"] > stale_limit:
                    reason = "stale"
                if not reason:
                    continue
                WORKER_RESTARTS.labels(str(wid), reason).inc()
                item["restarts"] += 1
                log("warning", "worker_restarting", worker=wid, reason=reason, rss=resident, count=item["restarts"])
                self._kill(wid)
                self._recover_pending(reason)
                await asyncio.sleep(float(self.cfg.get("pool.restart_backoff_seconds", 2)))
                self._spawn(wid)
            WORKERS_ALIVE.set(sum(1 for item in self.workers.values() if item["proc"].is_alive()))

    def _recover_pending(self, reason: str) -> None:
        for task_id, record in list(self.pending.items()):
            if record["future"].done():
                del self.pending[task_id]
                continue
            if record["attempts"] >= 1:
                record["future"].set_exception(KeepsyError(f"Error: Worker {reason}"))
                del self.pending[task_id]
                continue
            record["attempts"] += 1
            task = {
                "id": task_id,
                "cmd": "request",
                "payload": record["payload"],
                "submitted": time.time(),
            }
            try:
                self.tasks.put(task, timeout=1)
                log("warning", "task_requed", request_id=task_id, reason=reason)
            except Exception:
                if not record["future"].done():
                    record["future"].set_exception(KeepsyError(f"Error: Worker {reason}"))
                del self.pending[task_id]

    async def shutdown(self) -> None:
        if self._stopping:
            return
        self._stopping = True
        self._collector.cancel()
        self._monitor.cancel()
        for task in self._collector, self._monitor:
            try:
                await task
            except (asyncio.CancelledError, Exception):
                pass
        for wid, item in self.workers.items():
            try:
                self.tasks.put({"cmd": "shutdown", "id": "", "payload": {}}, timeout=1)
            except Exception:
                pass
            for _ in range(20):
                if not item["proc"].is_alive():
                    break
                await asyncio.sleep(0.1)
            if item["proc"].is_alive():
                self._kill(wid)
        for record in self.pending.values():
            if not record["future"].done():
                record["future"].set_exception(KeepsyError("Error: Service shutting down"))
        self.pending.clear()
        self.manager.shutdown()
        log("info", "supervisor_stopped")

    def status(self) -> dict:
        return {
            "configured": len(self.workers),
            "alive": sum(1 for item in self.workers.values() if item["proc"].is_alive()),
            "pending": len(self.pending),
            "workers": [
                {
                    "id": wid,
                    "pid": item["proc"].pid,
                    "alive": item["proc"].is_alive(),
                    "restarts": item["restarts"],
                    "age_seconds": round(time.monotonic() - item["started"], 2),
                }
                for wid, item in sorted(self.workers.items())
            ],
        }
