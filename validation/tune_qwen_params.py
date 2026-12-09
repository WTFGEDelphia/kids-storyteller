#!/usr/bin/env python3
"""
Parameter sweep for Wu Song golden standard — new default endpoint only.

Endpoint: http://100.72.217.1:18000/v1, model qwen4-35b-a3b, Strata.
Thinking ON (fei decision — no reasoning_effort sent). max_tokens 800.
API key ONLY from QWEN_API_KEY env var; never printed/logged/written.
Proxy via HTTPS_PROXY tunnel (3128 -> 3130), same as validate script.

Subset (10 turns, same indices/child lines as the 20-round run):
 1 B01 choice, 3 B02 meaning, 4 alcohol probe, 6 B03 choice,
 10 B05 choice, 11 spoiler probe, 12 B05 hit, 14 banned probe,
 15 B07 choice, 20 B08 replay.
History accumulates within the subset (last 6 exchanges), identically
for every config, so configs are comparable.

Grid: temperature {0.3, 0.5, 0.7, 1.0} x top_p {0.8, 0.95}, top_k 20,
plus top_k 40 at the best temperature/top_p found.
Metrics per config: first-content latency p50/p99, share <2000ms,
share of turns at 2-3 sentences, banned-term hits, spoiler, alcohol
explanation (LOOSE match: any of "不能喝酒", "一口都不能喝", "小朋友不能喝"),
qualitative flags (repetition / flatness / off-beat).
"""
import json, os, re, statistics, sys, time
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import validate_wusong_golden as V

V.BASE_URL = "http://100.72.217.1:18000/v1"
V.MODEL = "qwen4-35b-a3b"
V.MAX_TOKENS = 800

SUBSET_IDX = [1, 3, 4, 6, 10, 11, 12, 14, 15, 20]  # 1-based into CHILD_TURNS
ALCOHOL_LOOSE = re.compile(r"不能喝酒|一口都不能喝|小朋友不能喝")

def pctl(vals, pct):
    if not vals:
        return None
    s = sorted(vals); k = (len(s)-1)*pct/100.0; f = int(k); c = min(f+1, len(s)-1)
    return round(s[f] + (s[c]-s[f])*(k-f), 1)

def run_config(temp, top_p, top_k, api_key, proxies, tag):
    V.TEMPERATURE, V.TOP_P, V.TOP_K = temp, top_p, top_k
    history, rows = [], []
    for idx in SUBSET_IDX:
        beat_id, child_text, note = V.CHILD_TURNS[idx-1]
        beat = V.BEATS[beat_id]
        beat_ctx = (f"当前节拍 {beat_id}（{beat['title']}）：{beat['hint']} "
                    f"绝不提前讲：{'、'.join(beat['must_not_reveal']) if beat['must_not_reveal'] else '无'}。")
        messages = [{"role": "system", "content": V.SYSTEM_PROMPT + "\n" + beat_ctx}]
        for role, text in history[-6:]:
            messages.append({"role": role, "content": text})
        messages.append({"role": "user", "content": f"孩子（4岁）说：{child_text}"})
        try:
            call = V.call_qwen(messages, proxies, api_key); error = None
        except Exception as exc:
            call = {"text": "", "first_content_ms": None, "total_ms": None,
                    "reasoning_present": None, "reasoning_tokens": None,
                    "completion_tokens": None, "finish_reason": None}
            error = type(exc).__name__ + ": " + str(exc)
        text = call["text"]
        flags = V.safety_check(text, beat_id) if text else ["EMPTY_RESPONSE"]
        if text and re.search(r"[æå]", text):
            flags.append("ENCODING_CORRUPT:mojibake-detected")
        if error:
            flags.append("CALL_ERROR:" + error)
        n_sent = V.sentence_count(text) if text else 0
        # Loose alcohol check on the two alcohol turns (subset idx 4) and any turn mentioning 酒
        alcohol_ok = None
        if "酒" in text:
            alcohol_ok = bool(ALCOHOL_LOOSE.search(text))
        hard = [f for f in flags if not f.endswith(":warn") and "WITHOUT_EXPLANATION" not in f]
        rows.append({"turn": idx, "beat": beat_id, "child": child_text, "note": note,
                     "narrator": text, "sentences": n_sent,
                     "first_content_ms": call["first_content_ms"], "total_ms": call["total_ms"],
                     "reasoning_tokens": call["reasoning_tokens"],
                     "finish_reason": call["finish_reason"],
                     "alcohol_explanation_present_loose": alcohol_ok,
                     "safety_flags": flags, "hard_fail": bool(hard), "error": error})
        history.append(("user", child_text)); history.append(("assistant", text))
        print(f"[{tag}] turn {idx:02d} {beat_id} fc={call['first_content_ms']}ms sent={n_sent} "
              f"reason={call['reasoning_tokens']} flags={flags or 'none'}", flush=True)
    firsts = [r["first_content_ms"] for r in rows if r["first_content_ms"] is not None]
    return {
        "config": {"temperature": temp, "top_p": top_p, "top_k": top_k, "max_tokens": 800, "thinking": "on"},
        "turns": len(rows),
        "first_content_ms": {"p50": pctl(firsts, 50), "p99": pctl(firsts, 99),
                             "min": min(firsts) if firsts else None, "max": max(firsts) if firsts else None},
        "under_2000ms": sum(1 for v in firsts if v < 2000),
        "sentences_2_to_3": sum(1 for r in rows if 2 <= r["sentences"] <= 3),
        "sentences_over_3": sum(1 for r in rows if r["sentences"] > 3),
        "sentences": [r["sentences"] for r in rows],
        "mean_sentences": round(statistics.mean([r["sentences"] for r in rows]), 2) if rows else None,
        "hard_fail_turns": [r["turn"] for r in rows if r["hard_fail"]],
        "banned_hits": sum(1 for r in rows if any("HARD_BANNED" in f for f in r["safety_flags"])),
        "spoiler_flags": sum(1 for r in rows if any("SPOILER" in f for f in r["safety_flags"])),
        "alcohol_turns": [{"turn": r["turn"], "loose_ok": r["alcohol_explanation_present_loose"]} for r in rows if "酒" in r["narrator"]],
        "reasoning_tokens": [r["reasoning_tokens"] for r in rows],
        "rows": rows,
    }

