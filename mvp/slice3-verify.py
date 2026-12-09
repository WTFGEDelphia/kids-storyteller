#!/usr/bin/env python3
"""Slice 3 end-to-end verification (live, against the running server).

Reads the dev token from mvp/server/data/dev-token.txt (0600, gitignored)
into memory only. NEVER prints the token (or the Qwen key) to stdout, the
log file, or anywhere else: results are reported as PASS/FAIL + status
codes + beat ids only.

Steps:
  1. health public; no-token / bogus-token -> 401 (sessions, resume, audio)
  2. existing resume-test session GET -> B05 / row_version 4 / 4 turns
  3. fresh 3-4 session, turns B01-B04
  4. restart the server mid-story (kill pid, ./start.sh), then
     GET resume -> still B05 / row_version 4 / 4 turns
  5. finish B05-B08, B08 is_end, 9th turn -> 409
  6. audio with token 200 audio/wav, without token 401
  7. rotation probe: CLI issue-token without a parent password ->
     expect refusal (no password is attempted, none is asked of the user)
  8. secret grep: raw dev token must not appear in the DB file, server
     logs, client code, or any git-tracked file; .env / dev-token.txt /
     .db must be untracked (gitignored).

Usage: python3 slice3-verify.py  (run from the mvp/ directory)
Log: slice-3-verify.log (same directory; contains no secrets).
"""
import json
import os
import re
import subprocess
import sys
import time
import urllib.request
import urllib.error

BASE = "http://localhost:8080"
BANNED = ["打死", "血", "杀", "咬死"]
# 本机调用永远直连 :8080（不走 egress 代理）；服务器重启动时则继承
# 本进程的环境变量（含 HTTPS_PROXY），Qwen 才能继续走隧道代理。
# 所以调用本脚本时不要 unset 代理环境变量。
_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))
LOG = open("slice-3-verify.log", "w", encoding="utf-8")
FAILED = []


def log(msg):
    print(msg, flush=True)
    LOG.write(msg + "\n")
    LOG.flush()


def check(ok, msg):
    log(f"{'PASS' if ok else 'FAIL'} {msg}")
    if not ok:
        FAILED.append(msg)


def req(method, path, token="__DEV__", body=None):
    url = BASE + path
    data = json.dumps(body).encode() if body is not None else None
    r = urllib.request.Request(url, data=data, method=method)
    if token == "__DEV__":
        r.add_header("Authorization", "Bearer " + TOKEN)
    elif token:
        r.add_header("Authorization", "Bearer " + token)
    if body is not None:
        r.add_header("Content-Type", "application/json")
    try:
        with _OPENER.open(r, timeout=60) as resp:
            raw = resp.read()
            ctype = resp.headers.get("Content-Type", "")
            if "application/json" in ctype:
                return resp.status, json.loads(raw.decode())
            return resp.status, raw
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw.decode())
        except Exception:
            return e.code, raw


def sentences(text):
    return [s for s in re.split(r"(?<=[。！？；])", text or "") if s.strip()]


def play_turn(session_id, choice_id, choice_text, expect_beat):
    status, data = req("POST", f"/api/sessions/{session_id}/turns",
                       body={"choice_id": choice_id, "choice_text": choice_text})
    if status != 200:
        check(False, f"turn {expect_beat} status {status} (want 200): {data}")
        return None
    check(data.get("beat_id") == expect_beat,
          f"turn is {expect_beat} (got {data.get('beat_id')})")
    n = len(sentences(data.get("text", "")))
    check(1 <= n <= 3, f"{expect_beat} sentences {n} (<=3)")
    check(not any(b in (data.get("text") or "") for b in BANNED),
          f"{expect_beat} banned terms 0")
    log(f"  {expect_beat} fallback={data.get('fallback')} "
        f"is_end={data.get('is_end')} text={data.get('text','')[:60]}...")
    return data


TOKEN = open("server/data/dev-token.txt", encoding="utf-8").read().strip()
assert TOKEN.startswith("wusong_"), "dev token file has unexpected format"
log(f"slice 3 verify {time.strftime('%Y-%m-%d %H:%M:%S %Z')} "
    f"token prefix {TOKEN[len('wusong_'):len('wusong_')+8]} (full value never logged)")
log("server pid before: " + subprocess.run(
    ["pgrep", "-f", "wusong-story-server"], capture_output=True,
    text=True).stdout.strip().replace("\n", ","))

