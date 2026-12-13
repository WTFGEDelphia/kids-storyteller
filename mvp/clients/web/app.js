/* 武松打虎 · 儿童 AI 讲故事 Web 客户端（MVP slice 1）
 *
 * 纯静态 HTML + JS，无构建步骤，无框架。
 * 服务端约定（见 README）：Rust server，端口 8080。
 * 客户端不含任何 API key；所有讲故事内容都来自服务端。
 */

// ============ 配置：改这一行即可换后端地址 ============
// 默认 "" = 同源（由 server 在 :8080 直接托管本目录时用）。
// 单独用 python http.server 起本目录时，改成 "http://localhost:8080"。
const API_BASE = "";

// ============ 设备令牌（slice 3） ============
// 受保护接口（sessions / turns / audio）都要求 Authorization: Bearer。
// 令牌由家长在页面“家长设置”里粘贴，存在 localStorage 的
// wusong_device_token 键；绝不写死进代码，绝不放进 URL 查询串
// （音频用 fetch + header 取 blob 再转 object URL 播放）。
const TOKEN_KEY = "wusong_device_token";
const SESSION_KEY = "wusong_session_id";

function getToken() {
  try { return localStorage.getItem(TOKEN_KEY) || ""; } catch (e) { return ""; }
}
function setToken(token) {
  try {
    if (token) localStorage.setItem(TOKEN_KEY, token);
    else localStorage.removeItem(TOKEN_KEY);
  } catch (e) { /* 无痕模式等 localStorage 不可用时忽略 */ }
}
function authHeaders(extra) {
  const headers = Object.assign({}, extra);
  const token = getToken();
  if (token) headers["Authorization"] = "Bearer " + token;
  return headers;
}

// ============ 常量 ============
const BEAT_TITLES = {
  B01: "出发",
  B02: "酒店喝酒",
  B03: "店家提醒",
  B04: "上山",
  B05: "老虎来了",
  B06: "打趴老虎",
  B07: "天亮下山",
  B08: "结尾点题",
};
const TOTAL_BEATS = 8;
const SAFETY_LINE = "遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。";
const SERVER_START_HINT = "cargo run（在 mvp/server/ 目录）";

// ============ 状态 ============
let sessionId = null;
let ageBand = "3-4";
let storyMode = "guided"; // "guided" 跟着故事走 | "free" 自由聊故事
let storyVoice = "xiao-ya"; // 讲述音色 id，来自 GET /api/voices（默认 Piper 小雅）
let storyVoiceLabel = "小雅"; // 所选音色显示名，播放提示跟随它（2026-12-13 审核修复）
const VOICE_KEY = "wusong_voice";
let currentBeatId = null;
let currentChoices = []; // [{id, label}]
let turnPending = false; // 轮次请求进行中：选项按钮置灰 + 提交锁，防重复提交
let serverReachable = false;

// ============ 自动播放（本 slice） ============
// 播完一节的录音后，等 3 秒（给孩子选/说话的机会），没人动就自动
// 提交默认选项（本年龄档的第 1 个）当作普通轮次，故事自己继续讲。
// B08 是结尾，不自动推进。点选、按住说话、关掉自动播都会取消倒计时。
const AUTOPLAY_DELAY_MS = 3000;
const AUTOPLAY_NO_AUDIO_DELAY_MS = 10000; // 没录音/播不出来时也别卡住
let autoplayOn = true;
let autoplayTimer = null;
let autoplayCountdown = null;
let autoplayRemaining = 0;
let audioEnded = false; // 本轮录音是否已播完（打开自动播时用）

// ============ DOM ============
const $ = (id) => document.getElementById(id);
const els = {
  serverError: $("server-error"),
  apiBaseHint: $("api-base-hint"),
  retryBtn: $("retry-btn"),
  screenStart: $("screen-start"),
  screenStory: $("screen-story"),
  screenEnd: $("screen-end"),
  startBtn: $("start-btn"),
  healthLine: $("health-line"),
  progressLabel: $("progress-label"),
  beatTitle: $("beat-title"),
  modeTag: $("mode-tag"),
  progressFill: $("progress-fill"),
  offlineTag: $("offline-tag"),
  storyText: $("story-text"),
  playBtn: $("play-btn"),
  audioPlayer: $("audio-player"),
  audioState: $("audio-state"),
  // 自动播放（本 slice）：播完 3 秒倒计时，自动提交默认选项
  autoplayBtn: $("autoplay-btn"),
  autoplayHint: $("autoplay-hint"),
  // 随时说话（本 slice 常驻，不再分“打电话模式”开关）：
  // 按住大按钮说话，松开就发；命中选项推进，没命中当聊天回一句。
  callPanel: $("call-panel"),
  callTalkBtn: $("call-talk-btn"),
  callStatus: $("call-status"),
  choices: $("choices"),
  turnHint: $("turn-hint"),
  endText: $("end-text"),
  againBtn: $("again-btn"),
  // 家长设置（slice 3）：设备令牌输入与续讲
  tokenPrompt: $("token-prompt"),
  tokenInput: $("token-input"),
  tokenSaveBtn: $("token-save-btn"),
  tokenClearBtn: $("token-clear-btn"),
  tokenStatus: $("token-status"),
  resumeBtn: $("resume-btn"),
  resumeHint: $("resume-hint"),
  // 音色选择（2026-12-12）
  voicePicker: $("voice-picker"),
  voiceOptions: $("voice-options"),
};

