#!/usr/bin/env python3
"""Voice-selection verification against a server with clone voices.
Usage: TOKEN=<token> BASE=http://127.0.0.1:18084 python3 mvp/server/verify-voices.py
Never prints the token.

Flow:
- GET /api/voices: default xiao-ya first, at least one clone voice.
- Unknown voice on session create -> 400.
- For every listed voice: create a guided session with it (response
  echoes the voice), start turn -> tts_audio true, audio_url is a
  per-turn TTS file; download the audio and check the WAV sample
  rate (Piper 22050 Hz, ViiTorVoice clones 24000 Hz).
- Cache isolation: the same scripted B08 closing synthesized under
  two voices must produce two different cache files. (Checked via
  distinct audio_url hashes across voices for the start turn text
  only when texts happen to match; the sample-rate check is the
  primary per-voice proof.)
"""
import io, json, os, sys, urllib.request, urllib.error, wave

BASE = os.environ.get("BASE", "http://localhost:8080")
TOKEN = os.environ.get("TOKEN", "")
FAILURES = []


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + ((" :: " + str(detail)) if detail else ""))
    if not ok:
        FAILURES.append(name)


def api(method, path, body=None, raw=False):
    req = urllib.request.Request(BASE + path, method=method)
    req.add_header("Authorization", "Bearer " + TOKEN)
    data = json.dumps(body).encode() if body is not None else None
    if data:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, data=data, timeout=180) as r:
            payload = r.read()
            return r.status, payload if raw else json.loads(payload or b"{}")
    except urllib.error.HTTPError as e:
        payload = e.read()
        return e.code, payload if raw else json.loads(payload or b"{}")


def main():
    if not TOKEN:
        print("TOKEN env required")
        return 2
    status, data = api("GET", "/api/voices")
    check("GET /api/voices 200", status == 200, status)
    voices = data.get("voices", [])
    check("default is xiao-ya", data.get("default") == "xiao-ya", data.get("default"))
    check("xiao-ya listed first", bool(voices) and voices[0].get("id") == "xiao-ya", voices[:1])
    clones = [v for v in voices if v.get("id") != "xiao-ya"]
    check("at least one clone voice configured", len(clones) >= 1, [v.get("id") for v in voices])

    status, _ = api("POST", "/api/sessions", {"age_band": "3-4", "voice": "no-such-voice"})
    check("unknown voice -> 400", status == 400, status)

    audio_urls = {}
    for v in voices:
        vid = v["id"]
        status, sess = api("POST", "/api/sessions", {"age_band": "3-4", "voice": vid})
        check(f"{vid}: create session 200", status == 200, status)
        check(f"{vid}: session echoes voice", sess.get("voice") == vid, sess.get("voice"))
        sid = sess.get("session_id")
        status, turn = api("POST", f"/api/sessions/{sid}/turns",
                           {"choice_id": "start", "choice_text": ""})
        check(f"{vid}: start turn 200", status == 200, status)
        check(f"{vid}: tts_audio true", turn.get("tts_audio") is True, turn.get("audio_url"))
        url = turn.get("audio_url", "")
        audio_urls[vid] = url
        status, payload = api("GET", url, raw=True)
        check(f"{vid}: audio download 200", status == 200, status)
        try:
            with wave.open(io.BytesIO(payload)) as w:
                rate, channels = w.getframerate(), w.getnchannels()
        except Exception as e:
            rate, channels = None, None
            check(f"{vid}: audio is WAV", False, e)
        expected = 22050 if vid == "xiao-ya" else 24000
        check(f"{vid}: sample rate {expected}", rate == expected, rate)
        check(f"{vid}: mono", channels == 1, channels)
        status, info = api("GET", f"/api/sessions/{sid}")
        check(f"{vid}: session info voice", info.get("voice") == vid, info.get("voice"))

    distinct = len(set(audio_urls.values()))
    check("per-voice cache files distinct", distinct == len(audio_urls), audio_urls)

    print("")
    if FAILURES:
        print(f"SOME CHECKS FAILED: {len(FAILURES)}")
        return 1
    print("ALL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
