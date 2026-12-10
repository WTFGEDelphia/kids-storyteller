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
  voiceNote: $("voice-note"),
  // 打电话模式（slice D2）
  callToggleBtn: $("call-toggle-btn"),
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

async function postTurn(choiceId, choiceText, childText) {
  if (!sessionId) return;
  els.choices.innerHTML = "";
  els.turnHint.classList.remove("hidden");
  els.voiceResult.classList.add("hidden");
  setVoiceButtonDefault();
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
    setCallMode(false);
    renderEnd(data);
    return;
  }
  // 打电话模式：这轮的回话放完了（setupAudio 会自动播放），轮到孩子说。
  if (callMode) {
    showCallStatus(data.free_speech
      ? "小雅姐姐说完啦，到你说，按住说话。"
      : "讲到下一节啦，到你说，按住说话。");
    setTalkEnabled(true);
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

// ============ 语音（辅助）：服务端 STT（slice C） ============
// 锁定决策：语音是辅助，主交互永远是按钮。点 🎤 录一段（最长 5 秒），
// 音频经 POST /api/stt 发给 Rust server，由 faster-whisper sidecar 转录
// 并做拼音容错匹配：命中某个选项时高亮该选项、由孩子自己点按钮确认；
// 听不清 / 没命中 / 服务不可用时，直接提示点按钮，绝不猜、绝不自动推进。
// 录音只在本次请求里传输，转录后即删，不存本地、不留服务端。
// 需要浏览器支持 MediaRecorder + getUserMedia（localhost 安全上下文可用）。
let mediaRecorder = null;
let voiceChunks = [];
let voiceStream = null;
let voiceListening = false;
let voiceStopTimer = null;

function setVoiceButtonDefault() {
  if (!navigator.mediaDevices || !window.MediaRecorder) {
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

function stopVoiceRecording() {
  if (voiceStopTimer) { clearTimeout(voiceStopTimer); voiceStopTimer = null; }
  if (mediaRecorder && mediaRecorder.state !== "inactive") {
    try { mediaRecorder.stop(); } catch (e) { /* already stopped */ }
  }
}

async function sendVoiceToStt(blob) {
  if (!sessionId || !currentBeatId) {
    showVoiceMessage("请先开始讲故事，再用语音选。");
    return;
  }
  showVoiceMessage("正在听写，请稍等……");
  try {
    const audioBase64 = await blobToBase64(blob);
    const mime = blob.type || "audio/webm";
    const format = mime.includes("mp4") || mime.includes("m4a") ? "m4a"
      : mime.includes("ogg") ? "ogg"
      : mime.includes("mp3") ? "mp3" : "webm";
    const data = await apiFetch("/api/stt", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        session_id: sessionId,
        beat_id: currentBeatId,
        audio_base64: audioBase64,
        format: format,
      }),
    });
    const transcript = (data.transcript || "").trim();
    if (data.matched_choice_id && !data.fallback) {
      showVoiceMessage("你说的是：“" + transcript + "”→ 点下面高亮的按钮确认。");
      document.querySelectorAll(".choice-btn").forEach((btn) => {
        btn.classList.toggle("matched", btn.dataset.choiceId === data.matched_choice_id);
      });
    } else if (transcript) {
      showVoiceMessage("你说的是：“" + transcript + "”，没找到对应的选项，请点下面的按钮选一个吧。");
    } else {
      showVoiceMessage("没听清，请点下面的按钮选一个吧。");
    }
  } catch (e) {
    if (e && e.status === 401) {
      els.tokenStatus.textContent = "令牌无效或已过期/吊销，请家长重新粘贴有效的设备令牌。";
      refreshTokenUi();
      showVoiceMessage("令牌无效，请家长重新输入令牌。");
    } else {
      // 服务端 STT 不可用（503 等）也是同一条路：回按钮，不猜。
      showVoiceMessage("语音服务暂时不可用，请点下面的按钮选一个吧。");
    }
  }
}

