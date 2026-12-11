#!/usr/bin/env python3
"""Force-advance verification for the free-talk B01-loop fix.
Usage: TOKEN=<token> BASE=http://127.0.0.1:18083 LOG=/tmp/ks-force-test/server.log python3 mvp/server/verify-force.py
Never prints the token.

Background: with auto-continue on, the free session lingered on B01 for
five turns (start + two free-speech answers + a Skip fallback that
replayed the B01 opening + one more stay) before reaching B02, which
sounded like the story restarting from section 1. The fix forces a
continue turn to the next beat after the story has stayed on one beat
twice, and Skip/Spoiler fallbacks now use the NEXT beat's narration.

Flow (free mode, mode="free"):
- Turn 0 (start): B01, covered=[B01].
- Free speech "武松是谁？" -> stays B01 (streak 1).
- Free speech "武松去哪里？" -> stays B01 (streak 2).
- Continue "继续讲" -> MUST force-advance: beat B02, covered includes
  B02, and the server log must contain the "free force-advance" line.
- Two more continues -> progress keeps moving forward (B03, B04),
  never rewinds to B01.
Every turn asserts: <=3 sentences, no banned terms, tts_audio true,
mode "free", covered_beats monotonic.
"""
import json, os, re, sys, urllib.request, urllib.error

BASE = os.environ.get("BASE", "http://localhost:8080")
TOKEN = os.environ.get("TOKEN", "")
LOG = os.environ.get("LOG", "")

BEATS = ["B01", "B02", "B03", "B04", "B05", "B06", "B07", "B08"]
BANNED = ["打死", "血", "杀", "咬死"]
FAILURES = []


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + ((" :: " + str(detail)) if detail else ""))
    if not ok:
        FAILURES.append(name)


def beat_idx(b):
    return BEATS.index(b) if b in BEATS else -1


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


def sentences(text):
    parts = [p for p in re.split(r"[。！？\n]", text) if re.search(r"[\u4e00-\u9fffA-Za-z0-9]", p)]
    return len(parts)


def has_banned(text):
    return next((t for t in BANNED if t in text), None)


def check_turn(name, t, prev_covered=None):
    ok = "__http_error__" not in t
    check(name + " :: no http error", ok, t.get("__body__", "")[:200] if not ok else "")
    if not ok:
        return
    check(name + " :: mode free", t.get("mode") == "free", t.get("mode"))
    check(name + " :: tts_audio true", t.get("tts_audio") is True, t.get("audio_url"))
    check(name + " :: <=3 sentences", sentences(t.get("text", "")) <= 3, sentences(t.get("text", "")))
    check(name + " :: no banned term", has_banned(t.get("text", "")) is None, has_banned(t.get("text", "")))
    cb = t.get("covered_beats")
    check(name + " :: covered_beats present", isinstance(cb, list) and len(cb) > 0, cb)
    if prev_covered is not None and isinstance(cb, list):
        check(
            name + " :: covered monotonic",
            all(beat_idx(b) >= 0 for b in cb) and set(prev_covered) <= set(cb),
            cb,
        )
    return cb


def turn(sid, body):
    return api("POST", "/api/sessions/%s/turns" % sid, body)


def main():
    if not TOKEN:
        print("TOKEN env var is required")
        return 1
    s = api("POST", "/api/sessions", {"age_band": "3-4", "mode": "free"})
    if "__http_error__" in s:
        print("FAIL create session ::", s)
        return 1
    sid = s["session_id"]
    check("create free session :: mode free", s.get("mode") == "free", s.get("mode"))

    t0 = turn(sid, {"choice_id": "start", "choice_text": ""})
    cb = check_turn("start", t0)
    check("start :: beat B01", t0.get("beat_id") == "B01", t0.get("beat_id"))

    t1 = turn(sid, {"child_text": "武松是谁？"})
    cb = check_turn("free-speech 1", t1, cb)
    check("free-speech 1 :: stays B01", t1.get("beat_id") == "B01", t1.get("beat_id"))
    check("free-speech 1 :: free_speech true", t1.get("free_speech") is True, t1.get("free_speech"))

    t2 = turn(sid, {"child_text": "武松去哪里？"})
    cb = check_turn("free-speech 2", t2, cb)
    check("free-speech 2 :: stays B01", t2.get("beat_id") == "B01", t2.get("beat_id"))

    t3 = turn(sid, {"choice_id": "continue", "choice_text": "继续讲"})
    cb = check_turn("continue after 2 stays", t3, cb)
    check("continue after 2 stays :: beat B02", t3.get("beat_id") == "B02", t3.get("beat_id"))
    check(
        "continue after 2 stays :: B02 covered",
        isinstance(cb, list) and "B02" in cb,
        cb,
    )

    # The force path must have run: the server logs "free force-advance".
    if LOG:
        try:
            log_text = open(LOG, errors="replace").read()
        except OSError as e:
            log_text = ""
            print("WARN cannot read log:", e)
        check(
            "force-advance logged",
            "free force-advance" in log_text,
            "no 'free force-advance' line in log",
        )
    else:
        print("SKIP force-advance log check (LOG not set)")

    t4 = turn(sid, {"choice_id": "continue", "choice_text": "继续讲"})
    cb = check_turn("continue 2", t4, cb)
    check("continue 2 :: beat B03", t4.get("beat_id") == "B03", t4.get("beat_id"))

    t5 = turn(sid, {"choice_id": "continue", "choice_text": "继续讲"})
    cb = check_turn("continue 3", t5, cb)
    check("continue 3 :: beat B04", t5.get("beat_id") == "B04", t5.get("beat_id"))
    check(
        "continue 3 :: never back to B01 text",
        t5.get("beat_id") != "B01",
        t5.get("beat_id"),
    )

    print("FAILURES: %d" % len(FAILURES))
    return 1 if FAILURES else 0


if __name__ == "__main__":
    sys.exit(main())
