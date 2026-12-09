"""Kids AI storytelling — STT baseline (validation week 2, part 2 of 3).

Audio: SYNTHETIC Google Translate TTS (zh-CN, single adult female voice),
clean, no noise. No real child recordings exist in the workspace.
STT: faster-whisper (tiny, CPU int8) + keyword/confidence dual channel.
Intent candidates are restricted by dialogue context (the story engine knows
which question it asked) — this mirrors the production design.

Outputs: stt_results_<model>_<ts>.json + stt_results_<model>_<ts>.md
"""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

import requests
from jiwer import wer as jiwer_wer
from opencc import OpenCC

# Whisper `zh` outputs Traditional by default; normalise everything to
# Simplified before keyword matching and CER, or the matcher would fail on
# script variant alone (e.g. 告訴大家 vs 告诉大家). Production must do this too.
_T2S = OpenCC("t2s")

HERE = Path(__file__).resolve().parent
TESTSET = HERE / "stt_testset.json"
AUDIO_DIR = HERE / "stt_audio"
MODEL = sys.argv[1] if len(sys.argv) > 1 else "tiny"
TS = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())

# intent -> ordered keyword patterns (matched on normalised transcript,
# longest pattern first across the context's candidate intents)
PATTERNS = {
    "bring_water": ["水壶"],
    "bring_food": ["馒头", "带饼", "带吃的"],
    "bring_stick": ["带哨棒", "带梢棒", "哨棒"],
    "listen_shopkeeper": ["听店家", "店家的话", "等天亮", "天亮再走"],
    "go_now": ["现在就上山", "现在上山", "马上上山", "就上山"],
    "hide_rock": ["躲到大石头", "躲在大石头", "躲到石头", "躲起来", "躲开"],
    "use_stick": ["拿起哨棒", "拿起梢棒", "用哨棒", "用梢棒", "哨棒打"],
    "shout_adult": ["大声喊大人", "大声喊", "喊大人"],
    "tell_everyone": ["告诉大家"],
    "go_home": ["回家吃饭", "回家"],
    "imitate_roar": ["嗷呜", "熬呜", "老虎叫"],
    "imitate_wind": ["呼呼"],
    "imitate_knock": ["咚咚", "冬冬"],
    "imitate_laugh": ["哈哈"],
    "recall_bowls": ["几碗酒", "十八碗", "18碗", "十八"],
    "recall_sanwan": ["三碗不过冈", "三碗", "走不动"],
    "recall_can_drink": ["小朋友能喝酒", "小朋友可以喝酒", "能喝酒吗",
                          "可以喝酒吗", "不能喝酒", "不能喝"],
    "recall_weapon": ["带了什么打老虎", "什么打老虎", "哨棒", "梢棒"],
    "recall_why_fled": ["为什么跑了", "为什么跑", "打趴下", "打跑了"],
    "recall_shout_who": ["遇到危险", "喊谁", "喊大人"],
    "recall_tiger_where": ["老虎在", "景阳冈"],
    "replay": ["再讲一遍", "再讲一次", "再讲", "重新讲"],
}

# dialogue context (story beat / question) -> candidate intents
CONTEXT_INTENTS = {
    "B01": ["bring_water", "bring_food", "bring_stick"],
    "B02": ["recall_bowls", "recall_sanwan", "recall_can_drink"],
    "B03": ["listen_shopkeeper", "go_now", "recall_tiger_where"],
    "B04": ["imitate_wind"],
    "B05": ["hide_rock", "use_stick", "shout_adult", "imitate_roar",
            "imitate_knock"],
    "B06": ["recall_why_fled"],
    "B07": ["tell_everyone", "go_home", "imitate_laugh"],
    "B08": ["recall_can_drink", "recall_weapon", "recall_shout_who"],
    "any": ["replay"],
}

PUNCT = re.compile(r"[^\w\u4e00-\u9fff]+", re.UNICODE)


def norm(s: str) -> str:
    return PUNCT.sub("", _T2S.convert(s or ""))


def classify(transcript: str, context: str):
    """Return (intent|None, matched_pattern|None, confidence)."""
    t = norm(transcript)
    if not t:
        return None, None, "none"
    cands = CONTEXT_INTENTS.get(context, [])
    pairs = [(p, it) for it in cands for p in PATTERNS.get(it, [])]
    pairs.sort(key=lambda x: -len(x[0]))
    for pat, intent in pairs:
        if pat in t:
            return intent, pat, ("high" if len(pat) >= 4 else "medium")
    return None, None, "none"


def synth_google_tts(text: str, out_mp3: Path):
    r = requests.get(
        "https://translate.google.com/translate_tts",
        params={"ie": "UTF-8", "q": text, "tl": "zh-CN", "client": "tw-ob"},
        headers={"User-Agent": "Mozilla/5.0"},
        timeout=30,
    )
    r.raise_for_status()
    out_mp3.write_bytes(r.content)