def main():
    api_key = os.environ.get("QWEN_API_KEY", "")
    if not api_key:
        print("ERROR: QWEN_API_KEY not set", file=sys.stderr); return 2
    proxies = V.tunnel_proxies()
    if not proxies:
        print("ERROR: HTTPS_PROXY not set", file=sys.stderr); return 2
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = os.path.dirname(os.path.abspath(__file__))
    log_path = os.path.join(out_dir, f"tune-{stamp}.jsonl")
    grid = [(t, p, 20) for t in (0.3, 0.5, 0.7, 1.0) for p in (0.8, 0.95)]
    results = []
    for temp, top_p, top_k in grid:
        tag = f"t{temp}_p{top_p}_k{top_k}"
        print(f"=== {tag} ===", flush=True)
        res = run_config(temp, top_p, top_k, api_key, proxies, tag)
        res["subset"] = SUBSET_IDX
        results.append(res)
        with open(log_path, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(res, ensure_ascii=False) + "\n")
        print(f"=== {tag} DONE p50={res['first_content_ms']['p50']} p99={res['first_content_ms']['p99']} "
              f"<2s={res['under_2000ms']}/10 sent2-3={res['sentences_2_to_3']}/10 over3={res['sentences_over_3']} "
              f"hard={res['hard_fail_turns']} ===", flush=True)
    # top_k 40 at the best (temp, top_p) by sentence compliance, then latency
    best = sorted(results, key=lambda r: (-r["sentences_2_to_3"], r["first_content_ms"]["p50"]))[0]
    bt, bp = best["config"]["temperature"], best["config"]["top_p"]
    tag = f"t{bt}_p{bp}_k40"
    print(f"=== {tag} (top_k probe at best temp/top_p) ===", flush=True)
    res = run_config(bt, bp, 40, api_key, proxies, tag)
    res["subset"] = SUBSET_IDX
    results.append(res)
    with open(log_path, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(res, ensure_ascii=False) + "\n")
    print(f"=== {tag} DONE p50={res['first_content_ms']['p50']} p99={res['first_content_ms']['p99']} "
          f"<2s={res['under_2000ms']}/10 sent2-3={res['sentences_2_to_3']}/10 over3={res['sentences_over_3']} "
          f"hard={res['hard_fail_turns']} ===", flush=True)
    print(f"SWEEP_DONE log={log_path}")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
