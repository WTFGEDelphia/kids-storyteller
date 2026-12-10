#!/usr/bin/env bash
# Start the Piper TTS sidecar (slice D1, voice xiao_ya).
# Usage: ./start.sh
# Listens on 127.0.0.1:8766 by default (TTS_HOST / TTS_PORT).
# First run creates mvp/tts/.venv and installs requirements.txt; if that
# venv already exists it is reused. The voice model (~63 MB .onnx) is NOT
# in the repo: TTS_MODEL defaults to
# validation/tts/voices/zh_CN-xiao_ya-medium.onnx (copy it there, or set
# TTS_MODEL to another path). The BERT tokenizer downloads from Hugging
# Face on first use into ~/.cache/huggingface.
set -euo pipefail
cd "$(dirname "$0")"

export TTS_MODEL="${TTS_MODEL:-$(pwd)/../../validation/tts/voices/zh_CN-xiao_ya-medium.onnx}"

if [ ! -x .venv/bin/python ]; then
  echo "creating mvp/tts/.venv ..."
  python3 -m venv .venv
  .venv/bin/pip install -q --upgrade pip
  .venv/bin/pip install -q -r requirements.txt
fi

exec .venv/bin/python sidecar.py
