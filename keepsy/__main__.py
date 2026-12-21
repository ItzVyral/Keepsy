import multiprocessing

import uvicorn

from .app import app
from .config import load_config


def main() -> None:
    multiprocessing.freeze_support()
    cfg = load_config()
    uvicorn.run(
        app,
        host=str(cfg.get("server.host", "0.0.0.0")),
        port=int(cfg.get("server.port", 8191)),
        log_level=str(cfg.get("logging.level", "INFO")).lower(),
        access_log=False,
    )


if __name__ == "__main__":
    main()
