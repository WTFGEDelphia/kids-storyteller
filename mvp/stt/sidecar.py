#!/usr/bin/env python3
"""faster-whisper STT sidecar for the kids-storytelling server (slice C).

Stdlib HTTP server (no web framework dependency): the only third-party
imports are faster-whisper, opencc and pypinyin, all in requirements.txt.
Python is allowed for voice sidecars by architecture v1.6; the Rust server
never links a model, it just forwards audio to this process.

Endpoints (all localhost-only by default):
  GET  /health     -> {"status": "ok", "model": ..., "compute": ...}
  POST /transcribe -> JSON body:
      {"audio_base64": "<wav/webm/mp3 bytes, base64>",
       "format": "wav" | "webm" | "mp3" (default "wav"),
       "beat_id": "B01" (optional), "age_band": "3-4" (optional)}
    -> {"transcript", "transcript_simplified", "matched_choice_id",
        "matched_choice_text", "matched_keyword", "confidence",
        "fallback", "no_speech_prob", "avg_logprob", "duration_s",
        "model", "language"}
    `fallback` is true when nothing matched (empty / no-speech / no
    keyword hit): the client must show the buttons, never guess.

Audio handling / privacy:
  - Audio is written to a NamedTemporaryFile only for the duration of the
    transcription and deleted in a `finally` (os.unlink, missing_ok).
    Nothing is retained on disk or in the repo after the request.
  - Max audio size 2 MB decoded (~10 s of 16 kHz mono WAV, ~2 min of
    Opus/WebM); larger bodies get HTTP 413.
  - Transcription is serialised with a lock: one model, one request at a
    time (a kids' story has a single speaker; this also bounds memory).

Env:
  STT_MODEL      faster-whisper model size, default "tiny"
                 (tiny ~75 MB, RTF ~0.6 on this VM's CPU; "small" ~500 MB,
                 RTF ~2.8, halves real-child CER but is slower — see
                 validation/stt_public/stt_public_data.md)
  STT_DEVICE     default "cpu"
  STT_COMPUTE    default "int8"
  STT_THREADS    default "2"
  STT_HOST       default "127.0.0.1" (never expose publicly: raw audio)
  STT_PORT       default "8765"
  WORLD_PATH     default "../content/world.json" (relative to this file's
                 parent dir resolution in start.sh; absolute in production)

Start: ./start.sh   (creates mvp/stt/.venv on first run if missing)
Health: curl http://127.0.0.1:8765/health
"""
import base64
import json
import os
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from matcher import load_world_choices, match_choices, norm_text  # noqa: E402

MODEL = os.environ.get("STT_MODEL", "tiny")
DEVICE = os.environ.get("STT_DEVICE", "cpu")
COMPUTE = os.environ.get("STT_COMPUTE", "int8")
THREADS = int(os.environ.get("STT_THREADS", "2"))
HOST = os.environ.get("STT_HOST", "127.0.0.1")
PORT = int(os.environ.get("STT_PORT", "8765"))
WORLD_PATH = os.environ.get(
    "WORLD_PATH", str(HERE.parent / "content" / "world.json"))
MAX_AUDIO_BYTES = 2_000_000
ALLOWED_FORMATS = {"wav": ".wav", "webm": ".webm", "mp3": ".mp3",
                   "ogg": ".ogg", "m4a": ".m4a"}

_model = None
_lock = threading.Lock()


def load_model():
    global _model
    if _model is not None:
        return _model
    from faster_whisper import WhisperModel

    t0 = time.time()
    _model = WhisperModel(MODEL, device=DEVICE, compute_type=COMPUTE,
                          cpu_threads=THREADS)
    print(f"[stt] model={MODEL} device={DEVICE} compute={COMPUTE} "
          f"loaded in {time.time() - t0:.1f}s", flush=True)
    return _model


def transcribe_bytes(audio: bytes, suffix: str):
    """Transcribe in-memory audio; the temp file is deleted on return."""
    model = load_model()
    tmp = tempfile.NamedTemporaryFile(suffix=suffix, delete=False)
    try:
        tmp.write(audio)
        tmp.close()
        with _lock:
            segments, info = model.transcribe(
                tmp.name, language="zh", beam_size=5, vad_filter=False)
            segs = list(segments)
        text = "".join(s.text for s in segs).strip()
        return {
            "transcript": text,
            "no_speech_prob": max((s.no_speech_prob for s in segs),
                                  default=1.0),
            "avg_logprob": (sum(s.avg_logprob for s in segs) / len(segs)
                            if segs else -99.0),
            "duration_s": round(info.duration, 2),
        }
    finally:
        try:
            os.unlink(tmp.name)
        except OSError:
            pass


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):  # keep stdout for our own lines only
        pass

    def _send(self, status, payload):
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/health":
            self._send(200, {"status": "ok", "model": MODEL,
                             "compute": f"{DEVICE}/{COMPUTE}",
                             "threads": THREADS})
        else:
            self._send(404, {"error": "not found"})

    def do_POST(self):
        if self.path != "/transcribe":
            self._send(404, {"error": "not found"})
            return
        length = int(self.headers.get("Content-Length") or 0)
        if length <= 0 or length > 3_000_000:
            self._send(413, {"error": "audio body too large or empty"})
            return
        try:
            req = json.loads(self.rfile.read(length))
        except (ValueError, OSError):
            self._send(400, {"error": "invalid JSON body"})
            return
        try:
            audio = base64.b64decode(req.get("audio_base64") or "",
                                     validate=True)
        except Exception:
            self._send(400, {"error": "audio_base64 is not valid base64"})
            return
        if not audio or len(audio) > MAX_AUDIO_BYTES:
            self._send(413, {"error": "audio empty or over 2 MB decoded"})
            return
        fmt = str(req.get("format") or "wav").lower()
        suffix = ALLOWED_FORMATS.get(fmt)
        if suffix is None:
            self._send(400, {"error": f"unsupported format: {fmt}"})
            return
        try:
            out = transcribe_bytes(audio, suffix)
        except Exception as e:  # model/decode failure: 503, never a crash
            print(f"[stt] transcribe failed: {e}", flush=True)
            self._send(503, {"error": f"transcription failed: {e}"})
            return
        transcript = out["transcript"]
        simplified = norm_text(transcript)
        matched = None
        beat_id = req.get("beat_id")
        if beat_id and out["no_speech_prob"] <= 0.6 and simplified:
            choices = load_world_choices(
                WORLD_PATH, beat_id, req.get("age_band") or "3-4")
            matched = match_choices(transcript, choices)
        fallback = matched is None
        self._send(200, {
            "transcript": transcript,
            "transcript_simplified": simplified,
            "matched_choice_id": matched["choice_id"] if matched else None,
            "matched_choice_text": matched["choice_text"] if matched else None,
            "matched_keyword": matched["matched_keyword"] if matched else None,
            "confidence": matched["confidence"] if matched else "none",
            "fallback": fallback,
            "no_speech_prob": round(out["no_speech_prob"], 3),
            "avg_logprob": round(out["avg_logprob"], 3),
            "duration_s": out["duration_s"],
            "model": MODEL,
            "language": "zh",
        })


def main():
    load_model()  # fail fast at startup, not on the first child utterance
    server = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"[stt] listening on {HOST}:{PORT} model={MODEL}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
