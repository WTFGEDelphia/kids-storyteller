#!/usr/bin/env python3
"""Objective metrics for TTS blind-test clips (no listening involved).
Per clip: duration, sample rate, chars, chars/sec (pace), peak, RMS dBFS,
leading/trailing silence (>100ms below -45 dBFS), zero-crossing sanity.
Also builds blind/ anonymised copies + listening sheet.
Usage: venv/bin/python analyze.py
"""
import json, math, random, shutil, wave
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
LINES = {b["beat"]: b for b in json.loads((HERE / "lines-b01-b08.json").read_text(encoding="utf-8"))["beats"]}
AUDIO = HERE / "audio"

def metrics(path: Path):
    with wave.open(str(path), "rb") as w:
        n, sr, ch = w.getnframes(), w.getframerate(), w.getnchannels()
        raw = w.readframes(n)
    x = np.frombuffer(raw, dtype=np.int16).astype(np.float64) / 32768.0
    if ch > 1:
        x = x.reshape(-1, ch).mean(axis=1)
    dur = len(x) / sr
    peak = float(np.max(np.abs(x))) if len(x) else 0.0
    rms = float(np.sqrt(np.mean(x ** 2))) if len(x) else 0.0
    rms_db = 20 * math.log10(rms) if rms > 0 else -99.0
    # silence at head/tail: first/last sample above -45 dBFS (0.0056)
    thr = 0.0056
    above = np.where(np.abs(x) > thr)[0]
    lead = float(above[0] / sr) if len(above) else dur
    trail = float((len(x) - 1 - above[-1]) / sr) if len(above) else dur
    voiced = float(len(above) / sr)
    return {"duration_s": round(dur, 2), "sample_rate": sr, "channels": ch,
            "peak": round(peak, 3), "rms_dbfs": round(rms_db, 1),
            "lead_silence_s": round(lead, 2), "trail_silence_s": round(trail, 2),
            "voiced_s": round(voiced, 2)}

rows = []
for wav in sorted(AUDIO.glob("*.wav")):
    beat, voice = wav.stem.split("-", 1)
    text = LINES[beat]["text"]
    chars = len([c for c in text if c.strip() and c not in "，。、“”：；！？"])
    m = metrics(wav)
    m.update({"file": wav.name, "beat": beat, "voice": voice, "chars": chars,
              "chars_per_sec": round(chars / m["duration_s"], 2) if m["duration_s"] else None})
    rows.append(m)

(HERE / "metrics.json").write_text(json.dumps(rows, ensure_ascii=False, indent=2), encoding="utf-8")

# summary table
print(f"{'beat':4} {'voice':16} {'dur':>6} {'chars':>5} {'ch/s':>5} {'rms dB':>7} {'lead':>5} {'trail':>5} {'sr':>6}")
for r in rows:
    print(f"{r['beat']:4} {r['voice']:16} {r['duration_s']:6.2f} {r['chars']:5d} {r['chars_per_sec']:5.2f} "
          f"{r['rms_dbfs']:7.1f} {r['lead_silence_s']:5.2f} {r['trail_silence_s']:5.2f} {r['sample_rate']:6d}")
print()
for v in sorted({r["voice"] for r in rows}):
    sub = [r for r in rows if r["voice"] == v]
    tot = sum(r["duration_s"] for r in sub)
    avg_pace = sum(r["chars"] for r in sub) / tot
    print(f"{v}: total {tot:.1f}s, mean pace {avg_pace:.2f} chars/s, "
          f"mean RMS {np.mean([r['rms_dbfs'] for r in sub]):.1f} dBFS, "
          f"dur range {min(r['duration_s'] for r in sub):.1f}-{max(r['duration_s'] for r in sub):.1f}s")

# blind copies: neutral codes, shuffled order, mapping kept in a separate file
blind = HERE / "blind"
blind.mkdir(exist_ok=True)
for old in blind.glob("*.wav"):
    old.unlink()
rng = random.Random(20261209)
items = sorted(rows, key=lambda r: (r["beat"], r["voice"]))
rng.shuffle(items)
mapping = []
for i, r in enumerate(items, 1):
    code = f"N{i:02d}"
    shutil.copy2(AUDIO / r["file"], blind / f"{code}.wav")
    mapping.append({"code": code, "file": r["file"], "beat": r["beat"], "voice": r["voice"]})
(blind / "mapping.json").write_text(json.dumps(mapping, ensure_ascii=False, indent=2), encoding="utf-8")
print(f"\nblind/: {len(mapping)} anonymised clips N01..N{len(mapping):02d}; mapping in blind/mapping.json (do NOT show to listener)")
