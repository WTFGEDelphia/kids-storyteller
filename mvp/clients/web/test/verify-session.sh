#!/usr/bin/env bash
# 武松打虎 Web 客户端 API 链路验证（对 stub 或真实 server 都适用）
# 用法：先起 API（stub: python3 test/stub-server.py；或真实 server: cargo run）
#   API_BASE=http://localhost:8080 bash test/verify-session.sh
set -u
BASE="${API_BASE:-http://localhost:8080}"
fail=0

step() { echo "== $1"; }
check() { # check <描述> <命令...>
  local desc="$1"; shift
  if "$@" >/dev/null 2>&1; then echo "  PASS: $desc"; else echo "  FAIL: $desc"; fail=1; fi
}

step "1. health"
curl -s "$BASE/api/health" | tee /tmp/wusong-health.json; echo
grep -q '"status": "ok"' /tmp/wusong-health.json && echo "  PASS: status ok" || { echo "  FAIL: status ok"; fail=1; }

step "2. 建会话 (3-4 岁)"
SID=$(curl -s -X POST "$BASE/api/sessions" -H 'Content-Type: application/json' \
  -d '{"age_band":"3-4"}' | tee /tmp/wusong-session.json | python3 -c 'import sys,json;print(json.load(sys.stdin)["session_id"])')
echo "  session_id=$SID"
grep -q '"current_beat_id": "B01"' /tmp/wusong-session.json && echo "  PASS: current_beat_id B01" || { echo "  FAIL: current_beat_id B01"; fail=1; }

turn() { # turn <choice_id> <outfile>
  curl -s -X POST "$BASE/api/sessions/$SID/turns" -H 'Content-Type: application/json' \
    -d "{\"choice_id\":\"$1\",\"choice_text\":\"\"}" | tee "$2"; echo
}

step "3. 取 B01（start 轮）"
turn start /tmp/wusong-b01.json
grep -q '"beat_id": "B01"' /tmp/wusong-b01.json && echo "  PASS: beat B01" || { echo "  FAIL: beat B01"; fail=1; }
python3 -c 'import json;d=json.load(open("/tmp/wusong-b01.json"));assert len(d["choices"])==2, d["choices"];print("  PASS: 3-4岁 B01 有 2 个选项:", [c["label"] for c in d["choices"]])' || fail=1

step "4. 选“水壶” -> B02（含饮酒解释句）"
turn c-water /tmp/wusong-b02.json
grep -q '"beat_id": "B02"' /tmp/wusong-b02.json && echo "  PASS: beat B02" || { echo "  FAIL: beat B02"; fail=1; }
grep -q '小朋友不能喝酒' /tmp/wusong-b02.json && echo "  PASS: B02 含饮酒解释句" || { echo "  FAIL: B02 饮酒解释句"; fail=1; }

step "5. 选“三碗就走不动了” -> B03"
turn c-meaning /tmp/wusong-b03.json
grep -q '"beat_id": "B03"' /tmp/wusong-b03.json && echo "  PASS: beat B03" || { echo "  FAIL: beat B03"; fail=1; }
python3 -c 'import json;d=json.load(open("/tmp/wusong-b03.json"));assert len(d["choices"])==2, d["choices"];print("  PASS: 3-4岁 B03 有 2 个选项")' || fail=1

step "6. 音频 B01.wav"
HTTP=$(curl -s -o /tmp/wusong-b01.wav -w '%{http_code} %{content_type}' "$BASE/api/audio/B01.wav")
echo "  $HTTP"
case "$HTTP" in "200 audio/wav"*) echo "  PASS: 音频 200 audio/wav";; *) echo "  FAIL: 音频 $HTTP"; fail=1;; esac
file /tmp/wusong-b01.wav | grep -qi 'wave audio' && echo "  PASS: 有效 WAV" || echo "  NOTE: file 未识别为 WAV（stub 生成的仍可播放，见上一步）"

step "7. 走完 B04–B08（5-6 岁档另起会话，验证 3 选项与 is_end）"
SID2=$(curl -s -X POST "$BASE/api/sessions" -H 'Content-Type: application/json' \
  -d '{"age_band":"5-6"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["session_id"])')
echo "  session_id=$SID2"
SID="$SID2"
turn start /tmp/wusong-56-b01.json
python3 -c 'import json;d=json.load(open("/tmp/wusong-56-b01.json"));assert len(d["choices"])==3, d["choices"];print("  PASS: 5-6岁 B01 有 3 个选项")' || fail=1
for c in c-water c-meaning c-wait c-wind c-hide c-down c-tell; do
  turn "$c" /tmp/wusong-walk.json >/dev/null
done
grep -q '"beat_id": "B08"' /tmp/wusong-walk.json && echo "  PASS: 走到 B08" || { echo "  FAIL: 走到 B08"; fail=1; }
grep -q '"is_end": true' /tmp/wusong-walk.json && echo "  PASS: B08 is_end=true" || { echo "  FAIL: is_end"; fail=1; }
grep -q '遇到危险要大声喊大人' /tmp/wusong-walk.json && echo "  PASS: 结尾含安全句" || { echo "  FAIL: 结尾安全句"; fail=1; }

echo
if [ "$fail" -eq 0 ]; then echo "ALL CHECKS PASSED"; else echo "SOME CHECKS FAILED"; fi
exit $fail
