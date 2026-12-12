// 武松打虎 Web 客户端：自动播放 + 随时说话 逻辑验证（jsdom）
// 用法：cd mvp/clients/web/test && npm install && node verify-autoplay.js
// 模拟服务端：健康检查、建会话、轮次（按节拍推进）、音频 blob、STT。
// 断言：(1) 播完 3 秒自动提交默认选项并推进；(2) 全程零点击走完 B01–B08；
// (3) 点选取消倒计时；(4) 自动播暂停开关有效；(5) 按住说话取消倒计时，
// 命中选项推进、自由说话不推进且之后恢复自动播；(6) 等模型回话时选项
// 留着但置灰，重复点按不重复提交；(7) 换节先停旧录音，结尾复用同一个
// audio 播放器（不 new 第二个 Audio）；(8) 讲问对齐：每轮的选项属于当
// 前节拍（Slice E），beat_id == next_beat_id（结尾除外）。
const fs = require('fs');
const path = require('path');
const { JSDOM } = require('jsdom');

const WEB_DIR = path.join(__dirname, '..');
const html = fs.readFileSync(path.join(WEB_DIR, 'index.html'), 'utf8');
const appJs = fs.readFileSync(path.join(WEB_DIR, 'app.js'), 'utf8');

const BEATS = ['B01', 'B02', 'B03', 'B04', 'B05', 'B06', 'B07', 'B08'];
// 每节的第一选项（与 world.json 一致），用于断言讲问对齐；id 保持 c1/c2。
const CHOICES_BY_BEAT = [
  [{ id: 'c1', label: '带水壶' }, { id: 'c2', label: '带馒头' }],
  [{ id: 'c1', label: '不能喝' }, { id: 'c2', label: '能喝' }],
  [{ id: 'c1', label: '听店家的话，等天亮' }, { id: 'c2', label: '现在就上山' }],
  [{ id: 'c1', label: '学风声：呼——呼——' }, { id: 'c2', label: '学老虎叫：嗷呜——' }],
  [{ id: 'c1', label: '躲到大石头后面' }, { id: 'c2', label: '大声喊大人' }],
  [{ id: 'c1', label: '被武松打趴下了' }, { id: 'c2', label: '它害怕了' }],
  [{ id: 'c1', label: '告诉大家山上有老虎' }, { id: 'c2', label: '回家吃饭' }],
  [{ id: 'c1', label: '再讲一遍' }, { id: 'c2', label: '明天再讲' }],
];
const CHOICES = CHOICES_BY_BEAT[0];

let turnLog = []; // {choice_id, child_text}
let lastTurnResponse = null;
let lastCreateBody = null;
let sttMode = 'match'; // 'match' | 'free' | 'empty'
let beatIdx = 0;
let sessionMode = 'guided'; // 模拟服务端的会话模式
let delayTurns = false; // 打开时轮次响应挂起，等 releaseTurns() 才回包（模拟等模型回话）
let releaseTurns = null;