// ============ 工具 ============
function apiUrl(path) {
  return API_BASE + path;
}

async function apiFetch(path, options) {
  const opts = Object.assign({}, options);
  opts.headers = authHeaders(opts.headers);
  const res = await fetch(apiUrl(path), opts);
  if (res.status === 401) {
    const err = new Error("HTTP 401");
    err.status = 401;
    throw err;
  }
  if (!res.ok) throw new Error("HTTP " + res.status);
  return res.json();
}

// 带令牌取音频 blob（绝不把 token 放进 URL）。返回 object URL，调用方
// 在换节时用 revokeAudioUrl() 释放上一个。
let currentAudioObjectUrl = "";
async function fetchAudioObjectUrl(audioUrl) {
  const res = await fetch(apiUrl(audioUrl), { headers: authHeaders() });
  if (res.status === 401) {
    const err = new Error("HTTP 401");
    err.status = 401;
    throw err;
  }
  if (!res.ok) throw new Error("HTTP " + res.status);
  const blob = await res.blob();
  revokeAudioUrl();
  currentAudioObjectUrl = URL.createObjectURL(blob);
  return currentAudioObjectUrl;
}
function revokeAudioUrl() {
  if (currentAudioObjectUrl) {
    URL.revokeObjectURL(currentAudioObjectUrl);
    currentAudioObjectUrl = "";
  }
}

function showScreen(name) {
  els.screenStart.classList.toggle("hidden", name !== "start");
  els.screenStory.classList.toggle("hidden", name !== "story");
  els.screenEnd.classList.toggle("hidden", name !== "end");
}

function showServerError(show) {
  els.serverError.classList.toggle("hidden", !show);
  els.apiBaseHint.textContent = API_BASE ? "API 地址：" + API_BASE : "API 地址：本页同源 :8080";
}

function beatNumber(beatId) {
  const n = parseInt((beatId || "").replace("B", ""), 10);
  return Number.isFinite(n) ? n : 1;
}

// ============ 健康检查 ============
async function checkHealth() {
  try {
    const data = await apiFetch("/api/health");
    if (data && data.status === "ok") {
      serverReachable = true;
      els.healthLine.textContent = "✅ 服务器已连接（故事 " + (data.version || "") + "）";
      els.healthLine.classList.add("ok");
      els.healthLine.classList.remove("bad");
      showServerError(false);
      return true;
    }
    throw new Error("health not ok");
  } catch (e) {
    serverReachable = false;
    els.healthLine.textContent = "⚠️ 服务器未连接";
    els.healthLine.classList.add("bad");
    els.healthLine.classList.remove("ok");
    return false;
  }
}

// ============ 家长设置：设备令牌（slice 3） ============
function refreshTokenUi() {
  const has = !!getToken();
  els.tokenStatus.textContent = has
    ? "✅ 已保存设备令牌（存在本机浏览器，不会上传到别处）"
    : "未保存令牌：请家长粘贴服务器签发的设备令牌。";
  els.tokenPrompt.classList.toggle("hidden", has);
  els.resumeBtn.classList.toggle("hidden", !has || !storedSessionId());
  if (!has) els.resumeHint.textContent = "";
}
function storedSessionId() {
  try { return localStorage.getItem(SESSION_KEY) || ""; } catch (e) { return ""; }
}
function storeSessionId(id) {
  try {
    if (id) localStorage.setItem(SESSION_KEY, id);
    else localStorage.removeItem(SESSION_KEY);
  } catch (e) { /* ignore */ }
}