# --- 1. auth rejection ---
status, _ = req("GET", "/api/health", token=None)
check(status == 200, f"health public 200 (got {status})")
status, _ = req("POST", "/api/sessions", token=None, body={"age_band": "3-4"})
check(status == 401, f"no token POST /api/sessions -> 401 (got {status})")
status, _ = req("POST", "/api/sessions", token="wusong_0000000000000000000000000000000000000000000000000000000000000000",
                body={"age_band": "3-4"})
check(status == 401, f"bogus token POST /api/sessions -> 401 (got {status})")
status, _ = req("GET", "/api/sessions/8e258477-2f09-4405-9928-8ae904d114d4", token=None)
check(status == 401, f"no token GET resume -> 401 (got {status})")
status, _ = req("GET", "/api/audio/B01.wav", token=None)
check(status == 401, f"no token GET audio -> 401 (got {status})")
status, _ = req("GET", "/api/audio/B01.wav",
                token="wusong_0000000000000000000000000000000000000000000000000000000000000000")
check(status == 401, f"bogus token GET audio -> 401 (got {status})")

# --- 2. pre-existing resume-test session ---
status, data = req("GET", "/api/sessions/8e258477-2f09-4405-9928-8ae904d114d4")
check(status == 200, f"existing resume session GET 200 (got {status})")
if status == 200:
    check(data.get("current_beat_id") == "B05", f"existing session at B05 (got {data.get('current_beat_id')})")
    check(data.get("row_version") == 4, f"existing session row_version 4 (got {data.get('row_version')})")
    check(data.get("turns") == 4, f"existing session 4 turns (got {data.get('turns')})")

# --- 3. fresh session, B01-B04 ---
status, data = req("POST", "/api/sessions", body={"age_band": "3-4"})
check(status == 200, f"fresh session create 200 (got {status})")
SID = data.get("session_id") if status == 200 else None
log(f"fresh session id: {SID}")
if SID:
    check(data.get("current_beat_id") == "B01", "fresh session starts B01")
    choice_id, choice_text = "start", ""
    for beat in ["B01", "B02", "B03", "B04"]:
        turn = play_turn(SID, choice_id, choice_text, beat)
        if turn is None:
            break
        if turn.get("choices"):
            choice_id = turn["choices"][0]["id"]
            choice_text = turn["choices"][0]["label"]

    # --- 4. restart server mid-story ---
    log("--- restarting server mid-story ---")
    subprocess.run(["pkill", "-f", "wusong-story-server"], check=False)
    for _ in range(20):
        time.sleep(0.5)
        if subprocess.run(["pgrep", "-f", "wusong-story-server"],
                          capture_output=True).returncode != 0:
            break
    log("server stopped, relaunching via ./start.sh")
    proc = subprocess.Popen(
        ["./start.sh"], cwd="server",
        stdout=open("slice-3-restart-server.log", "w"),
        stderr=subprocess.STDOUT, start_new_session=True)
    ok = False
    for _ in range(40):
        time.sleep(0.5)
        try:
            s, _ = req("GET", "/api/health", token=None)
            if s == 200:
                ok = True
                break
        except Exception:
            pass
    check(ok, "server healthy again after restart")
    # 护栏：重启后的服务器必须继续走隧道代理（qwen_proxy 含 3130），
    # 不能是 direct——direct 时 Qwen 调用会挂起（第一次验证轮即因此超时）。
    time.sleep(0.5)
    restart_log = open("slice-3-restart-server.log", encoding="utf-8",
                       errors="replace").read()
    check("3130" in restart_log and "qwen_proxy" in restart_log,
          "restarted server qwen_proxy is tunnel (:3130), not direct")
    log("server pid after: " + subprocess.run(
        ["pgrep", "-f", "wusong-story-server"], capture_output=True,
        text=True).stdout.strip().replace("\n", ","))

    # --- 5. resume same session, finish B05-B08 ---
    status, data = req("GET", f"/api/sessions/{SID}")
    check(status == 200, f"resume after restart GET 200 (got {status})")
    if status == 200:
        check(data.get("current_beat_id") == "B05",
              f"resume after restart at B05 (got {data.get('current_beat_id')})")
        check(data.get("row_version") == 4,
              f"resume after restart row_version 4 (got {data.get('row_version')})")
        check(data.get("turns") == 4,
              f"resume after restart 4 turns (got {data.get('turns')})")
        check(data.get("finished") is False, "resume after restart not finished")
    choice_id, choice_text = "continue", ""
    for beat in ["B05", "B06", "B07", "B08"]:
        turn = play_turn(SID, choice_id, choice_text, beat)
        if turn is None:
            break
        if beat == "B08":
            check(turn.get("is_end") is True, "B08 is_end=true")
        if turn.get("choices"):
            choice_id = turn["choices"][0]["id"]
            choice_text = turn["choices"][0]["label"]
    status, data = req("GET", f"/api/sessions/{SID}")
    if status == 200:
        check(data.get("finished") is True, "session finished after B08")
        check(data.get("row_version") == 8,
              f"row_version 8 after 8 turns (got {data.get('row_version')})")
        check(data.get("turns") == 8, f"8 turns recorded (got {data.get('turns')})")
    status, _ = req("POST", f"/api/sessions/{SID}/turns",
                    body={"choice_id": "again", "choice_text": "再讲一遍"})
    check(status == 409, f"9th turn after finish -> 409 (got {status})")

    # --- 6. audio with token ---
    status, raw = req("GET", "/api/audio/B01.wav")
    check(status == 200 and isinstance(raw, bytes) and raw[:4] == b"RIFF",
          f"audio B01 with token 200 WAV (status {status}, {len(raw) if isinstance(raw, bytes) else '?'} bytes)")

