# Server-side STT sidecar (slice C)

faster-whisper sidecar + pinyin-tolerant keyword matching, backing the Rust
server's `POST /api/stt`. Voice is **auxiliary** (v1.6): a confident hit
only highlights a choice in the Web client; low confidence / unclear audio
falls back to the buttons and never guesses or auto-advances.

## Files

| File | What it is |
|---|---|
| `sidecar.py` | Stdlib HTTP server: `GET /health`, `POST /transcribe`. Loads one faster-whisper model at startup; transcribes one request at a time (lock). |
| `matcher.py` | Shared matching: OpenCC Traditional→Simplified, Arabic→Chinese digit normalisation, toneless-pinyin keyword match, explicit ASR-variant list (哨棒→售棒/笑棒 …), longest-first, context-restricted. Unit-tested. |
| `test_matcher.py` | 12 stdlib-unittest cases, no model/audio. `python3 -m unittest discover -s mvp/stt -p "test_*.py"` |
| `requirements.txt` | faster-whisper 1.2.1, ctranslate2 4.9.2, av **15.1.0** (pinned: av 19.x breaks faster-whisper 1.2.1), opencc-python-reimplemented, pypinyin. |
| `start.sh` | Creates `mvp/stt/.venv` on first run, then runs the sidecar. |

## Run it

```bash
cd mvp/stt
./start.sh          # tiny model (default), 127.0.0.1:8765
./start.sh small    # small model: better on real children, ~3x slower on CPU
STT_PORT=8765 STT_MODEL=tiny ./start.sh
curl http://127.0.0.1:8765/health
# {"status": "ok", "model": "tiny", "compute": "cpu/int8", "threads": 2}
```

First run downloads the model from Hugging Face (~75 MB tiny, ~500 MB
small) into `~/.cache/huggingface`. The Rust server reads
`STT_SIDECAR_URL` (default `http://127.0.0.1:8765`).

## API

`POST /transcribe` — JSON body:

```json
{"audio_base64": "<wav/webm/mp3, base64>", "format": "wav",
 "beat_id": "B01", "age_band": "3-4"}
```

Response:

```json
{"transcript": "带水湖", "transcript_simplified": "带水湖",
 "matched_choice_id": "bottle", "matched_choice_text": "带水壶",
 "matched_keyword": "水壶", "confidence": "medium",
 "fallback": false, "no_speech_prob": 0.01, "avg_logprob": -0.3,
 "duration_s": 1.2, "model": "tiny", "language": "zh"}
```

`fallback: true` means: no match / empty transcript / `no_speech_prob >
0.6`. The client shows the buttons. `matched_choice_id` is only ever one
of the current beat's choices for the child's age band.

## Privacy

- Audio is written to a temp file only while transcribing and deleted in a
  `finally`. No recording is retained on disk, in the repo, or in server
  data after the request.
- Max audio 2 MB decoded (HTTP 413 above that). The sidecar binds
  127.0.0.1 only — never expose it publicly; raw child audio goes through it.
- The sidecar never sees device tokens; auth lives in the Rust server.

## Measured (this VM, 4-core CPU, no GPU — see validation/stt_slice_c_eval.md)

| Set | tiny | small |
|---|---|---|
| Synthetic 56 (intent, pinyin channel) | _see eval report_ | _see eval report_ |
| Real-child 60, ages 3–4 (CER) | _see eval report_ | _see eval report_ |

Baselines from 2026-12-09: synthetic tiny+pinyin intent 83.9%, small
real-child CER 0.307. Voice stays auxiliary either way: imitation sounds
(嗷呜/呼呼/咚咚咚) are unstable at ~50% in both models, and real-child
CER is far above clean synthetic speech.