els.tokenSaveBtn.addEventListener("click", () => {
  const token = els.tokenInput.value.trim();
  if (!token) {
    els.tokenStatus.textContent = "请先粘贴令牌再点保存。";
    return;
  }
  if (!token.startsWith("wusong_")) {
    els.tokenStatus.textContent = "令牌格式不对，应以 wusong_ 开头，请检查后重新粘贴。";
    return;
  }
  setToken(token);
  els.tokenInput.value = "";
  refreshTokenUi();
  checkHealth();
  loadVoices();
});
els.tokenClearBtn.addEventListener("click", () => {
  setToken("");
  storeSessionId("");
  refreshTokenUi();
});
els.resumeBtn.addEventListener("click", resumeStory);

// ============ 会话与轮次 ============
async function startStory() {
  if (!getToken()) {
    refreshTokenUi();
    els.tokenInput.focus();
    return;
  }
  els.startBtn.disabled = true;
  showServerError(false);
  try {
    const data = await apiFetch("/api/sessions", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ age_band: ageBand, mode: storyMode, voice: storyVoice }),
    });
    sessionId = data.session_id;
    storeSessionId(sessionId);
    currentBeatId = data.current_beat_id || "B01";
    serverReachable = true;
    showScreen("story");
    // 会话创建接口只返回当前节拍 id，不含讲述文本：
    // 再发一轮 choice_id="start" 取第一节拍的讲述。
    // 若服务端将来在创建会话时直接返回 text，则直接用它。
    if (data.text) {
      renderTurn({
        session_id: sessionId,
        beat_id: currentBeatId,
        next_beat_id: data.next_beat_id || null,
        text: data.text,
        audio_url: data.audio_url || null,
        choices: data.choices || [],
        is_end: false,
        fallback: data.fallback || false,
      });
    } else {
      await postTurn("start", "");
    }
  } catch (e) {
    if (e && e.status === 401) {
      els.tokenStatus.textContent = "令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。";
      refreshTokenUi();
    } else {
      showServerError(true);
    }
    els.startBtn.disabled = false;
  }
}

// 续讲（slice 3）：GET /api/sessions/{id} 确认进度，再从 current_beat
// 继续讲。会话已讲完或找不到了，就清掉存的 session id、回到开始画面。
async function resumeStory() {
  const savedId = storedSessionId();
  if (!savedId || !getToken()) return;
  els.resumeBtn.disabled = true;
  els.resumeHint.textContent = "正在找回上次的故事……";
  try {
    const info = await apiFetch("/api/sessions/" + encodeURIComponent(savedId));
    if (info.finished) {
      storeSessionId("");
      els.resumeHint.textContent = "上次的故事已经讲完了，开始一个新故事吧。";
      refreshTokenUi();
      return;
    }
    sessionId = info.session_id;
    ageBand = info.age_band || ageBand;
    storyMode = info.mode === "free" ? "free" : "guided";
    if (info.voice) storyVoice = info.voice;
    currentBeatId = info.current_beat_id || "B01";
    els.resumeHint.textContent =
      "上次讲到第 " + beatNumber(currentBeatId) + " / " + TOTAL_BEATS + " 节，继续讲。";
    showScreen("story");
    await postTurn("continue", "");
  } catch (e) {
    if (e && e.status === 401) {
      els.tokenStatus.textContent = "令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。";
      refreshTokenUi();
    } else {
      storeSessionId("");
      els.resumeHint.textContent = "找不回上次的故事了，请开始一个新故事。";
      refreshTokenUi();
    }
  } finally {
    els.resumeBtn.disabled = false;
  }
}

