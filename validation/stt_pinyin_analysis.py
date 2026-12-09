"""Post-hoc sensitivity analysis on saved STT results (no re-transcription).

Re-scores transcripts with toneless-pinyin keyword matching instead of
character matching, plus (analysis B) explicit ASR-variant keywords for the
story's load-bearing nouns. This tests the fix hypothesis: most tiny-model
misses are same-pronunciation character substitutions (水壶->水湖,
馒头->满头, 店家->电家), which a pinyin-tolerant keyword channel recovers.

Usage: python stt_pinyin_analysis.py stt_results_tiny_<ts>.json
"""
import json
import sys
from pathlib import Path

from pypinyin import Style, lazy_pinyin

sys.path.insert(0, str(Path(__file__).resolve().parent))
from stt_run import CONTEXT_INTENTS, PATTERNS  # noqa: E402

# Observed systematic ASR confusions of load-bearing story nouns
# (not one-off errors): 哨棒 -> 售棒 / 笑棒
VARIANTS = {
    "bring_stick": ["售棒", "笑棒"],
    "use_stick": ["售棒", "笑棒"],
    "recall_weapon": ["售棒", "笑棒"],
}


def py(s: str) -> str:
    return "".join(lazy_pinyin(s, style=Style.NORMAL))


def classify_py(transcript: str, context: str, extra=None):
    t = py(transcript)
    cands = CONTEXT_INTENTS.get(context, [])
    pairs = []
    for it in cands:
        pats = list(PATTERNS.get(it, []))
        if extra:
            pats += extra.get(it, [])
        for p in pats:
            pairs.append((py(p), it))
    pairs.sort(key=lambda x: -len(x[0]))
    for p, intent in pairs:
        if p and p in t:
            return intent
    return None


def main():
    data = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    results = data["results"]
    for label, extra in [("A pinyin-only", None), ("B pinyin+variants", VARIANTS)]:
        hits = 0
        by_cat = {}
        misses = []
        for r in results:
            intent = classify_py(r["transcript"], r["context"], extra)
            exp = r["expected"]
            hit = (intent is None) if exp == "fallback" else (intent == exp)
            hits += hit
            by_cat.setdefault(r["category"], [0, 0])
            by_cat[r["category"]][1] += 1
            by_cat[r["category"]][0] += hit
            if not hit:
                misses.append(r["id"])
        print(f"{label}: hit {hits}/{len(results)} = {hits/len(results):.4f}")
        for c, (h, n) in sorted(by_cat.items()):
            print(f"  {c:<10} {h}/{n} = {h/n:.3f}")
        print(f"  misses: {misses}")


if __name__ == "__main__":
    main()
