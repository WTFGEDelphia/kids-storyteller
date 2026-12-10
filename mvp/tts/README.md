# Piper TTS sidecar (slice D1)

Per-turn narration audio: the Rust server sends each turn's **final**
narration text here, and gets back a WAV in the xiao_ya voice — so the
audio the child hears is always the exact text shown on the page (D1:
audio matches text). The old static `B01.wav`–`B08.wav` recordings are
only a fallback when synthesis fails.

## Why a sidecar

The `piper` CLI takes ~6 s per clip on this VM (process start + model
load + a Hugging Face tokenizer check on every run). With the model
held warm in this process, a repeat synthesis of ~10 s of narration
takes ~1.3 s (measured 2026-12-10). First synthesis after startup is
~5 s (G2P warm-up), paid once at startup.

## Run

```bash
./start.sh            # 127.0.0.1:8766, voice xiao_ya
curl http://127.0.0.1:8766/health
curl -X POST http://127.0.0.1:8766/synthesize \
  -H 'Content-Type: application/json' \
  -d '{"text": "武松出发了。"}' --output out.wav
```

First run creates `mvp/tts/.venv` and installs `requirements.txt`.
Needs **Python >= 3.11** (onnxruntime 1.32 and transformers 5.27 do not
support 3.10; on seclead the system python is 3.10 — use the vfox
Python 3.12: `~/.vfox/cache/python/v-3.12.13/bin/python -m venv
.venv`, then install `requirements.txt` + `g2pw` with that venv's pip,
or run `start.sh` with that python first on `PATH`).

## Voice model

`TTS_MODEL` (default
`validation/tts/voices/zh_CN-xiao_ya-medium.onnx`, with its
`.onnx.json` next to it). The 63 MB `.onnx` is **not in the git repo**
(gitignored); copy it from the validation folder, or re-download from
`rhasspy/piper-voices` (see `validation/tts/README.md`). The BERT
tokenizer for the pinyin G2P downloads from Hugging Face on first use
into `~/.cache/huggingface` (needs internet once). The G2P model
(`g2pw.onnx`, ~159 MB) downloads on first synthesis into `g2pW/`
under the sidecar's working directory (gitignored); `start.sh` runs
from `mvp/tts/`, so it lands in `mvp/tts/g2pW/`.

## Server wiring

The Rust server calls this sidecar (`TTS_SIDECAR_URL`, default
`http://127.0.0.1:8766`), caches the WAV under
`mvp/server/data/tts-cache/<sha256(version|beat|text)>.wav`, and serves
it at `GET /api/audio/tts/<hash>.wav` (Bearer-protected). If the
sidecar is down or synthesis fails, the turn still succeeds with the
static beat audio and a warning in the server log — the story never
breaks on TTS.