async function postTurn(choiceId, choiceText, childText) {
  if (!sessionId) return;
  // 提交锁：倒计时自动提交与点选/语音几乎同时到达时，只发第一轮，
  // 第二轮直接丢弃，不会把故事多推一节。
  if (turnPending) return;
  turnPending = true;
  clearAutoplayTimer(); // 新一轮开始：上一轮的自动推进倒计时作废
  // 选项按钮留着但置灰：等模型回话的几秒里，孩子点按能看到按钮是
  // “等一下”的状态，而不是按钮突然消失、以为按键坏了；置灰的按钮
  // 点按无效，也就不会重复提交。
  els.choices.querySelectorAll("button").forEach((b) => { b.disabled = true; });
  els.turnHint.classList.remove("hidden");
  const body = { choice_id: choiceId, choice_text: choiceText };
  // Slice D2：自由说话（打电话模式）——child_text 让服务端在
  // 本节内回一句，不推进故事；不传时就是普通的选项轮次。
  if (childText) body.child_text = childText;
  try {
    const data = await apiFetch("/api/sessions/" + encodeURIComponent(sessionId) + "/turns", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    renderTurn(data);
  } catch (e) {
    els.turnHint.classList.add("hidden");
    if (e && e.status === 401) {
      els.tokenStatus.textContent = "令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。";
      refreshTokenUi();
      showScreen("start");
    } else {
      showServerError(true);
      showScreen("start");
    }
  } finally {
    turnPending = false;
    els.startBtn.disabled = false;
  }
}

function renderTurn(data) {
  // 先停掉上一节的录音，再换文字/音频（见 stopCurrentAudio）。
  stopCurrentAudio();
  els.turnHint.classList.add("hidden");
  currentBeatId = data.beat_id || currentBeatId;
  currentChoices = Array.isArray(data.choices) ? data.choices : [];

  // 离线讲述标记：服务端降级时返回 fallback:true
  els.offlineTag.classList.toggle("hidden", !data.fallback);

  if (data.is_end) {
    clearAutoplayTimer();
    renderEnd(data);
    return;
  }
  // 这轮的回话放完了（setupAudio 会自动播放），轮到孩子说/选：
  // 想说话就按住麦克风，不想说就等 3 秒，故事自己继续讲。
  showCallStatus(data.free_speech
    ? storyVoiceLabel + "说完啦，到你说，按住说话；不想说就等一会儿，故事自己会继续讲。"
    : "讲到下一节啦，到你说，按住说话；不想说就等一会儿，故事自己会继续讲。");
  setTalkEnabled(true);

  // 进度：第 X / 8 节 + 节拍标题 + 当前讲故事方式
  const n = beatNumber(currentBeatId);
  els.progressLabel.textContent = "第 " + n + " / " + TOTAL_BEATS + " 节";
  els.beatTitle.textContent = BEAT_TITLES[currentBeatId] || currentBeatId;
  els.modeTag.textContent = data.mode === "free" ? "自由聊故事" : "跟着故事走";
  els.progressFill.style.width = (n / TOTAL_BEATS * 100) + "%";

  // 讲述文本：按句分段显示（服务端每轮 2–3 句）
  els.storyText.innerHTML = "";
  String(data.text || "").split(/(?<=[。！？；])/).forEach((sentence) => {
    const s = sentence.trim();
    if (s) {
      const p = document.createElement("p");
      p.textContent = s;
      els.storyText.appendChild(p);
    }
  });

  // 音频：有 audio_url 则加载并尝试自动播放（浏览器可能拦截，拦截时留播放按钮）
  setupAudio(data.audio_url);

  // 选择按钮：服务端给什么就画什么（3–4 岁 2 个，5–6 岁 3 个）
  els.choices.innerHTML = "";
  currentChoices.forEach((choice, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn choice-btn";
    btn.textContent = (idx + 1) + ". " + choice.label;
    btn.dataset.choiceId = choice.id;
    btn.addEventListener("click", () => { unlockAudio(); postTurn(choice.id, choice.label); });
    els.choices.appendChild(btn);
  });
}

function renderEnd(data) {
  els.endText.innerHTML = "";
  String(data.text || "").split(/(?<=[。！？；])/).forEach((sentence) => {
    const s = sentence.trim();
    if (s) {
      const p = document.createElement("p");
      p.textContent = s;
      els.endText.appendChild(p);
    }
  });
  // 结尾安全句固定展示（与 SOURCE_BIBLE §5 必须保留的安全行为一致）。
  // 即使服务端文本里已有，也在黄色安全框里再突出一次。
  showScreen("end");
  storeSessionId(""); // 故事讲完，存的续讲会话失效
  refreshTokenUi();
  // 结尾也有音频的话同样尝试播放（带令牌取 blob，绝不把 token 放 URL）
  if (data.audio_url) {
    fetchAudioObjectUrl(data.audio_url).then((url) => {
      // 结尾复用同一个 audio 播放器（els.audioPlayer），不再 new 一个：
      // 两个播放器会互相盖着放，结尾文字和上一节的录音会重叠。
      const player = els.audioPlayer;
      player.src = url;
      player.load();
      player.play().catch(() => { /* 浏览器拦截自动播放时忽略，结尾无播放按钮 */ });
    }).catch(() => { /* 录音加载失败时只看文字 */ });
  }
}

// ============ 音频（slice 3：带 Bearer 取 blob 再播放） ============
// 换节前先停掉正在放的录音：新节文字是立刻换的，新录音要下载完才能播，
// 不停旧的，旧录音会盖在新文字上继续放。已暂停时 pause() 是空操作。
function stopCurrentAudio() {
  if (els.audioPlayer) els.audioPlayer.pause();
}

async function setupAudio(audioUrl) {
  const player = els.audioPlayer;
  audioEnded = false;
  if (!audioUrl) {
    revokeAudioUrl();
    player.removeAttribute("src");
    els.audioState.textContent = "本节没有录音，只看文字讲";
    els.playBtn.disabled = true;
    // 没录音也别卡住：给足读文字的时间，再自动继续。
    scheduleAutoplay(AUTOPLAY_NO_AUDIO_DELAY_MS);
    return;
  }
  els.playBtn.disabled = false;
  els.audioState.textContent = "正在准备录音……";
  try {
    player.src = await fetchAudioObjectUrl(audioUrl);
    player.load();
  } catch (e) {
    if (e && e.status === 401) {
      els.audioState.textContent = "令牌无效，请家长重新输入令牌";
      els.tokenStatus.textContent = "令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。";
      refreshTokenUi();
    } else {
      els.audioState.textContent = "录音加载失败，先看文字讲吧";
      scheduleAutoplay(AUTOPLAY_NO_AUDIO_DELAY_MS);
    }
    return;
  }
  // 尝试自动播放；浏览器拦截时 catch 住，留给孩子点“播放”按钮。
  // 拦截时也不卡住故事：10 秒后自动继续（页面会提示点播放）。
  const attempt = player.play();
  if (attempt && attempt.catch) {
    attempt.then(() => {
      els.audioState.textContent = "🔊 正在播放：" + storyVoiceLabel;
    }).catch(() => {
      // 被浏览器拦截：等孩子点播放，不静默翻节（2026-12-13 审核修复）。
      els.audioState.textContent = "点“播放”听" + storyVoiceLabel + "讲";
      els.playBtn.textContent = "🔊 播放";
    });
  }
}

els.playBtn.addEventListener("click", () => {
  const player = els.audioPlayer;
  if (!player.src) return;
  if (player.paused) {
    player.play().then(() => {
      els.audioState.textContent = "🔊 正在播放：" + storyVoiceLabel;
      els.playBtn.textContent = "⏸ 暂停";
    }).catch(() => {
      els.audioState.textContent = "播不出来，先看文字讲吧";
    });
  } else {
    player.pause();
    els.playBtn.textContent = "🔊 播放";
    els.audioState.textContent = "已暂停，点“播放”继续听";
  }
});

els.audioPlayer.addEventListener("ended", () => {
  els.playBtn.textContent = "🔊 再听一遍";
  els.audioState.textContent = "播完了，可以再听一遍";
  audioEnded = true;
  // 录音播完：给 3 秒选/说话，没人动就自动继续讲下一节。
  scheduleAutoplay(AUTOPLAY_DELAY_MS);
});
els.audioPlayer.addEventListener("pause", () => {
  if (els.playBtn.textContent !== "🔊 再听一遍") els.playBtn.textContent = "🔊 播放";
});
els.audioPlayer.addEventListener("error", () => {
  els.audioState.textContent = "录音加载失败，先看文字讲吧";
});

// ============ 自动播放 ============
// 播完录音后等一会儿，没人选、没人说话，就自动提交默认选项（本年龄
// 档的第 1 个）当作普通轮次——故事自己继续讲，不用点按钮。选项一直
// 可以点，说话随时可以插话，两者都会取消倒计时。B08 是结尾，不自动推进。
function clearAutoplayTimer() {
  if (autoplayTimer) { clearTimeout(autoplayTimer); autoplayTimer = null; }
  if (autoplayCountdown) { clearInterval(autoplayCountdown); autoplayCountdown = null; }
  els.autoplayHint.textContent = "";
}

function updateAutoplayHint() {
  if (!autoplayTimer || !currentChoices.length) {
    els.autoplayHint.textContent = "";
    return;
  }
  els.autoplayHint.textContent =
    autoplayRemaining + " 秒后继续讲：" + currentChoices[0].label + "（不想等就点下面的按钮，或按住说话）";
}

function scheduleAutoplay(delayMs) {
  clearAutoplayTimer();
  // 关了自动播、没选项、故事已到结尾，都不排队。
  if (!autoplayOn || !currentChoices.length || currentBeatId === "B08") return;
  autoplayRemaining = Math.max(1, Math.round(delayMs / 1000));
  autoplayCountdown = setInterval(() => {
    autoplayRemaining -= 1;
    if (autoplayRemaining <= 0) {
      clearInterval(autoplayCountdown);
      autoplayCountdown = null;
    } else {
      updateAutoplayHint();
    }
  }, 1000);
  autoplayTimer = setTimeout(() => {
    clearAutoplayTimer();
    if (!currentChoices.length || !sessionId) return;
    const def = currentChoices[0];
    postTurn(def.id, def.label);
  }, delayMs);
  updateAutoplayHint(); // 注意：timer 赋值后再刷新提示，hint 函数会检查 timer
}

function setAutoplayOn(on) {
  autoplayOn = !!on;
  els.autoplayBtn.textContent = autoplayOn ? "⏸ 自动继续：开" : "▶ 自动继续：关";
  if (!autoplayOn) {
    clearAutoplayTimer();
  } else if (audioEnded && currentChoices.length) {
    // 录音已经播完了才打开：直接排 3 秒倒计时。
    scheduleAutoplay(AUTOPLAY_DELAY_MS);
  }
}

els.autoplayBtn.addEventListener("click", () => setAutoplayOn(!autoplayOn));

function blobToBase64(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = String(reader.result || "");
      resolve(dataUrl.slice(dataUrl.indexOf(",") + 1));
    };
    reader.onerror = () => reject(new Error("read blob failed"));
    reader.readAsDataURL(blob);
  });
}

