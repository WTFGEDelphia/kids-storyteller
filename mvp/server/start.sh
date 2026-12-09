#!/usr/bin/env bash
# Start the wusong-story-server with the API key from .env (0600, gitignored).
# Usage: ./start.sh   (listens on 0.0.0.0:8080)
set -euo pipefail
cd "$(dirname "$0")"
if [ -f .env ]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi
if [ -z "${QWEN_API_KEY:-}" ]; then
  echo "WARN: QWEN_API_KEY is not set — turns will use world-file fallback narration" >&2
fi
exec ./target/release/wusong-story-server
