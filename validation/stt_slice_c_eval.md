# Slice C STT evaluation — through the shipped sidecar (2026-12-10)

Measured on this VM (4-core CPU, no GPU) via `POST /transcribe` on a
running sidecar — not an in-process harness — so the numbers cover the
shipped path: transcription + pinyin-tolerant choice matching.
Runner: `validation/stt_slice_c_eval.py`. Raw JSON:
`stt_slice_c_results_<model>_<set>_20261210T044656Z.json` (tiny),
`stt_slice_c_results_<model>_<set>_20261210T044905Z.json` (small).

## Results

| Set / metric | tiny | small | 2026-12-09 baseline |
|---|---|---|---|
| Synthetic 56, intent rate (pinyin channel) | **94.6%** (53/56) | **96.4%** (54/56) | tiny 83.9%, small 89.3% |
| Synthetic 56, choice-highlight rate (production path) | **90.5%** (19/21) | **90.5%** (19/21) | — (new metric) |
| Synthetic 56, mean CER | 0.231 | 0.204 | tiny 0.231, small 0.204 |
| Synthetic 56, mean RTF | 0.44 | 1.9 | tiny 0.59, small 3.37 |
| Real-child 60 (ages 3–4), mean CER | 0.578 | **0.310** | tiny 0.575, small 0.307 |
| Real-child 60, mean pinyin CER | 0.486 | 0.250 | tiny 0.486, small 0.247 |
| Real-child 60, exact match | 11.7% (7/60) | 35.0% (21/60) | tiny 11.7%, small 35.0% |
| Real-child CER by age | 3 y: 0.632, 4 y: 0.542 | 3 y: 0.386, 4 y: 0.260 | tiny 0.632/0.537, small 0.378/0.260 |
| Out-of-domain false intent (12 items, synthetic) | 0 | 0 | 0 / 0 |

## Reading the numbers honestly

- **CER reproduces the baselines almost exactly** (tiny public 0.578 vs
  0.575, small public 0.310 vs 0.307; synthetic CER identical to 3
  decimals). The sidecar transcribes the same as the lab harness — the
  new code did not change transcription quality.
- **Intent rate is higher than the 12-09 pinyin analysis** (94.6% vs
  83.9% tiny) for two stated reasons, not because the model improved:
  (1) the production matcher adds the explicit ASR-variant list
  (analysis B in `stt_pinyin_analysis.py`, 91.1% tiny) to *all* patterns,
  and (2) `replay` ("再讲一遍") is matchable in any context in the
  evaluator, where the 12-09 classifier only offered it in B08. The
  remaining tiny misses are i03, i08 (imitation) and r11
  ("被五松打托下了" — 趴→托 is not a same-sound substitution).
- **The production metric is the choice-highlight rate, 90.5% for both
  models** (19/21 choice-mapped synthetic items). It is lower than the
  intent rate because highlighting is restricted to the current beat's
  choices: recall/imitation/replay utterances correctly produce no
  highlight. The 2 misses in each model are imitation items, the known
  weak spot.
- **Small is better on real children but slower**: CER 0.310 vs 0.578,
  at RTF 1.62–1.9 on this VM (vs tiny 0.44–0.45). Both RTFs are lower
  than the 12-09 in-process numbers because the sidecar serves one
  request at a time with a warm model.
- **Voice stays auxiliary.** Real-child CER of 0.31 (small) / 0.58
  (tiny) cannot support voice-primary for short free-form replies, and
  imitation sounds remain ~50% in both models. The fallback (show the
  buttons, never guess) is the correct behaviour for every miss above,
  and out-of-domain input never produced a false intent (12/12, both
  models).

## What was NOT re-proven here

- No new real-child data: the 60 ChildMandarin clips are the same public
  set as 12-09 (CC BY-NC-SA 4.0, kept in-workspace, not redistributed).
- The Web client's microphone path (MediaRecorder → webm → `/api/stt`)
  was verified end-to-end with a converted webm clip through the server
  (see slice-C live round-trip notes in the commit report), not with a
  live child speaking into a browser.
