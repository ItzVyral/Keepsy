#!/bin/sh
set -eu

export PYTHONUNBUFFERED="${PYTHONUNBUFFERED:-1}"
export HOME="${HOME:-/home/keepsy}"
export XDG_CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
export XDG_CACHE_HOME="${XDG_CACHE_HOME:-$HOME/.cache}"
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/keepsy-runtime}"

mkdir -p "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR" /tmp/.X11-unix
chmod 1777 /tmp/.X11-unix

if [ "${KEEPSY_DRY_RUN:-0}" = "1" ]; then
  exec python -m keepsy
fi

exec xvfb-run -a -s "-screen 0 1920x1080x24 -nolisten tcp" python -m keepsy