// ============ 随时说话（本 slice 常驻，不再分“打电话模式”开关） ============
// 按住大按钮说话，松开就发，故事里任何时候都能说。
// 语音命中某个选项 → 当作选了它，讲下一节；
// 没命中选项但听到了话 → 当作自由说话，服务端在本节内回一句，不推进故事；
// 没听清 / 听写为空 → 不调模型，只提示“没听清，再说一遍”，留在原地。
// 按钮一直可见，随时可以点；按住说话会先暂停正在放的录音，并取消自动
// 推进倒计时。录音只在本次请求里传输，转录后即删，不存本地、不留服务端。
let callRecorder = null;
let callChunks = [];
let callStream = null;
let callRecording = false;
let callStopTimer = null;
let callDiscard = false;
let callPausedAudio = false; // 按住说话时是否暂停了正在放的录音

function showCallStatus(text) {
  els.callStatus.textContent = text;
}

// 插话没听清/录音失败时，把刚才暂停的录音续上，故事别卡住。
function resumePausedAudio() {
  if (!callPausedAudio) return;
  callPausedAudio = false;
  if (els.audioPlayer && els.audioPlayer.src && els.audioPlayer.paused) {
    const attempt = els.audioPlayer.play();
    if (attempt && attempt.catch) attempt.catch(() => { /* 播不出来就等孩子点播放 */ });
  }
}

