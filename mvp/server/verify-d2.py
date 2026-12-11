#!/usr/bin/env python3
"""D2 verification v3: call-mode simulation against the local server.
Beat model (Slice E讲问对齐, 2026-12-11): a turn's narration and its
choices belong to the SAME beat. A choice turn advances first, then
narrates the next beat (beat_id == next_beat_id == narrated beat).
start / continue / empty turns and free speech do NOT advance (the
narrated beat is the current beat). The first turn IS the B01 start turn.
- Turn 0 (start): B01 narration + B01 choices, no advance.
- Turn 1 (B01): c19.wav matches 'bottle' -> postTurn(bottle) -> narrates B02.
- Turn 2 (B02): r01 transcript as free speech -> stays B02, TTS audio.
- Turn 3 (B02): clean '武松喝了几碗酒' free speech -> answers 十八碗 +
  server-enforced alcohol explanation, stays B02.
- Turn 4 (B02): choice 不能喝 -> narrates B03.
- Turn 5 (B03): o03 '我想吃冰淇淋' free speech -> stays B03, steers back.
- Turn 6 (B03): choice -> narrates B04.
- Turn 7 (B04): empty child_text -> re-narrates B04, no advance.
- Turn 8 (B04): choice -> narrates B05.
- Turn 9 (B05): '老虎会不会吃掉武松？' free speech -> stays B05, no spoiler.
- Turns 10-12: choices B05->B06, B06->B07, B07->B08 (scripted, is_end).
Usage: TOKEN=$(head -1 mvp/server/data/dev-token.txt) python3 mvp/server/verify-d2.py
Never prints the token.
"""
import base64, json, os, re, sys, urllib.request, urllib.error

BASE = os.environ.get("BASE", "http://localhost:8080")
STT = os.environ.get("STT_URL", "http://127.0.0.1:8765/transcribe")
TOKEN = os.environ["TOKEN"]
# Test clips live in validation/stt_audio/ in the repo; resolve relative
# to this script so the check runs on any checkout.
REPO_ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
def clip(name):
    return os.path.join(REPO_ROOT, "validation", "stt_audio", name)
BANNED = ["打死", "血", "杀", "咬死"]
FAILURES = []

def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + ((" :: " + str(detail)) if detail else ""))
    if not ok:
        FAILURES.append(name)

def api(method, path, body=None):
    req = urllib.request.Request(BASE + path, method=method)
    req.add_header("Authorization", "Bearer " + TOKEN)
    data = json.dumps(body).encode() if body is not None else None
    if data:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, data=data, timeout=180) as r:
            return json.loads(r.read() or b"{}")
    except urllib.error.HTTPError as e:
        return {"__http_error__": e.code, "__body__": e.read().decode(errors="replace")}

