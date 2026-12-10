#!/usr/bin/env python3
"""D1 verification: per-turn TTS audio must match the displayed text.

- Runs two full 8-turn sessions (3-4yo) against the local server.
- For every turn: downloads the returned audio, transcribes it with the
  STT sidecar, and compares the transcript against (a) the displayed
  narration text and (b) the static beat narration from world.json.
  Expect (a) CER << (b) CER: the audio is the displayed text, not the
  static recording.
- Session 2's B08 (fixed scripted closing, identical text) must reuse
  session 1's cached audio (same audio_url hash + 'tts cache hit' in the
  server log).
- Also checks the tts route rejects bad names (traversal/short hash).
Usage: TOKEN=$(head -1 mvp/server/data/dev-token.txt) python3 mvp/server/verify-d1.py
"""
import base64
import json
import os
import re
import sys
import urllib.request

BASE = os.environ.get("BASE", "http://localhost:8080")
STT = os.environ.get("STT_URL", "http://127.0.0.1:8765")
TOKEN = os.environ["TOKEN"]
# world.json lives next to the server in the repo (mvp/content/); resolve
# relative to this script so the check runs on any checkout (local VM,
# seclead, ...). WORLD_PATH env overrides.
WORLD_PATH = os.environ.get(
    "WORLD_PATH",
    os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "content", "world.json"),
)
WORLD = json.load(open(WORLD_PATH))
STATIC = {b["id"]: b["narration_text"] for b in WORLD["beats"]}


def api(method, path, body=None):
    req = urllib.request.Request(BASE + path, method=method)
    req.add_header("Authorization", "Bearer " + TOKEN)
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        req.add_header("Content-Type", "application/json")
    with urllib.request.urlopen(req, data=data, timeout=120) as r:
        return json.loads(r.read() or b"{}")


def api_bytes(path):
    req = urllib.request.Request(BASE + path)
    req.add_header("Authorization", "Bearer " + TOKEN)
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()


def transcribe(wav_bytes, beat_id):
    body = json.dumps({
        "audio_base64": base64.b64encode(wav_bytes).decode(),
        "format": "wav", "beat_id": beat_id, "age_band": "3-4",
    }).encode()
    req = urllib.request.Request(STT + "/transcribe", data=body,
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return json.loads(r.read())


def norm(s):
    s = re.sub(r"[。！？；、，,\s\n]", "", s)
    return s


def cer(ref, hyp):
    """Character error rate on normalized strings (Levenshtein / len(ref))."""
    ref, hyp = norm(ref), norm(hyp)
    if not ref:
        return 1.0 if hyp else 0.0
    m, n = len(ref), len(hyp)
    prev = list(range(n + 1))
    for i in range(1, m + 1):
        cur = [i] + [0] * n
        for j in range(1, n + 1):
            cur[j] = min(prev[j] + 1, cur[j - 1] + 1,
                         prev[j - 1] + (0 if ref[i - 1] == hyp[j - 1] else 1))
        prev = cur
    return prev[n] / m


def run_session(label):
    sess = api("POST", "/api/sessions", {"age_band": "3-4"})
    sid = sess["session_id"]
    print(f"[{label}] session {sid[:8]}...", flush=True)
    turns = []
    choice_id, choice_text = "start", ""
    for i in range(8):
        t = api("POST", f"/api/sessions/{sid}/turns",
                {"choice_id": choice_id, "choice_text": choice_text})
        audio = api_bytes(t["audio_url"])
        tr = transcribe(audio, t["beat_id"])
        transcript = tr.get("transcript_simplified") or tr.get("transcript") or ""
        c_display = cer(t["text"], transcript)
        c_static = cer(STATIC[t["beat_id"]], transcript)
        turns.append({
            "beat": t["beat_id"], "audio_url": t["audio_url"],
            "tts_audio": t.get("tts_audio"), "fallback": t.get("fallback"),
            "text": t["text"], "transcript": transcript,
            "cer_display": round(c_display, 3), "cer_static": round(c_static, 3),
            "is_end": t.get("is_end"),
        })
        print(f"  {t['beat_id']} tts={t.get('tts_audio')} fb={t.get('fallback')} "
              f"url={t['audio_url'][:40]}... cer_display={c_display:.3f} "
              f"cer_static={c_static:.3f}", flush=True)
        print(f"    text: {t['text']!r}", flush=True)
        print(f"    heard: {transcript!r}", flush=True)
        if t.get("is_end"):
            break
        nxt = t["choices"][0]
        choice_id, choice_text = nxt["id"], nxt["label"]
    return turns


def main():
    s1 = run_session("session1")
    s2 = run_session("session2")
    bad = 0
    for t in s1 + s2:
        if t["tts_audio"] is not True:
            print(f"FAIL: {t['beat']} tts_audio != true"); bad += 1
        if t["cer_display"] > 0.35:
            print(f"FAIL: {t['beat']} cer_display {t['cer_display']} > 0.35"); bad += 1
        if t["cer_display"] >= t["cer_static"] and t["cer_static"] > 0.05:
            # audio must be closer to the displayed text than to the
            # static recording (unless the two texts are near-identical)
            print(f"FAIL: {t['beat']} audio not closer to displayed text "
                  f"({t['cer_display']} vs static {t['cer_static']})"); bad += 1
    b08_1 = [t for t in s1 if t["beat"] == "B08"][0]
    b08_2 = [t for t in s2 if t["beat"] == "B08"][0]
    if b08_1["audio_url"] != b08_2["audio_url"]:
        print("FAIL: B08 audio_url differs between sessions (no cache reuse)")
        bad += 1
    else:
        print("B08 cache reuse: same audio_url in both sessions:", b08_1["audio_url"])
    # tts route rejects bad names
    for path, want in [("/api/audio/tts/xyz.wav", 404),
                       ("/api/audio/tts/..%2f..%2fsecret.wav", 404),
                       ("/api/audio/tts/" + "0" * 64 + ".wav", 404)]:
        req = urllib.request.Request(BASE + path)
        req.add_header("Authorization", "Bearer " + TOKEN)
        try:
            urllib.request.urlopen(req, timeout=10)
            print(f"FAIL: {path} should be 404"); bad += 1
        except urllib.error.HTTPError as e:
            assert e.code == want, (path, e.code)
            print(f"  {path} -> {e.code} ok")
    print("FAILURES:", bad)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
