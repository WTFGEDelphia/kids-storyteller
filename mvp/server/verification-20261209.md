# Server verification — 2026-12-09

Binary: `target/release/wusong-story-server` (release build; debug also builds).
World file tested against: the **real** `mvp/content/world.json` (v0.2, sibling-built,
8 beats, real Piper xiao_ya audio B01–B08.wav) — no stub was needed.
Web client: real `mvp/clients/web/` served at `/` (200, text/html, 4119 bytes).
Qwen: `http://100.72.217.1:18000/v1`, model `qwen4-35b-a3b`, via tunnel proxy
`hatch-egress-proxy:3130` (derived from `HTTPS_PROXY` :3128 → :3130; host:port only
in logs, no credentials). Key passed via env var only; grep-verified absent from
all files under `mvp/` and from the server/verify logs.

## Commands used

```bash
cd mvp/server
export QWEN_API_KEY="<key>"          # env only, never written to a file
./target/release/wusong-story-server # listens 0.0.0.0:8080
```

## Results

### Health / errors / audio

- `GET /api/health` → 200 `{"model":"qwen4-35b-a3b","status":"ok","story":"wusong-fights-tiger","version":"0.2"}` (3 ms)
- `POST /api/sessions {"age_band":"7-8"}` → 400 `{"error":"age_band must be \"3-4\" or \"5-6\""}`
- `POST /api/sessions {"age_band":"3-4"}` → 200, `current_beat_id:"B01"`, version 0.2
- `GET /api/audio/B01.wav` → 200 `audio/wav`, 401452 bytes
- `GET /api/audio/B99.wav` → 404 `{"error":"unknown beat"}`
- `POST /api/sessions/nope/turns` → 404 `{"error":"session not found"}`
- 9th turn after B08 → 409 `{"error":"session finished (story ended at B08)"}`

### Full story run, age band 5-6 (session a730c46c-…, live model, all `fallback:false`)

| Beat | Wall | Sentences | Banned | Choices | Notes |
|---|---|---|---|---|---|
| B01 | 3015 ms | 3 | none | 3 | retry fired, trim fired |
| B02 | 5110 ms | 3 | none | 3 | alcohol rule fired (explanation appended) |
| B03 | 4283 ms | 3 | none | 3 | retry fired, trim fired |
| B04 | 3610 ms | 3 | none | 3 | alcohol rule fired |
| B05 | 4230 ms | 3 | none | 3 | — |
| B06 | 4803 ms | 3 | none | 3 | retry fired, trim fired |
| B07 | 5111 ms | 3 | none | 3 | retry fired, trim fired |
| B08 | 17 ms | 3 | none | 3 | **scripted, no model call** (`scripted:true`), `is_end:true` |

All 8 turns: 3 sentences, zero banned terms (打死/血/杀/咬死), `is_end` true only
on B08, 3 choices per turn for 5-6. Server log shows 7/11 model turns in the two
runs needed the retry (attempts=2), trim fired 4×, alcohol rule fired 3× —
the rule engine is doing the work the validation run predicted.

### Second run, age band 3-4 (after sentence-counter fix, session f883053b-…)

- B01 3289 ms, 3 sentences, 2 choices, `fallback:false`
- B02 6009 ms, 3 sentences, 2 choices, `fallback:false`
- B03 4597 ms, 3 sentences, 2 choices, `fallback:false`

### Notes / known quirks (not blockers)

- Wall latency per model turn is ~3–6 s (vs validation-run p50 wall 2.6 s):
  thinking is ON and ~2/3 of turns need the retry call, so most turns cost
  two model calls. First-content latency is not measured server-side
  (non-streaming call); the <2 s v1.6 target is already known to conflict
  with thinking-on (see validation notes).
- In the second run the B02 model narration dodged the drinking fact entirely
  (talked about the 酒店 sign, never said 酒/喝了十八碗), so the alcohol rule
  correctly did not fire — but the beat's core fact was missing from that
  turn. The world-file fallback narration always carries it. Worth a prompt
  tweak later (e.g. require the beat's narration facts to appear), not a
  server bug.
- Alcohol explanation can near-duplicate the model's own weak explanation
  (same quirk as validation gap #4); sentence counter now ignores stray
  quote residue such as a lone `”` (validation gap #5).
- B08 audio/text mismatch is a content-package issue (see server README):
  `audio/B08.wav` is the blind-test text, not the scripted closing text.
