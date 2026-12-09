#!/usr/bin/env python3
"""End-to-end verification for the wusong-story-server slice-1 fixes.

3-4-year-old session, 8 turns B01..B08, then a 9th turn (expect 409).
Mirrors the slice-1 e2e run (e2e-20261209.jsonl). If QWEN_API_KEY is not
set, the server runs in world-file fallback mode and every turn reports
fallback:true — that is expected and reported, not hidden.

Usage: python3 verify-e2e-fix.py [--base http://localhost:8080]
Writes ../e2e-20261209-fix.jsonl (one JSON object per turn + a summary
object + any Qwen diagnostics lines collected during the run).
"""
import json
import re
import sys
import time
import urllib.request
import urllib.error

BASE = sys.argv[sys.argv.index("--base") + 1] if "--base" in sys.argv else "http://localhost:8080"
BANNED = ["打死", "血", "杀", "咬死"]
OUT = "e2e-20261209-fix.jsonl"  # written from mvp/ (see main)


def req(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(BASE + path, data=data, method=method,
                               headers={"Content-Type": "application/json"})
    t0 = time.time()
    try:
        with urllib.request.urlopen(r, timeout=180) as resp:
            return resp.status, json.loads(resp.read() or b"{}"), time.time() - t0
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or b"{}"), time.time() - t0


def sentence_count(text):
    return sum(1 for p in re.split(r"[。！？；\n]+", text)
               if any(c.isalnum() for c in p.strip()))


def mentions_wine(text):
    return ("酒" in text.replace("酒店", "")) or ("醉" in text)


def alcohol_explained(text):
    return ("小朋友不能喝酒" in text) or ("小朋友一口都不能喝" in text)


def main():
    import os
    out_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", OUT)
    status, health, _ = req("GET", "/api/health")
    assert status == 200, f"health failed: {status} {health}"
    print(f"health: {health}")

    status, sess, _ = req("POST", "/api/sessions", {"age_band": "3-4"})
    assert status == 200, f"create session failed: {status} {sess}"
    sid = sess["session_id"]
    print(f"session: {sid}")

    rows = []
    for turn in range(1, 9):
        # Mirror slice 1: take the 2nd choice when offered (choice_id 2nd).
        status, resp, dt = req("POST", f"/api/sessions/{sid}/turns", {})
        assert status == 200, f"turn {turn} failed: {status} {resp}"
        text = resp["text"]
        row = {
            "turn": turn,
            "beat": resp["beat_id"],
            "next": resp.get("next_beat_id"),
            "latency_s": round(dt, 2),
            "sentences": sentence_count(text),
            "choices": len(resp["choices"]),
            "is_end": resp["is_end"],
            "fallback": resp["fallback"],
            "intercepted": resp.get("intercepted", False),
            "scripted": resp.get("scripted", False),
            "banned": [t for t in BANNED if t in text],
            "mentions_wine": mentions_wine(text),
            "alcohol_explained": alcohol_explained(text) if mentions_wine(text) else None,
            "text": text,
        }
        rows.append(row)
        print(f"turn {turn} {row['beat']}: {row['latency_s']}s sentences={row['sentences']} "
              f"fallback={row['fallback']} banned={row['banned']} wine={row['mentions_wine']} "
              f"explained={row['alcohol_explained']}")
        # Turns are sent choice-free (choice_id optional); the server
        # records the turn and advances along the fixed main line.
    # Audio checks
    audio = {}
    for i in range(1, 9):
        beat = f"B0{i}"
        try:
            with urllib.request.urlopen(BASE + f"/api/audio/{beat}.wav", timeout=30) as r:
                audio[beat] = {"status": r.status, "bytes": len(r.read()),
                               "type": r.headers.get("Content-Type")}
        except urllib.error.HTTPError as e:
            audio[beat] = {"status": e.code}
    print("audio:", {k: v.get("status") for k, v in audio.items()})
    # 9th turn must be 409
    status, resp, _ = req("POST", f"/api/sessions/{sid}/turns", {})
    print(f"9th turn: {status} {resp}")
    assert status == 409, f"9th turn expected 409, got {status}"

    summary = {
        "summary": True,
        "mode": "live" if not any(r["fallback"] for r in rows) else "fallback (no QWEN_API_KEY)",
        "beats_in_order": [r["beat"] for r in rows] == [f"B0{i}" for i in range(1, 9)],
        "max_sentences": max(r["sentences"] for r in rows),
        "banned_total": sum(len(r["banned"]) for r in rows),
        "b02_alcohol_explained": next(r["alcohol_explained"] for r in rows if r["beat"] == "B02"),
        "b02_mentions_wine": next(r["mentions_wine"] for r in rows if r["beat"] == "B02"),
        "b02_text": next(r["text"] for r in rows if r["beat"] == "B02"),
        "empty_qwen_replies": None,  # filled from diagnostics file below
        "audio": audio,
        "ninth_turn_status": status,
    }
    with open(out_path, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
        # Diagnostics lines collected during the run (if any empty Qwen reply occurred).
        diag_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "diagnostics.jsonl")
        diag_lines = []
        if os.path.exists(diag_path):
            with open(diag_path, encoding="utf-8") as df:
                diag_lines = [json.loads(l) for l in df if l.strip()]
        summary["empty_qwen_replies"] = len([d for d in diag_lines
                                             if d.get("event") == "qwen_empty_content"])
        summary["diagnostics_events"] = [d.get("event") for d in diag_lines]
        for d in diag_lines:
            f.write(json.dumps({"diagnostics": d}, ensure_ascii=False) + "\n")
        f.write(json.dumps(summary, ensure_ascii=False) + "\n")
    print(json.dumps(summary, ensure_ascii=False, indent=1))
    print(f"wrote {out_path}")


if __name__ == "__main__":
    main()
