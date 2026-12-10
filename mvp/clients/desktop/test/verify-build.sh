#!/bin/bash
# 桌面客户端构建产物检查（不依赖浏览器、不依赖服务端）。
# 用法：cd mvp/clients/desktop && npm run build && ./test/verify-build.sh
set -euo pipefail
cd "$(dirname "$0")/.."

fail=0
check() {
  if eval "$2"; then
    echo "PASS: $1"
  else
    echo "FAIL: $1"
    fail=1
  fi
}

check "build/index.html exists" "[ -f build/index.html ]"
check "build output is a single-page app (index.html present)" "[ -f build/index.html ]"
check "index.html title is 武松打虎" "grep -q '武松打虎' build/index.html"
check "index.html loads the JS bundle" "grep -q '_app/immutable' build/index.html"
check "bundle contains the three screens (age select)" "grep -rq '3–4 岁' build/_app/immutable/"
check "bundle contains resume (继续上次的故事)" "grep -rq '继续上次的故事' build/_app/immutable/"
check "bundle contains server-url setting (服务器地址)" "grep -rq '服务器地址' build/_app/immutable/"
check "bundle contains default server URL http://localhost:8080" "grep -rq 'http://localhost:8080' build/_app/immutable/"
check "bundle calls /api/health" "grep -rq '/api/health' build/_app/immutable/"
check "bundle calls /api/sessions" "grep -rq '/api/sessions' build/_app/immutable/"
check "bundle calls /turns" "grep -rq '/turns' build/_app/immutable/"
check "bundle handles audio_url from server" "grep -rq 'audio_url' build/_app/immutable/"
check "bundle calls /api/stt (hold-to-talk)" "grep -rq '/api/stt' build/_app/immutable/"
check "bundle sends child_text (free speech)" "grep -rq 'child_text' build/_app/immutable/"
check "bundle has hold-to-talk button (按住说话)" "grep -rq '按住说话' build/_app/immutable/"
check "bundle has auto-play toggle (自动继续)" "grep -rq '自动继续' build/_app/immutable/"
check "bundle has auto-play countdown (秒后继续讲)" "grep -rq '秒后继续讲' build/_app/immutable/"
check "bundle uses Bearer auth" "grep -rq 'Bearer ' build/_app/immutable/"
check "no raw device token in bundle (wusong_ + 64 hex)" "! grep -rEq 'wusong_[0-9a-f]{64}' build/"
check "no QWEN_API_KEY assignment in bundle" "! grep -rq 'QWEN_API_KEY=' build/"
check "Tauri config exists" "[ -f src-tauri/tauri.conf.json ]"
check "Tauri config frontendDist points at ../build" "grep -q '\"frontendDist\": *\"../build\"' src-tauri/tauri.conf.json"
check "Tauri icons exist" "[ -f src-tauri/icons/icon.ico ] && [ -f src-tauri/icons/icon.png ]"

if [ "$fail" -ne 0 ]; then
  echo "verify-build.sh: FAILURES PRESENT"
  exit 1
fi
echo "verify-build.sh: ALL PASS"