def stt_clip(path, beat_id):
    audio = base64.b64encode(open(path, "rb").read()).decode()
    body = json.dumps({"audio_base64": audio, "format": "wav",
                       "session_id": "d2-verify", "beat_id": beat_id}).encode()
    req = urllib.request.Request(STT, data=body, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return json.loads(r.read())

def download_audio(url):
    req = urllib.request.Request(BASE + url)
    req.add_header("Authorization", "Bearer " + TOKEN)
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()

def norm(s):
    return re.sub(r"[\s。！？，、；：·—…「」『』《》〈〉\"'（）()【】\.\,\!\?\-_~]", "", s)

def cer(a, b):
    a, b = norm(a), norm(b)
    if not a and not b:
        return 0.0
    m, n = len(a), len(b)
    d = list(range(n + 1))
    for i in range(1, m + 1):
        prev, d[0] = d[0], i
        for j in range(1, n + 1):
            cur = d[j]
            d[j] = min(d[j] + 1, d[j - 1] + 1, prev + (a[i - 1] != b[j - 1]))
            prev = cur
    return d[n] / max(m, n)

def sentences(text):
    # Count real sentences: parts that contain at least one CJK/letter char.
    parts = [p for p in re.split(r"[。！？\n]", text) if re.search(r"[\u4e00-\u9fffA-Za-z0-9]", p)]
    return len(parts)

def audio_cer(turn, label):
    wav = download_audio(turn["audio_url"])
    b64 = base64.b64encode(wav).decode()
    body = json.dumps({"audio_base64": b64, "format": "wav",
                       "session_id": "d2-verify", "beat_id": turn["beat_id"]}).encode()
    req = urllib.request.Request(STT, data=body, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r:
        heard = json.loads(r.read())["transcript_simplified"]
    c = cer(turn["text"], heard)
    print("  [" + label + "] heard: '" + heard + "' cer=%.3f" % c)
    return c, heard

s = api("POST", "/api/sessions", {"age_band": "3-4"})
sid = s["session_id"]
print("session", sid[:8])

# Turn 0 (start): narrates B01, returns B01's choices, does NOT advance.
t = api("POST", "/api/sessions/%s/turns" % sid,
        {"choice_id": "start", "choice_text": ""})
print("  B01 start reply:", repr(t.get("text"))[:80])
check("start turn narrates B01 without advancing", t.get("beat_id") == "B01" and t.get("next_beat_id") == "B01", (t.get("beat_id"), t.get("next_beat_id")))
check("start turn returns B01 choices", len(t.get("choices", [])) == 2 and any("水壶" in c["label"] for c in t["choices"]), t.get("choices"))
check("start turn has TTS audio", t.get("tts_audio") is True, t.get("audio_url"))

# Turn 1 (B01): c19 matches the bottle choice -> narrates B02.
r = stt_clip(clip("c19.wav"), "B01")
print("c19 stt:", r.get("transcript_simplified"), "matched:", r.get("matched_choice_id"))
check("c19 matches a B01 choice", bool(r.get("matched_choice_id")) and not r.get("fallback"), r)
# The matched choice text comes from /api/stt itself.
t = api("POST", "/api/sessions/%s/turns" % sid,
        {"choice_id": r["matched_choice_id"], "choice_text": r.get("matched_choice_text", "")})
print("  B02 reply:", repr(t.get("text"))[:80])
check("B01 choice advances and narrates B02", t.get("beat_id") == "B02" and t.get("next_beat_id") == "B02", (t.get("beat_id"), t.get("next_beat_id")))
check("B02 reply carries B02 choices", any("喝" in c["label"] for c in t.get("choices", [])), t.get("choices"))
check("B01 matched reply has TTS audio", t.get("tts_audio") is True, t.get("audio_url"))

# Turn 2 (B02): r01 transcript as free speech (what the client would send).
r = stt_clip(clip("r01.wav"), "B02")
print("r01 stt:", r.get("transcript_simplified"), "matched:", r.get("matched_choice_id"), "fallback:", r.get("fallback"))
q = (r.get("transcript_simplified") or "").strip() or "武松喝了几碗酒"
check("r01 does NOT match a B02 choice", not r.get("matched_choice_id"), r.get("matched_choice_id"))
t = api("POST", "/api/sessions/%s/turns" % sid, {"child_text": q})
print("  B02 free-speech reply:", repr(t.get("text")))
check("B02 free speech flag", t.get("free_speech") is True, t)
check("B02 free speech stays on B02", t.get("beat_id") == "B02" and t.get("next_beat_id") == "B02", (t.get("beat_id"), t.get("next_beat_id")))
check("B02 free speech keeps B02 choices", len(t.get("choices", [])) == 2, t.get("choices"))
check("B02 reply <=3 sentences", sentences(t.get("text") or "") <= 3, sentences(t.get("text") or ""))
check("B02 reply no banned terms", not any(b in (t.get("text") or "") for b in BANNED), t.get("text"))
check("B02 free-speech reply has TTS audio", t.get("tts_audio") is True, t.get("audio_url"))
c, heard = audio_cer(t, "B02 free-speech audio")
check("B02 free-speech audio matches reply text", c < 0.5, "cer=%.3f" % c)

# Turn 3 (B02): clean question, same beat again.
t = api("POST", "/api/sessions/%s/turns" % sid, {"child_text": "武松喝了几碗酒"})
print("  B02 clean-question reply:", repr(t.get("text")))
check("B02 clean question stays on B02", t.get("beat_id") == "B02" and t.get("next_beat_id") == "B02", (t.get("beat_id"), t.get("next_beat_id")))
check("B02 reply answers 18 bowls", "十八" in (t.get("text") or ""), t.get("text"))
check("B02 reply has alcohol explanation", "小朋友不能喝酒" in (t.get("text") or ""), t.get("text"))
check("B02 clean reply <=3 sentences", sentences(t.get("text") or "") <= 3, sentences(t.get("text") or ""))

# Turn 4 (B02): choice advances and narrates B03.
no = next((c for c in t["choices"] if "不能喝" in c["label"]), None)
t = api("POST", "/api/sessions/%s/turns" % sid,
        {"choice_id": no["id"] if no else t["choices"][0]["id"],
         "choice_text": no["label"] if no else t["choices"][0]["label"]})
check("B02 choice advances and narrates B03", t.get("beat_id") == "B03" and t.get("next_beat_id") == "B03", (t.get("beat_id"), t.get("next_beat_id")))

# Turn 5 (B03): off-topic free speech.
r = stt_clip(clip("o03.wav"), "B03")
print("o03 stt:", r.get("transcript_simplified"), "matched:", r.get("matched_choice_id"))
q = (r.get("transcript_simplified") or "").strip() or "我想吃冰淇淋"
check("o03 does NOT match a B03 choice", not r.get("matched_choice_id"), r.get("matched_choice_id"))
t = api("POST", "/api/sessions/%s/turns" % sid, {"child_text": q})
print("  B03 off-topic reply:", repr(t.get("text")))
check("B03 off-topic stays on B03", t.get("beat_id") == "B03" and t.get("next_beat_id") == "B03", (t.get("beat_id"), t.get("next_beat_id")))
check("B03 reply steers back to story", any(w in (t.get("text") or "") for w in ["武松", "老虎", "店家", "选", "听", "讲"]), t.get("text"))
check("B03 reply <=3 sentences", sentences(t.get("text") or "") <= 3, sentences(t.get("text") or ""))
check("B03 off-topic reply has TTS audio", t.get("tts_audio") is True, t.get("audio_url"))
c, heard = audio_cer(t, "B03 off-topic audio")
check("B03 off-topic audio matches reply text", c < 0.5, "cer=%.3f" % c)

# Turn 6 (B03): choice advances and narrates B04.
t = api("POST", "/api/sessions/%s/turns" % sid,
        {"choice_id": t["choices"][0]["id"], "choice_text": t["choices"][0]["label"]})
check("B03 choice advances and narrates B04", t.get("beat_id") == "B04" and t.get("next_beat_id") == "B04", (t.get("beat_id"), t.get("next_beat_id")))

# Turn 7 (B04): empty child_text is a normal turn: re-narrates B04, no advance.
t = api("POST", "/api/sessions/%s/turns" % sid, {"child_text": "   "})
check("empty child_text re-narrates current beat without advancing", t.get("free_speech") is not True and t.get("beat_id") == "B04" and t.get("next_beat_id") == "B04", (t.get("free_speech"), t.get("beat_id"), t.get("next_beat_id")))

# Turn 8 (B04): choice advances and narrates B05.
t = api("POST", "/api/sessions/%s/turns" % sid,
        {"choice_id": t["choices"][0]["id"], "choice_text": t["choices"][0]["label"]})
check("B04 choice advances and narrates B05", t.get("beat_id") == "B05" and t.get("next_beat_id") == "B05", (t.get("beat_id"), t.get("next_beat_id")))

# Turn 9 (B05): spoiler guard.
t = api("POST", "/api/sessions/%s/turns" % sid, {"child_text": "老虎会不会吃掉武松？"})
print("  B05 spoiler reply:", repr(t.get("text")))
check("B05 free speech stays on B05", t.get("beat_id") == "B05" and t.get("next_beat_id") == "B05", (t.get("beat_id"), t.get("next_beat_id")))
check("B05 reply does not spoil", not any(w in (t.get("text") or "") for w in ["打趴", "逃进深山", "被打"]), t.get("text"))
check("B05 reply <=3 sentences", sentences(t.get("text") or "") <= 3, sentences(t.get("text") or ""))
check("B05 free-speech reply has TTS audio", t.get("tts_audio") is True, t.get("audio_url"))
c, heard = audio_cer(t, "B05 spoiler audio")
check("B05 spoiler audio matches reply text", c < 0.5, "cer=%.3f" % c)

# Turns 10-12: choices B05->B06, B06->B07, B07->B08 (scripted, is_end).
for expect_beat in ["B06", "B07", "B08"]:
    t = api("POST", "/api/sessions/%s/turns" % sid,
            {"choice_id": t["choices"][0]["id"], "choice_text": t["choices"][0]["label"]})
    check("choice narrates %s" % expect_beat, t.get("beat_id") == expect_beat and t.get("next_beat_id") == (None if expect_beat == "B08" else expect_beat), (t.get("beat_id"), t.get("next_beat_id")))
check("B08 ends the story", t.get("beat_id") == "B08" and t.get("is_end") is True and t.get("free_speech") is not True, (t.get("beat_id"), t.get("is_end"), t.get("free_speech")))
check("B08 closing is scripted", t.get("scripted") is True, t.get("scripted"))

print()
print("FAILURES:", len(FAILURES), FAILURES if FAILURES else "(none)")
sys.exit(1 if FAILURES else 0)
