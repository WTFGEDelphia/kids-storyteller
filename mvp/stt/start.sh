#!/usr/bin/env bash
# Start the faster-whisper STT sidecar (slice C).
# Usage: ./start.sh [tiny|small|...]   (default model: tiny, env STT_MODEL wins)
# Listens on 127.0.0.1:8765 by default (STT_HOST / STT_PORT).
# First run creates mvp/stt/.venv and installs requirements.txt; if that
# venv already exists it is reused. Models download from Hugging Face on
# first use (~75 MB tiny, ~500 MB small) into ~/.cache/huggingface.
set -euo pipefail
cd "$(dirname "$0")"

if [ -n "${1:-}" ]; then
  export STT_MODEL="$1"
fi
export STT_MODEL="${STT_MODEL:-tiny}"

if [ ! -x .venv/bin/python ]; then
  echo "creating mvp/stt/.venv ..."
  python3 -m venv .venv
  .venv/bin/pip install -q --upgrade pip
  .venv/bin/pip install -q -r requirements.txt
fi

export WORLD_PATH="${WORLD_PATH:-$(pwd)/../content/world.json}"
exec .venv/bin/python sidecar.py
