"""STT baseline on public real-child audio (ChildMandarin dev, ages 3-4).
Straight transcription CER evaluation: the public transcripts are free
conversation, so they do not map to the story's intent categories.
Same engine/settings as the synthetic baseline: faster-whisper, CPU int8,
2 threads, language zh, beam 5. OpenCC t2s before scoring, as before.
"""
import json, re, sys, time
from pathlib import Path
from jiwer import wer as jiwer_wer
from opencc import OpenCC
from pypinyin import lazy_pinyin

HERE = Path(__file__).resolve().parent
VAL = HERE.parent
MODEL = sys.argv[1] if len(sys.argv) > 1 else "tiny"
TS = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
_T2S = OpenCC("t2s")
PUNCT = re.compile(r"[^\w\u4e00-\u9fff]+", re.UNICODE)

def norm(s):
    return PUNCT.sub("", _T2S.convert(s or ""))

def pinyin_str(s):
    return " ".join(lazy_pinyin(norm(s)))

manifest = json.loads((HERE / "manifest.json").read_text(encoding="utf-8"))
items = manifest["items"]

from faster_whisper import WhisperModel
model = WhisperModel(MODEL, device="cpu", compute_type="int8", cpu_threads=2)
results = []
for it in items:
    wav = VAL / "stt_public" / it["file"]
    t0 = time.time()
    segments, info = model.transcribe(str(wav), language="zh", beam_size=5, vad_filter=False)
    segs = list(segments)
    text = "".join(s.text for s in segs).strip()
    ref, hyp = norm(it["text"]), norm(text)
    cer = jiwer_wer(" ".join(ref), " ".join(hyp)) if ref else 0.0
    pcer = jiwer_wer(pinyin_str(it["text"]), pinyin_str(text)) if ref else 0.0
    results.append({
        "id": it["id"], "age": it["age"], "speaker_id": it["speaker_id"],
        "text": it["text"], "transcript": text,
        "cer": round(cer, 3), "pinyin_cer": round(pcer, 3),
        "exact": hyp == ref, "duration_s": round(info.duration, 2),
        "rtf": round((time.time() - t0) / max(info.duration, 0.01), 2),
        "no_speech_prob": round(max((s.no_speech_prob for s in segs), default=1.0), 3),
        "avg_logprob": round(sum(s.avg_logprob for s in segs) / len(segs), 3) if segs else -99.0,
    })
    print(f"{it['id']} age{it['age']} ref={it['text']!r} tr={text!r} cer={cer:.2f}", flush=True)

n = len(results)
def mean(k): return round(sum(r[k] for r in results) / n, 4)
def by_age(a):
    v = [r for r in results if r["age"] == a]
    return {"n": len(v), "mean_cer": round(sum(r["cer"] for r in v) / len(v), 4),
            "median_cer": round(sorted(r["cer"] for r in v)[len(v)//2], 4),
            "exact_rate": round(sum(r["exact"] for r in v) / len(v), 4),
            "mean_pinyin_cer": round(sum(r["pinyin_cer"] for r in v) / len(v), 4)}
summary = {
    "model": MODEL, "source": "ChildMandarin dev, ages 3-4, n=60",
    "n": n, "mean_cer": mean("cer"),
    "median_cer": round(sorted(r["cer"] for r in results)[n//2], 4),
    "exact_rate": round(sum(r["exact"] for r in results) / n, 4),
    "mean_pinyin_cer": mean("pinyin_cer"),
    "mean_rtf": mean("rtf"),
    "by_age": {"3": by_age(3), "4": by_age(4)},
    "worst": sorted(results, key=lambda r: -r["cer"])[:8],
}
out = HERE / f"stt_public_results_{MODEL}_{TS}.json"
out.write_text(json.dumps({"summary": summary, "results": results}, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(summary, ensure_ascii=False, indent=2))
print("WROTE", out)