def to_wav(mp3: Path, wav: Path):
    subprocess.run(
        ["ffmpeg", "-y", "-v", "error", "-i", str(mp3), "-ar", "16000",
         "-ac", "1", str(wav)],
        check=True,
    )


def main():
    testset = json.loads(TESTSET.read_text(encoding="utf-8"))
    items = testset["items"]
    AUDIO_DIR.mkdir(exist_ok=True)

    # 1. synthesise (skip if wav already exists)
    for it in items:
        wav = AUDIO_DIR / f"{it['id']}.wav"
        if wav.exists():
            continue
        mp3 = AUDIO_DIR / f"{it['id']}.mp3"
        synth_google_tts(it["text"], mp3)
        to_wav(mp3, wav)
        time.sleep(0.3)

    # 2. transcribe
    from faster_whisper import WhisperModel
    model = WhisperModel(MODEL, device="cpu", compute_type="int8",
                         cpu_threads=2)
    results = []
    for it in items:
        wav = AUDIO_DIR / f"{it['id']}.wav"
        t0 = time.time()
        segments, info = model.transcribe(str(wav), language="zh",
                                          beam_size=5, vad_filter=False)
        segs = list(segments)
        text = "".join(s.text for s in segs).strip()
        avg_logprob = (sum(s.avg_logprob for s in segs) / len(segs)
                       if segs else -99.0)
        no_speech = max((s.no_speech_prob for s in segs), default=1.0)
        dur = info.duration
        intent, pat, conf = classify(text, it["context"])
        # fallback: no keyword match, empty transcript, or whisper itself
        # thinks there is no speech
        fallback_kw = intent is None
        fallback_full = fallback_kw or no_speech > 0.6
        expected = it["intent"]
        if expected == "fallback":
            hit_kw = fallback_kw
            hit_full = fallback_full
        else:
            hit_kw = intent == expected
            hit_full = (intent == expected) and not fallback_full
        ref = norm(it["text"])
        hyp = norm(text)
        cer = jiwer_wer(" ".join(ref), " ".join(hyp)) if ref else 0.0
        results.append({
            "id": it["id"], "category": it["category"],
            "context": it["context"], "text": it["text"],
            "expected": expected, "transcript": text,
            "norm_transcript": hyp, "intent": intent,
            "matched_pattern": pat, "confidence": conf,
            "avg_logprob": round(avg_logprob, 3),
            "no_speech_prob": round(no_speech, 3),
            "cer": round(cer, 3),
            "duration_s": round(dur, 2),
            "rtf": round((time.time() - t0) / max(dur, 0.01), 2),
            "fallback_kw": fallback_kw, "fallback_full": fallback_full,
            "hit_kw": hit_kw, "hit_full": hit_full,
        })
        print(f"{it['id']:>4} exp={expected:<18} tr={text!r} "
              f"-> {intent} cer={cer:.2f} hit={hit_kw}", flush=True)

    # 3. aggregate
    n = len(results)
    def rate(key):
        return sum(r[key] for r in results) / n
    by_cat = {}
    for r in results:
        by_cat.setdefault(r["category"], []).append(r)
    summary = {
        "model": MODEL, "compute": "cpu int8, 2 threads",
        "audio": testset["meta"]["audio"],
        "n": n,
        "intent_hit_rate_kw": round(rate("hit_kw"), 4),
        "intent_hit_rate_kw_plus_conf": round(rate("hit_full"), 4),
        "fallback_rate_kw": round(rate("fallback_kw"), 4),
        "fallback_rate_full": round(rate("fallback_full"), 4),
        "mean_cer": round(sum(r["cer"] for r in results) / n, 4),
        "median_cer": round(sorted(r["cer"] for r in results)[n // 2], 4),
        "mean_rtf": round(sum(r["rtf"] for r in results) / n, 2),
        "by_category": {
            c: {"n": len(v),
                "intent_hit_rate": round(sum(r["hit_kw"] for r in v) / len(v), 4),
                "fallback_rate": round(sum(r["fallback_kw"] for r in v) / len(v), 4),
                "mean_cer": round(sum(r["cer"] for r in v) / len(v), 4)}
            for c, v in by_cat.items()
        },
        "misses": [r["id"] for r in results if not r["hit_kw"]],
        "false_fallback_on_inscope": [
            r["id"] for r in results
            if r["expected"] != "fallback" and r["fallback_kw"]],
        "false_intent_on_oos": [
            r["id"] for r in results
            if r["expected"] == "fallback" and r["intent"] is not None],
    }
    out_json = HERE / f"stt_results_{MODEL}_{TS}.json"
    out_json.write_text(json.dumps({"summary": summary, "results": results},
                                   ensure_ascii=False, indent=2),
                        encoding="utf-8")
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    print("WROTE", out_json)


if __name__ == "__main__":
    main()