function setTalkEnabled(enabled) {
  els.callTalkBtn.disabled = !enabled;
  if (!enabled) els.callTalkBtn.classList.remove("talking");
}

function setTalkButtonRecording(recording) {
  els.callTalkBtn.classList.toggle("talking", recording);
  els.callTalkBtn.textContent = recording ? "🎤 正在听……松开说话" : "🎤 按住说话";
}

function stopCallRecording() {
  if (callStopTimer) { clearTimeout(callStopTimer); callStopTimer = null; }
  if (callRecorder && callRecorder.state !== "inactive") {
    try { callRecorder.stop(); } catch (e) { /* already stopped */ }
  }
}

function audioFormatOf(blob) {
  const mime = blob.type || "audio/webm";
  return mime.includes("mp4") || mime.includes("m4a") ? "m4a"
    : mime.includes("ogg") ? "ogg"
    : mime.includes("mp3") ? "mp3" : "webm";
}

async function sendCallVoice(blob) {
  if (!sessionId || !currentBeatId) {
    showCallStatus("请先开始讲故事，再打电话。");
    return;
  }
  setTalkEnabled(false);
  showCallStatus("正在听写，请稍等……");
  try {
    const audioBase64 = await blobToBase64(blob);
    const data = await apiFetch("/api/stt", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        session_id: sessionId,
        beat_id: currentBeatId,
        audio_base64: audioBase64,
        format: audioFormatOf(blob),
      }),
    });
    const transcript = (data.transcript || "").trim();
    if (data.matched_choice_id && !data.fallback) {
      // 命中选项：当作选了它，讲下一节（和点按钮一样推进故事）。
      const choice = currentChoices.find((c) => c.id === data.matched_choice_id);
      showCallStatus("你说的是：“" + transcript + "”，正在讲下一节……");
      await postTurn(data.matched_choice_id, choice ? choice.label : transcript);
      // 若本轮已被提交锁丢弃（上一轮还在等回话），把说话按钮恢复可用，
      // 否则麦克风按钮会一直灰着，看起来像坏了。
      setTalkEnabled(true);
    } else if (transcript) {
      // 没命中选项：自由说话——服务端在本节内回一句，不推进故事。
      showCallStatus("你说的是：“" + transcript + "”，" + storyVoiceLabel + "想一想……");
      await postTurn(null, null, transcript);
      setTalkEnabled(true);
    } else {
      // 没听清：不调模型，不推进，只提示再说一遍；录音续上。
      showCallStatus("没听清，再说一遍。");
      resumePausedAudio();
      setTalkEnabled(true);
    }
  } catch (e) {
    if (e && e.status === 401) {
      els.tokenStatus.textContent = "令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。";
      refreshTokenUi();
      showCallStatus("令牌无效，请家长重新输入令牌。");
    } else {
      showCallStatus("语音服务暂时不可用，请点下面的按钮选一个吧。");
    }
    resumePausedAudio();
    setTalkEnabled(true);
  }
}

