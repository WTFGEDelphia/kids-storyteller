"""Slice C evaluation: run the *sidecar* (HTTP) over the existing sets.

Reuses the validation baselines' data and scoring, but the audio now goes
through POST /transcribe on a running sidecar instead of an in-process
WhisperModel, so the numbers measure the shipped path (transcription +
pinyin-tolerant choice matching), not a lab harness.

Sets:
  synthetic — validation/stt_testset.json, 56 synthetic adult-TTS items.
      Reports CER, intent rate (matcher.match_intent on the sidecar
      transcript, same contexts as stt_run.py) and choice-highlight rate
      (sidecar matched_choice_id vs the intent->choice mapping, only for
      items whose expected intent maps to a choice on that beat).
  public    — validation/stt_public/manifest.json, 60 real-child utterances
      ages 3-4 (ChildMandarin dev). Free conversation: CER + pinyin CER
      only, no intent rate is invented (same rule as run_public.py).

Usage (sidecar must already be running):
  ../../validation/.venv-stt/bin/python validation/stt_slice_c_eval.py \
      --sets synthetic,public --url http://127.0.0.1:8765
Writes validation/stt_slice_c_results_<model>_<set>_<ts>.json.

Baselines (2026-12-09, in-process faster-whisper, cpu int8, 2 threads):
  synthetic tiny char-keyword intent 66.1%, tiny pinyin intent 83.9%,
  small pinyin intent 89.3%; synthetic CER tiny 0.231 / small 0.204.
  public real-child CER tiny 0.575 / small 0.307.
"""
import argparse
import base64
import json
import re
import sys
import time
from pathlib import Path

import requests
from jiwer import wer as jiwer_wer
from opencc import OpenCC
from pypinyin import lazy_pinyin

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "mvp" / "stt"))
from matcher import match_intent  # noqa: E402

_T2S = OpenCC("t2s")
PUNCT = re.compile(r"[^\w\u4e00-\u9fff]+", re.UNICODE)

# Expected intent -> choice id on that beat (only where the beat offers it).
INTENT_TO_CHOICE = {
    "bring_water": "bottle",
    "bring_food": "bun",
    "listen_shopkeeper": "wait",
    "go_now": "go",
    "hide_rock": "hide",
    "use_stick": "stick",   # B05, age band 5-6 only
    "shout_adult": "shout",
    "tell_everyone": "warn",
    "go_home": "eat",
    "replay": "again",
}


def norm(s):
    return PUNCT.sub("", _T2S.convert(s or ""))


def pinyin_str(s):
    return " ".join(lazy_pinyin(norm(s)))


def transcribe(url, wav_path, beat_id=None, age_band="3-4"):
    body = {"audio_base64": base64.b64encode(wav_path.read_bytes()).decode(),
            "format": "wav", "age_band": age_band}
    if beat_id:
        body["beat_id"] = beat_id
    t0 = time.time()
    r = requests.post(f"{url}/transcribe", json=body, timeout=120)
    r.raise_for_status()
    out = r.json()
    out["_wall_s"] = round(time.time() - t0, 2)
    return out