# --- 7. rotation probe: CLI requires parent password; do NOT supply one ---
log("--- rotation probe (no parent password supplied, none asked of user) ---")
for args in (["./target/release/wusong-story-server", "issue-token", "--label", "rotation-probe"],
             ["./target/release/wusong-story-server", "list-tokens"]):
    try:
        p = subprocess.run(args, cwd="server", capture_output=True, text=True,
                           stdin=subprocess.DEVNULL, timeout=15)
        out = (p.stdout + p.stderr).strip().replace("\n", " | ")[:300]
        log(f"CLI {' '.join(args[1:3])} exit={p.returncode} out={out!r}")
        check(p.returncode != 0 and p.stdout.count("wusong_") == 0,
              f"CLI {args[1]} refuses without parent password (no token printed)")
    except subprocess.TimeoutExpired:
        check(False, f"CLI {args[1]} hung waiting for password prompt")

# --- 8. secret grep: raw token must appear nowhere on disk except dev-token.txt ---
log("--- secret grep (booleans only, no values printed) ---")
token_b = TOKEN.encode()
hits = []
for root, dirs, files in os.walk("."):
    dirs[:] = [d for d in dirs
               if d not in (".git", "target", "build", "__pycache__", ".dart_tool")]
    for f in files:
        path = os.path.join(root, f)
        if path.endswith("dev-token.txt"):
            continue
        try:
            with open(path, "rb") as fh:
                if token_b in fh.read():
                    hits.append(path)
        except (OSError, UnicodeDecodeError):
            pass
check(not hits, f"raw dev token absent from all scanned files (hits: {hits})")
# DB file itself (binary, skipped above only if in walk — data/ is walked, check explicitly)
db = open("server/data/wusong.db", "rb").read()
check(token_b not in db, "raw dev token absent from wusong.db")
check(b"wusong_" not in db, "no wusong_ token fragment in wusong.db")
# tracked files must not contain the token or a Qwen key value
tracked = subprocess.run(["git", "ls-files"], capture_output=True, text=True,
                         cwd="..").stdout.split()
bad = [t for t in tracked if t.startswith("mvp/") and
       os.path.exists(os.path.join("..", t)) and
       token_b in open(os.path.join("..", t), "rb").read()]
check(not bad, f"raw dev token absent from git-tracked files (hits: {bad})")
key_hits = [t for t in tracked if t.startswith("mvp/") and
            os.path.exists(os.path.join("..", t)) and
            # a real key value after QWEN_API_KEY= (not a <placeholder>,
            # not an env expansion, not empty): docs use <你的 Qwen API key>
            re.search(rb'QWEN_API_KEY=\s*["\']?(?!<|\$)([A-Za-z0-9_\-]{8,})',
                      open(os.path.join("..", t), "rb").read())]
check(not key_hits, f"no real QWEN_API_KEY value in tracked files (hits: {key_hits})")
for secret_path in ("mvp/server/.env", "mvp/server/data/dev-token.txt",
                    "mvp/server/data/wusong.db"):
    r = subprocess.run(["git", "check-ignore", "-q", secret_path],
                       cwd="..", capture_output=True)
    check(r.returncode == 0, f"{secret_path} is gitignored/untracked")

log("")
if FAILED:
    log(f"RESULT: {len(FAILED)} FAILURES")
    for f in FAILED:
        log(f"  FAILED: {f}")
    sys.exit(1)
log("RESULT: ALL CHECKS PASSED")