async function startCallRecording() {
  if (!navigator.mediaDevices || !window.MediaRecorder) {
    showCallStatus("此浏览器不支持语音，请点下面的按钮选一个吧。");
    return;
  }
  if (callRecording) return;
  // 插话先停下正在放的录音，也取消本轮的自动推进倒计时。
  clearAutoplayTimer();
  if (els.audioPlayer && !els.audioPlayer.paused) {
    els.audioPlayer.pause();
    callPausedAudio = true;
  }
  let stream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  } catch (e) {
    showCallStatus("打不开麦克风（可能没给权限），请点下面的按钮选一个吧。");
    return;
  }
  callStream = stream;
  callChunks = [];
  let recorder;
  try {
    const mimeType = MediaRecorder.isTypeSupported("audio/webm;codecs=opus")
      ? "audio/webm;codecs=opus" : "";
    recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
  } catch (e) {
    stream.getTracks().forEach((t) => t.stop());
    showCallStatus("录音启动失败，请点下面的按钮选一个吧。");
    return;
  }
  callRecorder = recorder;
  recorder.ondataavailable = (event) => {
    if (event.data && event.data.size) callChunks.push(event.data);
  };
  recorder.onstop = () => {
    callRecording = false;
    callRecorder = null;
    setTalkButtonRecording(false);
    stream.getTracks().forEach((t) => t.stop());
    if (callDiscard) {
      callDiscard = false;
      callChunks = [];
      return;
    }
    const blob = new Blob(callChunks, { type: recorder.mimeType || "audio/webm" });
    callChunks = [];
    if (blob.size) sendCallVoice(blob);
    else {
      showCallStatus("没录到声音，再按住说一遍。");
      resumePausedAudio();
      setTalkEnabled(true);
    }
  };
  recorder.onerror = () => {
    callRecording = false;
    callRecorder = null;
    setTalkButtonRecording(false);
    stream.getTracks().forEach((t) => t.stop());
    showCallStatus("语音没听清，再说一遍。");
    resumePausedAudio();
    setTalkEnabled(true);
  };
  try {
    recorder.start();
  } catch (e) {
    stream.getTracks().forEach((t) => t.stop());
    showCallStatus("录音启动失败，请点下面的按钮选一个吧。");
    return;
  }
  callRecording = true;
  setTalkButtonRecording(true);
  showCallStatus("正在听……松开就发过去。（最多 10 秒）");
  callStopTimer = setTimeout(stopCallRecording, 10000);
}

els.callTalkBtn.addEventListener("pointerdown", (event) => {
  event.preventDefault();
  if (callRecording) return;
  startCallRecording();
});
els.callTalkBtn.addEventListener("pointerup", (event) => {
  event.preventDefault();
  stopCallRecording();
});
els.callTalkBtn.addEventListener("pointerleave", () => stopCallRecording());
els.callTalkBtn.addEventListener("pointercancel", () => stopCallRecording());

// ============ 年龄选择 / 讲故事方式选择 / 开始 / 再讲一遍 ============
document.querySelectorAll(".age-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".age-btn").forEach((b) => {
      b.classList.remove("selected");
      b.setAttribute("aria-pressed", "false");
    });
    btn.classList.add("selected");
    btn.setAttribute("aria-pressed", "true");
    ageBand = btn.dataset.age;
  });
});

// 自由聊故事入口：选哪种方式，就按哪种方式建会话。自由聊时选项区只
// 有“继续讲”，按住说话是主要玩法，自动播提交“继续讲”也能接着讲。
document.querySelectorAll(".mode-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".mode-btn").forEach((b) => {
      b.classList.remove("selected");
      b.setAttribute("aria-pressed", "false");
    });
    btn.classList.add("selected");
    btn.setAttribute("aria-pressed", "true");
    storyMode = btn.dataset.mode;
  });
});