def run_synthetic(url, model):
    testset = json.loads((HERE / "stt_testset.json").read_text(encoding="utf-8"))
    results = []
    for it in testset["items"]:
        wav = HERE / "stt_audio" / f"{it['id']}.wav"
        # B05's stick choice exists only in the 5-6 band.
        band = "5-6" if it["context"] == "B05" else "3-4"
        out = transcribe(url, wav, beat_id=it["context"], age_band=band)
        ref, hyp = norm(it["text"]), norm(out["transcript"])
        cer = jiwer_wer(" ".join(ref), " ".join(hyp)) if ref else 0.0
        intent = match_intent(out["transcript"], it["context"])
        exp = it["intent"]
        hit = (intent is None) if exp == "fallback" else (intent == exp)
        want_choice = INTENT_TO_CHOICE.get(exp)
        choice_hit = None
        if want_choice is not None:
            choice_hit = (out.get("matched_choice_id") == want_choice)
        results.append({
            "id": it["id"], "category": it["category"],
            "context": it["context"], "text": it["text"], "expected": exp,
            "transcript": out["transcript"],
            "intent": intent, "hit_intent": hit,
            "matched_choice_id": out.get("matched_choice_id"),
            "want_choice": want_choice, "hit_choice": choice_hit,
            "confidence": out.get("confidence"),
            "fallback": out.get("fallback"),
            "cer": round(cer, 3),
            "no_speech_prob": out.get("no_speech_prob"),
            "duration_s": out.get("duration_s"),
            "wall_s": out["_wall_s"],
        })
        print(f"{it['id']:>4} exp={exp:<18} tr={out['transcript']!r} "
              f"-> intent={intent} choice={out.get('matched_choice_id')} "
              f"cer={cer:.2f} hit={hit}", flush=True)
    n = len(results)
    choice_items = [r for r in results if r["hit_choice"] is not None]
    summary = {
        "model": model, "set": "synthetic",
        "n": n,
        "intent_hit_rate": round(sum(r["hit_intent"] for r in results) / n, 4),
        "choice_items": len(choice_items),
        "choice_hit_rate": round(
            sum(r["hit_choice"] for r in choice_items) / len(choice_items), 4)
        if choice_items else None,
        "fallback_rate": None,  # sidecar `fallback` is per-choice-match;
        # most synthetic items are recall/imitation/replay, not choices,
        # so an overall fallback rate would be meaningless here. The
        # production fallback rate is 1 - choice_hit_rate, below.
        "choice_fallback_rate": round(
            1 - sum(r["hit_choice"] for r in choice_items)
            / len(choice_items), 4) if choice_items else None,
        "false_intent_on_oos": [r["id"] for r in results
                                if r["expected"] == "fallback"
                                and r["intent"] is not None],
        "mean_cer": round(sum(r["cer"] for r in results) / n, 4),
        "median_cer": round(sorted(r["cer"] for r in results)[n // 2], 4),
        "mean_rtf": round(sum(r["wall_s"] / max(r["duration_s"], 0.01)
                              for r in results) / n, 2),
        "misses": [r["id"] for r in results if not r["hit_intent"]],
    }
    return summary, results


def run_public(url, model):
    manifest = json.loads(
        (HERE / "stt_public" / "manifest.json").read_text(encoding="utf-8"))
    results = []
    for it in manifest["items"]:
        wav = HERE / "stt_public" / it["file"]
        out = transcribe(url, wav)
        ref, hyp = norm(it["text"]), norm(out["transcript"])
        cer = jiwer_wer(" ".join(ref), " ".join(hyp)) if ref else 0.0
        pcer = jiwer_wer(pinyin_str(it["text"]),
                         pinyin_str(out["transcript"])) if ref else 0.0
        results.append({
            "id": it["id"], "age": it["age"], "text": it["text"],
            "transcript": out["transcript"],
            "cer": round(cer, 3), "pinyin_cer": round(pcer, 3),
            "exact": hyp == ref,
            "no_speech_prob": out.get("no_speech_prob"),
            "duration_s": out.get("duration_s"),
            "wall_s": out["_wall_s"],
        })
        print(f"{it['id']} age{it['age']} ref={it['text']!r} "
              f"tr={out['transcript']!r} cer={cer:.2f}", flush=True)
    n = len(results)

    def by_age(a):
        v = [r for r in results if r["age"] == a]
        return {"n": len(v),
                "mean_cer": round(sum(r["cer"] for r in v) / len(v), 4),
                "exact_rate": round(sum(r["exact"] for r in v) / len(v), 4)}

    summary = {
        "model": model, "set": "public",
        "source": "ChildMandarin dev, ages 3-4, n=60",
        "n": n,
        "mean_cer": round(sum(r["cer"] for r in results) / n, 4),
        "median_cer": round(sorted(r["cer"] for r in results)[n // 2], 4),
        "exact_rate": round(sum(r["exact"] for r in results) / n, 4),
        "mean_pinyin_cer": round(sum(r["pinyin_cer"] for r in results) / n, 4),
        "mean_rtf": round(sum(r["wall_s"] / max(r["duration_s"], 0.01)
                              for r in results) / n, 2),
        "by_age": {"3": by_age(3), "4": by_age(4)},
        "worst": sorted(results, key=lambda r: -r["cer"])[:8],
    }
    return summary, results


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--sets", default="synthetic,public")
    ap.add_argument("--url", default="http://127.0.0.1:8765")
    args = ap.parse_args()
    health = requests.get(f"{args.url}/health", timeout=10).json()
    model = health.get("model", "unknown")
    print(f"sidecar: {health}", flush=True)
    ts = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    for name in [s.strip() for s in args.sets.split(",") if s.strip()]:
        summary, results = (run_synthetic if name == "synthetic"
                            else run_public)(args.url, model)
        out = HERE / f"stt_slice_c_results_{model}_{name}_{ts}.json"
        out.write_text(json.dumps({"summary": summary, "results": results},
                                  ensure_ascii=False, indent=2),
                       encoding="utf-8")
        print(json.dumps(summary, ensure_ascii=False, indent=2))
        print("WROTE", out)


if __name__ == "__main__":
    main()