els.voiceBtn.addEventListener("click", async () => {
  if (!navigator.mediaDevices || !window.MediaRecorder) return;
  if (voiceListening) {
    stopVoiceRecording();
    return;
  }
  let stream;
  try {
    stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  } catch (e) {
    showVoiceMessage("打不开麦克风（可能没给权限），请点下面的按钮选一个吧。");
    return;
  }
  voiceStream = stream;
  voiceChunks = [];
  let recorder;
  try {
    const mimeType = MediaRecorder.isTypeSupported("audio/webm;codecs=opus")
      ? "audio/webm;codecs=opus" : "";
    recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
  } catch (e) {
    stream.getTracks().forEach((t) => t.stop());
    showVoiceMessage("录音启动失败，请点下面的按钮选一个吧。");
    return;
  }
  mediaRecorder = recorder;
  recorder.ondataavailable = (event) => {
    if (event.data && event.data.size) voiceChunks.push(event.data);
  };
  recorder.onstop = () => {
    voiceListening = false;
    mediaRecorder = null;
    setVoiceButtonDefault();
    stream.getTracks().forEach((t) => t.stop());
    const blob = new Blob(voiceChunks, { type: recorder.mimeType || "audio/webm" });
    voiceChunks = [];
    if (blob.size) sendVoiceToStt(blob);
    else showVoiceMessage("没录到声音，请点下面的按钮选一个吧。");
  };
  recorder.onerror = () => {
    voiceListening = false;
    mediaRecorder = null;
    setVoiceButtonDefault();
    stream.getTracks().forEach((t) => t.stop());
    showVoiceMessage("语音没听清，请点下面的按钮选一个吧。");
  };
  try {
    recorder.start();
  } catch (e) {
    stream.getTracks().forEach((t) => t.stop());
    showVoiceMessage("录音启动失败，请点下面的按钮选一个吧。");
    return;
  }
  voiceListening = true;
  setVoiceButtonDefault();
  showVoiceMessage("正在听，请说出你的选择……（最多 5 秒，点一下可提前停止）");
  voiceStopTimer = setTimeout(stopVoiceRecording, 5000);
});

// ============ 打电话模式（slice D2） ============
// 按钮模式是默认；点“打电话”进入通话模式：按住大按钮说话，松开就发。
// 语音命中某个选项 → 当作选了它，讲下一节；
// 没命中选项但听到了话 → 当作自由说话，服务端在本节内回一句，不推进故事；
// 没听清 / 听写为空 → 不调模型，只提示“没听清，再说一遍”，留在通话里。
// 按钮一直可见，随时可以点；退出通话回到按钮模式。录音只在本次请求里
// 传输，转录后即删，不存本地、不留服务端。
let callMode = false;
let callRecorder = null;
let callChunks = [];
let callStream = null;
let callRecording = false;
let callStopTimer = null;
let callDiscard = false;

function setCallMode(on) {
  callMode = !!on;
  if (callRecording) {
    // 退出通话时正在录音：丢掉这段，不发给服务端。
    callDiscard = true;
    stopCallRecording();
  }
  els.callPanel.classList.toggle("hidden", !callMode);
  els.callToggleBtn.textContent = callMode ? "✋ 退出通话" : "📞 打电话";
  // 通话模式里藏起辅助语音按钮，避免两个麦克风让人糊涂；按钮模式反之。
  els.voiceBtn.classList.toggle("hidden", callMode);
  els.voiceNote.classList.toggle("hidden", callMode);
  if (callMode) {
    setTalkEnabled(true);
    showCallStatus("按住上面那个按钮说话，松开我就听见啦。");
  }
}

function showCallStatus(text) {
  els.callStatus.textContent = text;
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
    } else if (transcript) {
      // 没命中选项：自由说话——服务端在本节内回一句，不推进故事。
      showCallStatus("你说的是：“" + transcript + "”，小雅姐姐想一想……");
      await postTurn(null, null, transcript);
    } else {
      // 没听清：不调模型，不推进，只提示再说一遍。
      showCallStatus("没听清，再说一遍。");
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
    setTalkEnabled(true);
  }
}

async function startCallRecording() {
  if (!navigator.mediaDevices || !window.MediaRecorder) {
    showCallStatus("此浏览器不支持语音，请点下面的按钮选一个吧。");
    return;
  }
  if (callRecording) return;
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
      setTalkEnabled(true);
    }
  };
  recorder.onerror = () => {
    callRecording = false;
    callRecorder = null;
    setTalkButtonRecording(false);
    stream.getTracks().forEach((t) => t.stop());
    showCallStatus("语音没听清，再说一遍。");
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

els.callToggleBtn.addEventListener("click", () => {
  if (!navigator.mediaDevices || !window.MediaRecorder) {
    setCallMode(true);
    showCallStatus("此浏览器不支持语音，请点下面的按钮选一个吧。");
    return;
  }
  setCallMode(!callMode);
});
els.callTalkBtn.addEventListener("pointerdown", (event) => {
  event.preventDefault();
  if (!callMode || callRecording) return;
  startCallRecording();
});
els.callTalkBtn.addEventListener("pointerup", (event) => {
  event.preventDefault();
  stopCallRecording();
});
els.callTalkBtn.addEventListener("pointerleave", () => stopCallRecording());
els.callTalkBtn.addEventListener("pointercancel", () => stopCallRecording());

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
  setCallMode(false);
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