els.startBtn.addEventListener("click", () => { unlockAudio(); startStory(); });
els.retryBtn.addEventListener("click", async () => {
  const ok = await checkHealth();
  if (ok) showServerError(false);
});
els.againBtn.addEventListener("click", () => {
  clearAutoplayTimer();
  if (callRecording) {
    callDiscard = true;
    stopCallRecording();
  }
  els.audioPlayer.pause(); // 回到开始画面：结尾录音（同一个播放器）也停掉
  sessionId = null;
  storeSessionId("");
  currentBeatId = null;
  currentChoices = [];
  revokeAudioUrl();
  showScreen("start");
  refreshTokenUi();
  checkHealth();
});

// ============ 音色选择（2026-12-12） ============
// 服务器配了克隆音色（TTS_VOICES_FILE）时开始画面多一组音色按钮；
// 只有 Piper 小雅一种、没令牌或拉取失败时整组隐藏，行为与以前一致。
// 音频解锁（2026-12-13 审核修复）：浏览器只允许在用户手势内首次
// play()。点“开始/试听/选项”的瞬间先在同一个播放器上播一小段静音，
// 之后异步拿到讲述录音再 play() 就不会被拦截。
const SILENT_WAV = "data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEARKwAAIhYAQACABAAZGF0YQAAAAA=";
let audioUnlocked = false;
function unlockAudio() {
  if (audioUnlocked) return;
  const player = els.audioPlayer;
  try {
    player.src = SILENT_WAV;
    const attempt = player.play();
    if (attempt && attempt.then) {
      attempt.then(() => { audioUnlocked = true; player.pause(); }).catch(() => {});
    }
  } catch (e) { /* 解锁失败时退回手动点播放 */ }
}

// 试听所选音色：服务端合成一句固定样本（带缓存），点按本身也解锁音频。
async function previewVoice(voice, btn) {
  unlockAudio();
  btn.disabled = true;
  btn.textContent = "合成中……";
  try {
    const data = await apiFetch("/api/voices/" + encodeURIComponent(voice.id) + "/preview");
    const url = await fetchAudioObjectUrl(data.audio_url);
    const player = els.audioPlayer;
    player.src = url;
    player.load();
    await player.play();
    audioUnlocked = true;
  } catch (e) {
    btn.textContent = "试听失败";
    setTimeout(() => { btn.textContent = "▶ 试听"; }, 2000);
    return;
  } finally {
    btn.disabled = false;
    if (btn.textContent === "合成中……") btn.textContent = "▶ 试听";
  }
}

async function loadVoices() {
  if (!getToken()) {
    els.voicePicker.classList.add("hidden");
    return;
  }
  try {
    const data = await apiFetch("/api/voices");
    const voices = (data && data.voices) || [];
    if (voices.length <= 1) {
      els.voicePicker.classList.add("hidden");
      return;
    }
    let saved = "";
    try { saved = localStorage.getItem(VOICE_KEY) || ""; } catch (e) { /* ignore */ }
    if (voices.some((v) => v.id === saved)) storyVoice = saved;
    else if (!voices.some((v) => v.id === storyVoice)) storyVoice = data.default || voices[0].id;
    els.voiceOptions.innerHTML = "";
    const current = voices.find((v) => v.id === storyVoice);
    if (current) storyVoiceLabel = current.label;
    voices.forEach((v) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "voice-btn" + (v.id === storyVoice ? " selected" : "");
      btn.dataset.voice = v.id;
      btn.setAttribute("aria-pressed", v.id === storyVoice ? "true" : "false");
      btn.textContent = "🎙 " + v.label;
      btn.addEventListener("click", () => {
        storyVoice = v.id;
        storyVoiceLabel = v.label;
        try { localStorage.setItem(VOICE_KEY, v.id); } catch (e) { /* ignore */ }
        els.voiceOptions.querySelectorAll(".voice-btn").forEach((b) => {
          const on = b.dataset.voice === storyVoice;
          b.classList.toggle("selected", on);
          b.setAttribute("aria-pressed", on ? "true" : "false");
        });
      });
      const row = document.createElement("span");
      row.className = "voice-row";
      row.appendChild(btn);
      const previewBtn = document.createElement("button");
      previewBtn.type = "button";
      previewBtn.className = "voice-preview-btn";
      previewBtn.textContent = "▶ 试听";
      previewBtn.setAttribute("aria-label", "试听" + v.label);
      previewBtn.addEventListener("click", () => previewVoice(v, previewBtn));
      row.appendChild(previewBtn);
      els.voiceOptions.appendChild(row);
    });
    els.voicePicker.classList.remove("hidden");
  } catch (e) {
    els.voicePicker.classList.add("hidden");
  }
}

// ============ 启动 ============
refreshTokenUi();
checkHealth();
loadVoices();
