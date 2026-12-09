# STT baseline on public real-child audio — 2026-12-09

## What was collected

**Source: BAAI/ChildMandarin, dev split** — Mandarin, ages 3–5, 397 speakers,
41.25 h total. Licence **CC BY-NC-SA 4.0** (non-commercial, share-alike).
Parental consent + anonymisation per the dataset card; no re-identification
attempted; audio kept inside this workspace, not redistributed.

- HF copy (`huggingface.co/datasets/BAAI/ChildMandarin`) is **gated**: 401
  without an HF login + accepted terms. No HF token was available, so the
  data was fetched from the **ModelScope mirror** (`modelscope.cn/datasets/
  BAAI/ChildMandarin`, same licence), where `new_data/dev.tar` (441 MB) and
  `speaker_info.xlsx` download without login.
- Subset used: **60 short utterances, ages 3–4 only** (24 age-3, 36 age-4),
  16 speakers, max 4 utterances per speaker, text length 3–12 characters,
  in `stt_public/audio/cm_001–cm_060.wav` (16 kHz mono). Manifest:
  `stt_public/manifest.json`. Full dev tar kept as provenance in
  `stt_public/_dl/cm_dev.tar` + `speaker_info.xlsx`.

## Datasets checked and not used

| Dataset | Age / lang | Why not used |
|---|---|---|
| ChildMandarin (HF) | 3–5, Mandarin, CC BY-NC-SA 4.0 | Gated, 401 without HF login; same data got via ModelScope mirror |
| ChildTalk (HF yujie-ovo) | 2–8, Mandarin + dialects, non-commercial | Public CDN works, but 21.8 GB in 21×1 GB parts; tar order puts long dialogue files first — the first 512 MB yielded only 33 long/dialect files, no short utterances or transcripts |
| CSLU Kids / CMU Kids / PF-STAR | K–G10 / 4–14, English | LDC paywalled / subscription |
| MyST | grades 3–5 (~8–11 y), English | Wrong age band; LDC-licensed |
| TalkBank CHILDES Mandarin (Tong, Zhou, Chang) | 1–4, Mandarin, CC BY-NC-SA | Media downloads now return a login page (SLA auth required) |
| CHILDES-Aligned | 0;6–14;3, **English only**, CC BY-NC-SA | English, not Mandarin; audio 45 GB total |
| TomRoma/Child_Speech_dataset_Whisper (HF) | English, age/licence unstated | English, long utterances (up to 63 s), no age metadata |

## Re-run results (faster-whisper, CPU int8, 2 threads, zh, beam 5)

The public transcripts are free conversation, so they **do not map** to the
story's intent categories (choice / imitation / recall / instruction /
out-of-domain). Straight transcription CER is reported instead — no intent
rate is invented. Scoring identical to the synthetic baseline (OpenCC
traditional→simplified, punctuation stripped).

| System | Mean CER | Median CER | Exact match | Pinyin CER | RTF |
|---|---|---|---|---|---|
| tiny, real 3–4 y (n=60) | **0.575** | 0.60 | 11.7% (7/60) | 0.486 | 0.72 |
| small, real 3–4 y (n=60) | **0.307** | 0.30 | 35.0% (21/60) | 0.247 | 2.76 |
| tiny, synthetic adult TTS (n=56, prior) | 0.231 | 0.167 | — | — | 0.59 |
| small, synthetic adult TTS (n=56, prior) | 0.204 | 0.000 | — | — | 3.37 |

By age: tiny age-3 CER 0.632 (0/24 exact) vs age-4 0.537 (7/36 exact);
small age-3 0.378 vs age-4 0.260. CER ≥ 1.0 (transcript wholly wrong):
tiny 9/60, small 3/60.

## Error types (real children, vs synthetic)

- Whole-utterance hallucination / substitution on short, unclear speech:
  tiny turned “还有玩游戏。” into “嗨嗨嗨嗨嗨嗨嗨”, “等下不要吃饭。” into
  “大家不要 too far”, “最爱吃我的薯片。” into “再一次了不思議”.
  Small still fails outright on some age-3 lines (“是绿色。” → “四五六七”,
  “买一个饼干。” → “麥克蘋果”).
- Homophones as before, but on unpredictable words (not story keywords):
  “关掉空调。” → “關到褲條”, “我没大红花。” → “我美當好玩”.
- Pinyin CER is consistently ~0.06–0.09 below char CER, i.e. part of the
  error is same-sound wrong characters — consistent with the earlier finding
  that pinyin-tolerant keyword matching recovers a large share of misses.
- Small is much better than tiny on real children (+0.27 CER) but still
  far from clean, and slow (RTF 2.76, ~2–7 s per sentence on CPU).

## Verdict vs the v1.6 80% line

**Unchanged: voice auxiliary, not voice-primary — and now measured on real
children instead of assumed.** The synthetic baseline (tiny intent 66.1%)
already warned real speech would be worse; on real 3–4-year-olds tiny's
mean CER is 0.575 (vs 0.231 synthetic), which cannot support keyword-based
intent matching at the 80% line for short free-form replies. Small halves
the error (CER 0.307) but is still not clean and is too slow on CPU.
The pinyin-tolerant keyword design remains the cheapest mitigation, but it
was validated on synthetic audio only — it must be re-validated on this
real-child set before any claim is made (the pinyin CER gap suggests it
helps, it does not prove an intent rate).

## Files

- `stt_public/manifest.json` — 60 items with source id, age, gender,
  speaker, location, device
- `stt_public/audio/cm_001–cm_060.wav` — the 60 clips
- `stt_public/stt_public_results_tiny_20261209T023810Z.json` — tiny run
- `stt_public/stt_public_results_small_20261209T023955Z.json` — small run
- `stt_public/run_public.py` — runner; `stt_public/select_public.py` — selector
- `stt_public/_dl/cm_dev.tar`, `speaker_info.xlsx` — source provenance
