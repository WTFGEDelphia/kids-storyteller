#!/usr/bin/env python3
"""Piper TTS sidecar for the kids-storytelling server (slice D1).

Stdlib HTTP server (no web framework dependency): the only third-party
import is piper-tts, in requirements.txt. Python is allowed for voice
sidecars by architecture v1.6; the Rust server never links a model, it
just forwards text to this process and caches the returned WAV.

Why a sidecar, not a CLI call per turn: the `piper` CLI takes ~6 s per
clip on this VM (process start + model load + a Hugging Face tokenizer
check on every run). With the model held warm here, a repeat synthesis
of the same ~10 s of narration takes ~1.3 s (measured 2026-12-10).
A turn is model narration (~3-6 s) + TTS (~1-3 s warm), inside the
10 s latency target. The first synthesis after startup is slower
(~5 s: G2P/tokenizer warm-up); main() warms it up once at startup.

Voice: Piper zh_CN-xiao_ya-medium — the MVP narrator pinned by fei
2026-12-09 after the blind test (xiao_ya won 8/8 beats). Same voice as
the static B01-B08 recordings, so per-turn audio sounds identical.

Endpoints (all localhost-only by default):
  GET  /health      -> {"status": "ok", "voice": ..., "sample_rate": 22050}
  POST /synthesize  -> JSON body {"text": "<narration, <= 500 chars>"}
    -> audio/wav bytes (22050 Hz mono, same as the static recordings).
    Empty / overlong text -> 400. Synthesis failure -> 503, never a crash.

Privacy: the sidecar keeps no text and no audio after the request
(the WAV is built in memory and returned; nothing is written to disk).
The Rust server caches the returned WAV under data/tts-cache/ keyed by
SHA-256 of (story version, beat, text) so a repeated turn does not
re-synthesize; the cache lives on the server's disk, never in the repo.

Env:
  TTS_MODEL    path to the .onnx voice model, default
               ../../validation/tts/voices/zh_CN-xiao_ya-medium.onnx
               (relative to this file; the .onnx.json config must sit
               next to it). Model source: rhasspy/piper-voices — see
               ../../validation/tts/README.md. The 63 MB .onnx is NOT in
               the git repo (gitignored); copy it or download it.
  TTS_HOST     default "127.0.0.1" (never expose publicly)
  TTS_PORT     default "8766"
  TTS_WARMUP   "0" disables the startup warm-up synthesis (default "1")

Start: ./start.sh   (creates mvp/tts/.venv on first run if missing)
Health: curl http://127.0.0.1:8766/health
"""
import io
import json
import os
import sys
import threading
import time
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent

MODEL = os.environ.get(
    "TTS_MODEL",
    str(HERE.parent.parent / "validation" / "tts" / "voices"
        / "zh_CN-xiao_ya-medium.onnx"))
HOST = os.environ.get("TTS_HOST", "127.0.0.1")
PORT = int(os.environ.get("TTS_PORT", "8766"))
WARMUP = os.environ.get("TTS_WARMUP", "1") != "0"
MAX_TEXT_CHARS = 500
MAX_BODY_BYTES = 100_000

_voice = None
_lock = threading.Lock()


def load_voice():
    global _voice
    if _voice is not None:
        return _voice
    from piper import PiperVoice

    if not Path(MODEL).exists():
        raise FileNotFoundError(
            f"TTS model not found: {MODEL} "
            "(copy zh_CN-xiao_ya-medium.onnx + .onnx.json from "
            "rhasspy/piper-voices, see validation/tts/README.md)")
    t0 = time.time()
    _voice = PiperVoice.load(MODEL)
    print(f"[tts] model={MODEL} loaded in {time.time() - t0:.1f}s",
          flush=True)
    return _voice


def synthesize_wav_bytes(voice, text):
    """Synthesize one narration text to WAV bytes (22050 Hz mono).

    `voice` is a PiperVoice (or a test stub with synthesize_wav).
    Newlines in rule-fixed narration become spaces: Piper treats a
    newline as a hard break, and a short pause reads better as a space
    inside one continuous narration.
    """
    clean = " ".join(text.split())
    if not clean:
        raise ValueError("empty text")
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wav:
        voice.synthesize_wav(clean, wav)
    return buf.getvalue()


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):  # keep stdout for our own lines only
        pass

    def _send_json(self, status, payload):
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _send_wav(self, data):
        self.send_response(200)
        self.send_header("Content-Type", "audio/wav")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/health":
            voice = _voice
            self._send_json(200, {
                "status": "ok",
                "voice": "xiao_ya",
                "model": Path(MODEL).name,
                "sample_rate": voice.config.sample_rate
                if voice is not None else 22050,
                "loaded": voice is not None,
            })
        else:
            self._send_json(404, {"error": "not found"})

    def do_POST(self):
        if self.path != "/synthesize":
            self._send_json(404, {"error": "not found"})
            return
        length = int(self.headers.get("Content-Length") or 0)
        if length <= 0 or length > MAX_BODY_BYTES:
            self._send_json(413, {"error": "body empty or too large"})
            return
        try:
            req = json.loads(self.rfile.read(length))
        except (ValueError, OSError):
            self._send_json(400, {"error": "invalid JSON body"})
            return
        text = req.get("text") or ""
        if not isinstance(text, str) or not text.strip():
            self._send_json(400, {"error": "text is empty"})
            return
        if len(text) > MAX_TEXT_CHARS:
            self._send_json(400, {"error": "text over 500 chars"})
            return
        try:
            with _lock:
                data = synthesize_wav_bytes(load_voice(), text)
        except Exception as e:  # synthesis failure: 503, never a crash
            print(f"[tts] synthesize failed: {e}", flush=True)
            self._send_json(503, {"error": f"synthesis failed: {e}"})
            return
        self._send_wav(data)


def main():
    load_voice()  # fail fast at startup, not on the first child turn
    if WARMUP:
        # First synthesis after load is slow (~5 s: G2P/tokenizer
        # warm-up). Pay it once here so a child's first turn is not.
        t0 = time.time()
        try:
            with _lock:
                synthesize_wav_bytes(_voice, "你好，小朋友。")
            print(f"[tts] warm-up synthesis in {time.time() - t0:.1f}s",
                  flush=True)
        except Exception as e:
            print(f"[tts] warm-up failed (continuing): {e}", flush=True)
    server = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"[tts] listening on {HOST}:{PORT} voice=xiao_ya", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