function turnResponse(body) {
  if (sessionMode === 'free') {
    // 自由聊故事：只有“继续讲”一个选项；自由说话不推进，继续讲推进一节。
    if (body.child_text) {
      return {
        session_id: 'test-session',
        beat_id: BEATS[beatIdx],
        next_beat_id: BEATS[beatIdx],
        text: '自由聊的回话。',
        audio_url: '/api/audio/tts/free-' + beatIdx + '.wav',
        choices: [{ id: 'continue', label: '继续讲' }],
        is_end: false,
        fallback: false,
        free_speech: true,
        mode: 'free',
        covered_beats: BEATS.slice(0, beatIdx + 1),
      };
    }
    if (body.choice_id !== 'start') {
      // continue（或任何别的 choice_id）都当继续讲：推进一节。
      beatIdx = Math.min(beatIdx + 1, BEATS.length - 1);
    }
    const isEnd = BEATS[beatIdx] === 'B08';
    return {
      session_id: 'test-session',
      beat_id: BEATS[beatIdx],
      next_beat_id: isEnd ? null : BEATS[beatIdx],
      text: isEnd ? '故事讲完啦，武松勇敢又机灵。' : '自由聊第 ' + (beatIdx + 1) + ' 节。',
      audio_url: '/api/audio/tts/free-' + beatIdx + '.wav',
      choices: isEnd ? [] : [{ id: 'continue', label: '继续讲' }],
      is_end: isEnd,
      fallback: false,
      free_speech: false,
      mode: 'free',
      covered_beats: BEATS.slice(0, beatIdx + 1),
    };
  }
  if (body.child_text) {
    // 自由说话：不推进，返回本节选项 + 回话音频
    return {
      session_id: 'test-session',
      beat_id: BEATS[beatIdx],
      next_beat_id: BEATS[beatIdx],
      text: '好问题呀，小雅姐姐来告诉你。',
      audio_url: '/api/audio/tts/free-' + beatIdx + '.wav',
      choices: CHOICES_BY_BEAT[beatIdx],
      is_end: false,
      fallback: false,
      free_speech: true,
    };
  }
  if (body.choice_id === 'start' || body.choice_id === 'continue') {
    // Slice E：start/continue 只讲当前节、不推进，返回本节选项。
    beatIdx = 0;
  } else {
    // Slice E：选项轮次先推进再讲，讲述与选项属于同一节。
    beatIdx = Math.min(beatIdx + 1, BEATS.length - 1);
  }
  const isEnd = BEATS[beatIdx] === 'B08' && body.choice_id !== 'start' && body.choice_id !== 'continue';
  return {
    session_id: 'test-session',
    beat_id: BEATS[beatIdx],
    next_beat_id: isEnd ? null : BEATS[beatIdx],
    text: isEnd ? '故事讲完啦，武松勇敢又机灵。' : '这是第 ' + (beatIdx + 1) + ' 节的讲述。',
    audio_url: '/api/audio/tts/beat-' + beatIdx + '.wav',
    choices: isEnd ? [] : CHOICES_BY_BEAT[beatIdx],
    is_end: isEnd,
    fallback: false,
    free_speech: false,
  };
}

function mockFetch(url, options) {
  const pathOnly = String(url).split('?')[0];
  const method = (options && options.method) || 'GET';
  if (pathOnly === '/api/voices') {
    return Promise.resolve({
      ok: true, status: 200,
      json: async () => ({
        default: 'xiao-ya',
        voices: [
          { id: 'xiao-ya', label: '小雅' },
          { id: 'male', label: '男声' },
          { id: 'female1', label: '女声一' },
        ],
      }),
    });
  }
  if (pathOnly === '/api/health') {
    return Promise.resolve({ ok: true, status: 200, json: async () => ({ status: 'ok', version: '0.2' }) });
  }
  if (pathOnly === '/api/sessions' && method === 'POST') {
    beatIdx = 0;
    lastCreateBody = JSON.parse(options.body || '{}');
    sessionMode = lastCreateBody.mode || 'guided';
    return Promise.resolve({ ok: true, status: 200, json: async () => ({ session_id: 'test-session', current_beat_id: 'B01', mode: sessionMode }) });
  }
  if (pathOnly.startsWith('/api/sessions/') && pathOnly.endsWith('/turns') && method === 'POST') {
    const body = JSON.parse(options.body);
    turnLog.push({ choice_id: body.choice_id || null, child_text: body.child_text || null });
    const res = turnResponse(body);
    lastTurnResponse = res;
    if (delayTurns) {
      return new Promise((resolve) => {
        releaseTurns = () =>
          resolve({ ok: true, status: 200, json: async () => res });
      });
    }
    return Promise.resolve({ ok: true, status: 200, json: async () => res });
  }
  if (pathOnly.startsWith('/api/audio/')) {
    return Promise.resolve({
      ok: true, status: 200,
      blob: async () => new Blob(['fake-wav-bytes'], { type: 'audio/wav' }),
    });
  }
  if (pathOnly === '/api/stt' && method === 'POST') {
    const res =
      sttMode === 'match'
        ? { transcript: '我要拿水壶', matched_choice_id: 'c1', confidence: 0.9, fallback: false }
        : sttMode === 'free'
          ? { transcript: '我想吃冰淇淋', matched_choice_id: null, confidence: 0.9, fallback: false }
          : { transcript: '', matched_choice_id: null, confidence: 0, fallback: false };
    return Promise.resolve({ ok: true, status: 200, json: async () => res });
  }
  return Promise.resolve({ ok: false, status: 404, json: async () => ({}) });
}

