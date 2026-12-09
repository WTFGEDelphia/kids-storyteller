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
let currentBeatId = null;
let currentChoices = []; // [{id, label}]
let serverReachable = false;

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
  progressFill: $("progress-fill"),
  offlineTag: $("offline-tag"),
  storyText: $("story-text"),
  playBtn: $("play-btn"),
  audioPlayer: $("audio-player"),
  audioState: $("audio-state"),
  voiceBtn: $("voice-btn"),
  voiceResult: $("voice-result"),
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
      body: JSON.stringify({ age_band: ageBand }),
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

async function postTurn(choiceId, choiceText) {
  if (!sessionId) return;
  els.choices.innerHTML = "";
  els.turnHint.classList.remove("hidden");
  els.voiceResult.classList.add("hidden");
  setVoiceButtonDefault();
  try {
    const data = await apiFetch("/api/sessions/" + encodeURIComponent(sessionId) + "/turns", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ choice_id: choiceId, choice_text: choiceText }),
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
    els.startBtn.disabled = false;
  }
}

function renderTurn(data) {
  els.turnHint.classList.add("hidden");
  currentBeatId = data.beat_id || currentBeatId;
  currentChoices = Array.isArray(data.choices) ? data.choices : [];

  // 离线讲述标记：服务端降级时返回 fallback:true
  els.offlineTag.classList.toggle("hidden", !data.fallback);

  if (data.is_end) {
    renderEnd(data);
    return;
  }

  // 进度：第 X / 8 节 + 节拍标题
  const n = beatNumber(currentBeatId);
  els.progressLabel.textContent = "第 " + n + " / " + TOTAL_BEATS + " 节";
  els.beatTitle.textContent = BEAT_TITLES[currentBeatId] || currentBeatId;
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
    btn.addEventListener("click", () => postTurn(choice.id, choice.label));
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
      const audio = new Audio(url);
      audio.play().catch(() => { /* 浏览器拦截自动播放时忽略，结尾无播放按钮 */ });
    }).catch(() => { /* 录音加载失败时只看文字 */ });
  }
}

// ============ 音频（slice 3：带 Bearer 取 blob 再播放） ============
async function setupAudio(audioUrl) {
  const player = els.audioPlayer;
  if (!audioUrl) {
    revokeAudioUrl();
    player.removeAttribute("src");
    els.audioState.textContent = "本节没有录音，只看文字讲";
    els.playBtn.disabled = true;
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
    }
    return;
  }
  // 尝试自动播放；浏览器拦截时 catch 住，留给孩子点“播放”按钮。
  const attempt = player.play();
  if (attempt && attempt.catch) {
    attempt.then(() => {
      els.audioState.textContent = "🔊 正在播放小雅姐姐的声音";
    }).catch(() => {
      els.audioState.textContent = "点“播放”听小雅姐姐讲";
    });
  }
}

els.playBtn.addEventListener("click", () => {
  const player = els.audioPlayer;
  if (!player.src) return;
  if (player.paused) {
    player.play().then(() => {
      els.audioState.textContent = "🔊 正在播放小雅姐姐的声音";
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
});
els.audioPlayer.addEventListener("pause", () => {
  if (els.playBtn.textContent !== "🔊 再听一遍") els.playBtn.textContent = "🔊 播放";
});
els.audioPlayer.addEventListener("error", () => {
  els.audioState.textContent = "录音加载失败，先看文字讲吧";
});

// ============ 语音（辅助）：占位实现，不做完整 STT ============
// 锁定决策：语音是辅助，主交互永远是按钮。语音只做一次识别，
// 命中某个选项时高亮该选项、由孩子自己点按钮确认；
// 听不清 / 没命中 / 置信度低时，直接提示点按钮，绝不猜、绝不自动推进。
const SpeechRecognition = window.SpeechRecognition || window.webkitSpeechRecognition;
let recognition = null;
let voiceListening = false;

function setVoiceButtonDefault() {
  if (!SpeechRecognition) {
    els.voiceBtn.textContent = "🎤 此浏览器不支持语音";
    els.voiceBtn.disabled = true;
    return;
  }
  els.voiceBtn.disabled = false;
  els.voiceBtn.textContent = voiceListening ? "🎤 正在听……点一下停止" : "🎤 语音（辅助）";
}

function showVoiceMessage(text) {
  els.voiceResult.textContent = text;
  els.voiceResult.classList.remove("hidden");
}

function matchChoice(transcript) {
  const t = transcript.replace(/\s+/g, "");
  if (!t) return null;
  return currentChoices.find((c) => {
    const label = String(c.label).replace(/\s+/g, "");
    return label && (label.includes(t) || t.includes(label));
  }) || null;
}

els.voiceBtn.addEventListener("click", () => {
  if (!SpeechRecognition) return;
  if (voiceListening && recognition) {
    recognition.stop();
    return;
  }
  recognition = new SpeechRecognition();
  recognition.lang = "zh-CN";
  recognition.interimResults = false;
  recognition.maxAlternatives = 1;
  voiceListening = true;
  setVoiceButtonDefault();
  showVoiceMessage("正在听，请说出你的选择……");

  recognition.onresult = (event) => {
    const result = event.results[0][0];
    const transcript = result.transcript || "";
    const confidence = result.confidence;
    voiceListening = false;
    setVoiceButtonDefault();
    // 置信度低（<0.5）或无文本：不猜，直接回按钮。
    if (!transcript.trim() || (typeof confidence === "number" && confidence < 0.5)) {
      showVoiceMessage("没听清，请点下面的按钮选一个吧。");
      return;
    }
    const matched = matchChoice(transcript);
    if (matched) {
      showVoiceMessage("你说的是：“" + transcript + "”→ 点下面高亮的按钮确认。");
      document.querySelectorAll(".choice-btn").forEach((btn) => {
        btn.classList.toggle("matched", btn.dataset.choiceId === matched.id);
      });
    } else {
      showVoiceMessage("你说的是：“" + transcript + "”，没找到对应的选项，请点下面的按钮选一个吧。");
    }
  };
  recognition.onerror = () => {
    voiceListening = false;
    setVoiceButtonDefault();
    showVoiceMessage("语音没听清，请点下面的按钮选一个吧。");
  };
  recognition.onend = () => {
    if (voiceListening) {
      voiceListening = false;
      setVoiceButtonDefault();
    }
  };
  try {
    recognition.start();
  } catch (e) {
    voiceListening = false;
    setVoiceButtonDefault();
    showVoiceMessage("语音启动失败，请点下面的按钮选一个吧。");
  }
});

// ============ 年龄选择 / 开始 / 再讲一遍 ============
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

els.startBtn.addEventListener("click", startStory);
els.retryBtn.addEventListener("click", async () => {
  const ok = await checkHealth();
  if (ok) showServerError(false);
});
els.againBtn.addEventListener("click", () => {
  sessionId = null;
  storeSessionId("");
  currentBeatId = null;
  currentChoices = [];
  revokeAudioUrl();
  showScreen("start");
  refreshTokenUi();
  checkHealth();
});

// ============ 启动 ============
refreshTokenUi();
setVoiceButtonDefault();
checkHealth();
