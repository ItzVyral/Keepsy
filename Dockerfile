FROM python:3.12-slim-bookworm

ARG TARGETARCH
ARG DEBIAN_FRONTEND=noninteractive

ENV PYTHONUNBUFFERED=1 \
    PIP_NO_CACHE_DIR=1 \
    HOME=/home/keepsy \
    XDG_CONFIG_HOME=/home/keepsy/.config \
    XDG_CACHE_HOME=/home/keepsy/.cache \
    XDG_RUNTIME_DIR=/tmp/keepsy-runtime

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      xvfb xauth ca-certificates fonts-liberation fonts-noto-color-emoji \
      libgtk-3-0 libdbus-1-3 libnss3 libnspr4 libatk1.0-0 libatk-bridge2.0-0 \
      libcups2 libdrm2 libxkbcommon0 libxcomposite1 libxdamage1 libxfixes3 \
      libxrandr2 libgbm1 libasound2 libpango-1.0-0 libcairo2 libatspi2.0-0 \
      libx11-xcb1 libxcb1 libxshmfence1 \
 && rm -rf /var/lib/apt/lists/*

RUN useradd --create-home --shell /bin/sh --uid 10001 keepsy \
 && mkdir -p /home/keepsy/.config /home/keepsy/.cache /tmp/keepsy-runtime /app/data \
 && chown -R keepsy:keepsy /home/keepsy /app /tmp/keepsy-runtime

WORKDIR /app

COPY requirements.txt ./requirements.txt
RUN pip install --no-cache-dir -r requirements.txt \
 && camoufox fetch \
 && patchright install chromium \
 && chown -R keepsy:keepsy /home/keepsy /app

COPY config.yaml ./config.yaml
COPY entrypoint.sh ./entrypoint.sh
COPY keepsy ./keepsy

RUN chmod +x /app/entrypoint.sh && chown -R keepsy:keepsy /app

USER keepsy

EXPOSE 8191

HEALTHCHECK --interval=30s --timeout=8s --start-period=90s --retries=3 \
  CMD python -c "import sys,urllib.request; sys.exit(0 if urllib.request.urlopen('http://127.0.0.1:8191/health', timeout=5).status == 200 else 1)"

ENTRYPOINT ["/app/entrypoint.sh"]