// 假 MediaRecorder：start 后给一段数据，stop 后触发 onstop。
// 注意：数据块必须用 jsdom window 的 Blob，否则 app.js 里的 FileReader 读不了。
function makeFakeMediaRecorder(window) {
  return class FakeMediaRecorder {
    constructor(stream) {
      this.stream = stream;
      this.state = 'inactive';
      this.mimeType = 'audio/webm';
      this.ondataavailable = null;
      this.onstop = null;
      this.onerror = null;
    }
    static isTypeSupported() { return true; }
    start() {
      this.state = 'recording';
      if (this.ondataavailable) {
        this.ondataavailable({ data: new window.Blob(['x'], { type: 'audio/webm' }) });
      }
    }
    stop() {
      this.state = 'inactive';
      if (this.onstop) this.onstop();
    }
  };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let failures = 0;
function check(name, cond, extra) {
  if (cond) console.log('  PASS: ' + name);
  else {
    console.log('  FAIL: ' + name + (extra ? ' — ' + extra : ''));
    failures += 1;
  }
}

async function main() {
  const dom = new JSDOM(html, {
    url: 'http://localhost:8080/',
    runScripts: 'dangerously',
    pretendToBeVisual: true,
  });
  const { window } = dom;
  const { document } = window;

  // 桩
  window.fetch = mockFetch;
  window.HTMLAudioElement.prototype.play = () => Promise.resolve();
  // 记 pause() 调用次数：换节时必须先停掉上一节的录音。
  let pauseCalls = 0;
  window.HTMLAudioElement.prototype.pause = function () {
    pauseCalls += 1;
  };
  // 记 new Audio() 次数：结尾必须复用同一个 audio 元素，不许再 new 一个。
  let audioConstructed = 0;
  const RealAudio = window.Audio;
  window.Audio = function (...args) {
    audioConstructed += 1;
    return new RealAudio(...args);
  };
  window.URL.createObjectURL = () => 'blob:fake-audio';
  window.URL.revokeObjectURL = () => {};
  window.MediaRecorder = makeFakeMediaRecorder(window);
  window.navigator.mediaDevices = {
    getUserMedia: async () => ({ getTracks: () => [] }),
  };

  window.localStorage.setItem('wusong_device_token', 'wusong_' + 'a'.repeat(64));
  window.eval(appJs);
  await sleep(100);

  const audioEl = document.getElementById('audio-player');
  const endAudio = () => audioEl.dispatchEvent(new window.Event('ended'));

  console.log('== 1. 开始故事，B01 渲染');
  document.getElementById('start-btn').click();
  await sleep(300);
  check('B01 进度显示', document.getElementById('progress-label').textContent.includes('1 / 8'));
  check('B01 有 2 个选项', document.querySelectorAll('.choice-btn').length === 2);
  check('说话面板常驻可见', !document.getElementById('call-panel').classList.contains('hidden'));
  check('自动播开关默认开', document.getElementById('autoplay-btn').textContent.includes('开'));

  console.log('== 2. 播完 3 秒自动提交默认选项（c1）推进到 B02');
  const turnsBefore = turnLog.length;
  endAudio();
  await sleep(500);
  check('倒计时提示出现', document.getElementById('autoplay-hint').textContent.includes('3 秒后继续讲'));
  await sleep(3200);
  check('自动提交了默认选项 c1', turnLog.length === turnsBefore + 1 && turnLog[turnLog.length - 1].choice_id === 'c1',
    JSON.stringify(turnLog));
  await sleep(300);
  check('已推进到 B02', document.getElementById('progress-label').textContent.includes('2 / 8'));

  console.log('== 3. 全程零点击：自动播走完 B02–B08 到结尾');
  for (let i = 0; i < 7; i++) {
    endAudio();
    await sleep(3500);
    await sleep(200);
  }
  check('到达结尾画面', !document.getElementById('screen-end').classList.contains('hidden'));
  check('7 次自动推进全是默认选项', turnLog.filter((t) => t.choice_id === 'c1').length >= 7,
    'c1 turns: ' + turnLog.filter((t) => t.choice_id === 'c1').length);
  check('没有一轮是自由说话', turnLog.every((t) => !t.child_text));

  console.log('== 4. 点选取消倒计时');
  document.getElementById('again-btn').click();
  await sleep(100);
  document.getElementById('start-btn').click();
  await sleep(300);
  turnLog = [];
  endAudio();
  await sleep(500);
  document.querySelector('.choice-btn').click(); // 点第 1 个选项（也是 c1）
  await sleep(3500);
  check('点选后 3.5 秒内没有自动再推一轮', turnLog.length === 1, 'turns: ' + turnLog.length);

  console.log('== 5. 自动播暂停开关');
  endAudio();
  await sleep(500);
  document.getElementById('autoplay-btn').click(); // 关
  check('开关显示关', document.getElementById('autoplay-btn').textContent.includes('关'));
  const nBefore = turnLog.length;
  await sleep(3500);
  check('关掉后不自动推进', turnLog.length === nBefore, 'turns: ' + turnLog.length);
  document.getElementById('autoplay-btn').click(); // 开（录音已播完，应立即排倒计时）
  await sleep(3500);
  check('重新打开后自动推进恢复', turnLog.length === nBefore + 1, 'turns: ' + turnLog.length);
  await sleep(300);

  console.log('== 6. 按住说话：取消倒计时，命中选项推进');
  endAudio();
  await sleep(500);
  const talkBtn = document.getElementById('call-talk-btn');
  sttMode = 'match';
  talkBtn.dispatchEvent(new window.PointerEvent('pointerdown', { bubbles: true }));
  await sleep(200);
  const mBefore = turnLog.length;
  await sleep(3400);
  check('录音中没有自动推进', turnLog.length === mBefore, 'turns: ' + turnLog.length);
  talkBtn.dispatchEvent(new window.PointerEvent('pointerup', { bubbles: true }));
  await sleep(500);
  check('STT 命中 c1 并提交推进', turnLog.length === mBefore + 1 && turnLog[turnLog.length - 1].choice_id === 'c1',
    JSON.stringify(turnLog.slice(-1)));
  await sleep(300);

  console.log('== 7. 自由说话：不推进，之后恢复自动播');
  endAudio();
  await sleep(500);
  sttMode = 'free';
  talkBtn.dispatchEvent(new window.PointerEvent('pointerdown', { bubbles: true }));
  await sleep(200);
  talkBtn.dispatchEvent(new window.PointerEvent('pointerup', { bubbles: true }));
  await sleep(500);
  const last = turnLog[turnLog.length - 1];
  check('自由说话以 child_text 提交', last && last.child_text === '我想吃冰淇淋', JSON.stringify(last));
  await sleep(300);
  const beatAfterFree = document.getElementById('progress-label').textContent;
  endAudio(); // 回话播完
  await sleep(3500);
  check('自由说话后仍在原节拍、随后自动推进', turnLog.length > 0 && turnLog[turnLog.length - 1].choice_id === 'c1',
    'beat after free: ' + beatAfterFree + ', last turn: ' + JSON.stringify(turnLog[turnLog.length - 1]));

  console.log('== 8. 没听清：不调模型');
  sttMode = 'empty';
  const eBefore = turnLog.length;
  talkBtn.dispatchEvent(new window.PointerEvent('pointerdown', { bubbles: true }));
  await sleep(200);
  talkBtn.dispatchEvent(new window.PointerEvent('pointerup', { bubbles: true }));
  await sleep(500);
  check('空转录没有产生新轮次', turnLog.length === eBefore, 'turns: ' + turnLog.length);
  check('提示没听清', document.getElementById('call-status').textContent.includes('没听清'));

  console.log('== 9. 等模型回话时选项留着但置灰，重复点按不重复提交');
  document.getElementById('again-btn').click();
  await sleep(100);
  document.getElementById('start-btn').click();
  await sleep(300);
  turnLog = [];
  delayTurns = true;
  document.querySelector('.choice-btn').click(); // 发一轮，响应挂起
  await sleep(200);
  check('等回话时选项还在（2 个）', document.querySelectorAll('.choice-btn').length === 2);
  check('等回话时选项置灰不可点', document.querySelector('.choice-btn').disabled === true);
  const nPending = turnLog.length;
  document.querySelector('.choice-btn').click(); // 置灰按钮：浏览器不派发 click，不应多提交
  await sleep(200);
  check('置灰按钮点按不产生新轮次', turnLog.length === nPending, 'turns: ' + turnLog.length);
  releaseTurns();
  await sleep(300);
  delayTurns = false;
  check('回话后只提交了一轮', turnLog.length === 1, 'turns: ' + turnLog.length);
  check('回话后按钮恢复可点', document.querySelector('.choice-btn').disabled === false);

  console.log('== 10. 换节先停旧录音，结尾复用同一个播放器');
  const pausesBefore = pauseCalls;
  document.querySelector('.choice-btn').click(); // B02 -> B03
  await sleep(300);
  check('换节时先停掉了上一节的录音', pauseCalls > pausesBefore, 'pause calls: ' + pauseCalls);
  for (let i = 0; i < 5; i++) {
    document.querySelector('.choice-btn').click(); // B03 -> B08 结尾
    await sleep(300);
  }
  check('到达结尾画面', !document.getElementById('screen-end').classList.contains('hidden'));
  await sleep(300);
  check('结尾没有 new 第二个 Audio 播放器', audioConstructed === 0, 'constructed: ' + audioConstructed);
  check(
    '结尾音频走同一个 audio 元素',
    document.getElementById('audio-player').src === 'blob:fake-audio',
    'src: ' + document.getElementById('audio-player').src
  );

  console.log('== 11. 讲问对齐：每轮选项属于当前节拍');
  document.getElementById('again-btn').click();
  await sleep(100);
  document.getElementById('start-btn').click();
  await sleep(300);
  const firstLabels = ['带水壶', '不能喝', '听店家的话，等天亮', '学风声：呼——呼——', '躲到大石头后面', '被武松打趴下了', '告诉大家山上有老虎'];
  for (let i = 0; i < firstLabels.length; i++) {
    const shown = document.querySelector('.choice-btn').textContent;
    check('第 ' + (i + 1) + ' 节首选项是“' + firstLabels[i] + '”', shown.includes(firstLabels[i]), 'shown: ' + shown);
    check('第 ' + (i + 1) + ' 节 beat_id == next_beat_id', lastTurnResponse && lastTurnResponse.beat_id === lastTurnResponse.next_beat_id,
      JSON.stringify(lastTurnResponse));
    document.querySelector('.choice-btn').click();
    await sleep(300);
  }
  check('点选走完到结尾画面', !document.getElementById('screen-end').classList.contains('hidden'));

  console.log('== 12. 自由聊故事入口：模式选择、继续讲、自由说话、自动播');
  document.getElementById('again-btn').click();
  await sleep(100);
  check('默认是跟着故事走', document.querySelector('.mode-btn[data-mode="guided"]').classList.contains('selected'));
  check('有两个模式按钮', document.querySelectorAll('.mode-btn').length === 2);
  document.querySelector('.mode-btn[data-mode="free"]').click();
  await sleep(100);
  check('点自由聊后选中态切换', document.querySelector('.mode-btn[data-mode="free"]').classList.contains('selected')
    && !document.querySelector('.mode-btn[data-mode="guided"]').classList.contains('selected'));
  document.getElementById('start-btn').click();
  await sleep(300);
  check('建会话时发了 mode=free', lastCreateBody && lastCreateBody.mode === 'free', JSON.stringify(lastCreateBody));
  check('自由模式只显示 1 个选项“继续讲”', document.querySelectorAll('.choice-btn').length === 1
    && document.querySelector('.choice-btn').textContent.includes('继续讲'));
  check('进度区显示自由聊故事', document.getElementById('mode-tag').textContent.includes('自由聊故事'));
  check('自由模式回包带 covered_beats', Array.isArray(lastTurnResponse.covered_beats)
    && lastTurnResponse.covered_beats[0] === 'B01', JSON.stringify(lastTurnResponse.covered_beats));
  document.querySelector('.choice-btn').click(); // 继续讲 -> B02
  await sleep(300);
  check('继续讲推进到 B02', document.getElementById('progress-label').textContent.includes('2 / 8'));
  check('B02 仍只有继续讲', document.querySelectorAll('.choice-btn').length === 1);
  // 自由说话：STT 不匹配选项，当 child_text 提交，不推进。
  endAudio();
  await sleep(500);
  sttMode = 'free';
  talkBtn.dispatchEvent(new window.PointerEvent('pointerdown', { bubbles: true }));
  await sleep(200);
  talkBtn.dispatchEvent(new window.PointerEvent('pointerup', { bubbles: true }));
  await sleep(500);
  const freeLast = turnLog[turnLog.length - 1];
  check('自由模式语音以 child_text 提交', freeLast && freeLast.child_text === '我想吃冰淇淋', JSON.stringify(freeLast));
  await sleep(300);
  check('自由说话后仍在 B02', document.getElementById('progress-label').textContent.includes('2 / 8'));
  // 自动播：播完 3 秒自动提交 continue。
  endAudio();
  await sleep(500);
  const fBefore = turnLog.length;
  await sleep(3500);
  check('自由模式自动播提交 continue', turnLog.length === fBefore + 1 && turnLog[turnLog.length - 1].choice_id === 'continue',
    JSON.stringify(turnLog.slice(-1)));
  await sleep(300);
  check('自动播后推进到 B03', document.getElementById('progress-label').textContent.includes('3 / 8'));
  // 切回跟着故事走：选项恢复 2 个，模式标签恢复。
  document.getElementById('again-btn').click();
  await sleep(100);
  document.querySelector('.mode-btn[data-mode="guided"]').click();
  await sleep(100);
  document.getElementById('start-btn').click();
  await sleep(300);
  check('切回后建会话发了 mode=guided', lastCreateBody && lastCreateBody.mode === 'guided', JSON.stringify(lastCreateBody));
  check('跟着故事走恢复 2 个选项', document.querySelectorAll('.choice-btn').length === 2);
  check('进度区显示跟着故事走', document.getElementById('mode-tag').textContent.includes('跟着故事走'));

  console.log('== 13. 音色选择：开始画面选音色，建会话带 voice');
  document.getElementById('again-btn').click();
  await sleep(200);
  check('音色选择组可见', !document.getElementById('voice-picker').classList.contains('hidden'));
  check('有 3 个音色按钮', document.querySelectorAll('.voice-btn').length === 3);
  check('默认选中小雅', document.querySelector('.voice-btn[data-voice="xiao-ya"]').classList.contains('selected'));
  document.querySelector('.voice-btn[data-voice="male"]').click();
  await sleep(100);
  check('点选男声后选中态切换', document.querySelector('.voice-btn[data-voice="male"]').classList.contains('selected')
    && !document.querySelector('.voice-btn[data-voice="xiao-ya"]').classList.contains('selected'));
  check('选择存进 localStorage', window.localStorage.getItem('wusong_voice') === 'male');
  document.getElementById('start-btn').click();
  await sleep(300);
  check('建会话发了 voice=male', lastCreateBody && lastCreateBody.voice === 'male', JSON.stringify(lastCreateBody));

  console.log('');
  if (failures === 0) console.log('ALL CHECKS PASSED');
  else console.log('SOME CHECKS FAILED: ' + failures);
  window.close();
  process.exit(failures === 0 ? 0 : 1);
}

main().catch((e) => {
  console.error('TEST CRASH:', e);
  process.exit(2);
});
