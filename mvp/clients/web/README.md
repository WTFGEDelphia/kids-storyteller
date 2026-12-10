# 武松打虎 · Web 客户端（MVP slice 1）

儿童 AI 讲故事的 Web 端最小可用客户端：纯静态 `index.html` + `app.js` + `styles.css`，无框架、无 npm、无构建步骤，打开即用。

> 架构 v1.6 冻结基线定的是 **Tauri + SvelteKit** 壳；那是后面的 slice。本 slice 先做最小静态客户端，验证“开始 → 8 节讲故事 → 结尾”整条链路与服务端 API 契约，SvelteKit/Tauri 壳在后续 slice 里再套。

故事内容以 `files/wusong-source-bible-v0.2-draft.md`（SOURCE_BIBLE v0.2，B01–B08）为准；客户端不写死故事文本，文本、选项、音频都来自服务端。

## 文件

| 文件 | 作用 |
|---|---|
| `index.html` | 三个画面：开始（年龄选择） / 讲故事 / 结尾 |
| `app.js` | 会话、轮次、音频、自动播放、随时说话 |
| `styles.css` | 大字体、大按钮、高对比，桌面 + 手机小屏 |
| `test/stub-server.py` | 仅供本地测试的 API 桩（见下），不是产品代码 |
| `test/verify-autoplay.js` | jsdom 客户端逻辑验证：自动播 + 随时说话（见下） |
| `test/package.json` | jsdom 验证的 dev 依赖（`npm install` 后跑） |

## 服务端 API 契约（与 `mvp/server/` 约定）

- `GET /api/health` → `{"status":"ok","story":"wusong-fights-tiger","version":"0.2","model":"qwen4-35b-a3b"}`
- `POST /api/sessions {"age_band":"3-4"|"5-6"}` → `{session_id, story_id, version, current_beat_id, age_band}`
- `POST /api/sessions/{id}/turns {"choice_id","choice_text"}` → `{session_id, beat_id, next_beat_id, text, audio_url, choices:[{id,label}], is_end}`
- `GET /api/audio/{beat}.wav` → xiao_ya 旁白音频

注意：创建会话接口只返回 `current_beat_id`、不含讲述文本，所以客户端在建会话后会再发一轮 `{"choice_id":"start","choice_text":""}` 取第一节拍的讲述；若服务端将来在创建会话时直接返回 `text`，客户端会直接用它（已做兼容）。

## 运行方式

### 方式 A：由 server 直接托管（推荐，默认配置）

```bash
cd mvp/server
cargo run          # 监听 :8080，并托管本目录的静态文件
```

浏览器打开 http://localhost:8080/ 即可。`app.js` 顶部 `API_BASE = ""`（同源），不用改。

### 方式 B：单独起静态服务器（开发调试）

```bash
cd mvp/clients/web
python3 -m http.server 8000
```

此时页面在 :8000、API 在 :8080，是跨源。把 `app.js` 顶部改成：

```js
const API_BASE = "http://localhost:8080";
```

再打开 http://localhost:8000/。注意：跨源方式要求服务端允许 CORS；若服务端未开 CORS，请用方式 A。

## 客户端行为

- **开始画面**：标题“武松打虎”，年龄档 3–4 岁 / 5–6 岁，点“开始讲故事”调 `POST /api/sessions`。
- **讲故事画面**：大字讲述区（每轮 2–3 句，按句分段）；进度“第 X / 8 节 + 节拍标题 + 进度条”；音频播放器（自动播放一次，浏览器拦截时留“播放”按钮兜底）；选择按钮按服务端返回的 `choices` 渲染（3–4 岁 2 个，5–6 岁 3 个），点选即 `POST` 轮次、推进到下一节。
- **结尾画面（B08）**：服务端结尾文本 + 黄色安全框固定展示两句安全行为——“遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。”——以及“再讲一遍”按钮（新建会话）。
- **自动播放**：每节录音播完后等 3 秒（屏幕显示“X 秒后继续讲：默认选项”，有暂停开关“自动继续：开/关”），没人选、没人说话就自动提交本年龄档的第 1 个选项当作普通轮次，故事自己继续讲，不用点按钮。B08 是结尾，不自动推进。点选、按住说话、关掉自动播都会取消倒计时。没录音或浏览器拦截自动播放时，用 10 秒兜底延迟，不卡住故事。
- **随时说话**：故事屏上一直有个“🎤 按住说话”大按钮，不用先进什么模式，任何时候都能按住说话、松开发送。语音经 `POST /api/stt` 转录并做拼音容错匹配：命中某个选项就当作选了它、讲下一节；没命中但听到了话就当自由说话，服务端在本节内回一句（`child_text`）、不推进故事，之后恢复自动播；没听清 / 听写为空就不调模型，只提示“没听清，再说一遍”。按住说话会先暂停正在放的录音，没听清时再续上。录音只在本次请求里传输，转录后即删。需要浏览器支持 MediaRecorder + 麦克风权限。选择按钮一直可见，随时可以点。
- **错误处理**：服务端不可达时显示“服务器未启动，请先启动 server”及 `cargo run` 提示；轮次返回 `fallback:true` 时显示“（离线讲述）”标记。
- **安全**：客户端不含任何 API key；API 地址只在 `app.js` 顶部一个 `const API_BASE` 里配置。

## Slice 3（2026-12-09）：设备 token 认证 + 续讲

服务端（见 `mvp/server/README.md`）把会话存进 SQLite、所有会话/轮次/音频接口
改为 Bearer 认证后，本客户端同步改动（`app.js` + `index.html` + `styles.css`）：

- **令牌存储**：家长在开始屏“家长设置：设备令牌”里粘贴签发的令牌，
  存 `localStorage` 的 `wusong_device_token` 键；绝不写死进代码。
  输入框为 password 类型，保存时校验 `wusong_` 前缀；另有“清除令牌”按钮。
- **无令牌不静默失败**：无令牌时开始按钮只聚焦到令牌输入框并显示提示
  （`#token-prompt`）；401 时在令牌状态区显示“令牌无效或已过期/吊销，
  请家长重新粘贴有效的设备令牌”。
- **Bearer**：`apiFetch` 给所有受保护调用加 `Authorization: Bearer`
  （sessions / turns / resume / audio）；`/api/health` 保持公开、不带令牌。
- **音频**：不再给 `<audio src>` 直接挂 URL（发不出 header），改为
  `fetchAudioObjectUrl`：带 Bearer 取 blob → `URL.createObjectURL` 播放，
  换节时 `revokeObjectURL` 释放；token 绝不放进 URL 查询串。结尾音频同理。
- **续讲**：新建会话后把 `session_id` 存 `localStorage`（`wusong_session_id`）；
  有存的会话且有令牌时，开始屏出现“继续上次的故事”按钮，走
  `GET /api/sessions/{id}` 确认进度后从 `current_beat_id` 继续
  （`choice_id="continue"`）；已讲完或找不到了就清掉存的 id。
  讲完 B08（`renderEnd`）和点“再讲一遍”时也清掉存的会话。
- **检查**：`node --check app.js` 通过；`app.js` 里用的全部 DOM id 都在
  `index.html` 里存在。真实浏览器里的自动播放/语音行为仍需人工点一遍；
  完整 B01–B08 续讲验证见 `mvp/SLICE-3-REPORT.md` 与 `mvp/slice-3-verify.log`。
  客户端自动播 + 随时说话的逻辑验证见 `test/verify-autoplay.js`（jsdom，
  `cd test && npm install && node verify-autoplay.js`），覆盖：播完 3 秒
  自动提交默认选项、全程零点击走完 B01–B08、点选取消倒计时、自动播暂停
  开关、按住说话取消倒计时且命中推进/自由说话不推进/没听清不调模型。

## 测试（2026-12-09，stub 验证）

真实 server 当时未启动（`:8080` 连接被拒），用桩验证。桩实现：`test/stub-server.py`（Python 标准库，按契约实现 health / sessions / turns / audio，8 节拍文本与选项取自 SOURCE_BIBLE v0.2，音频为 1 秒正弦波 WAV 占位）。

```bash
# 终端 1：桩 API（占 :8080）
python3 test/stub-server.py
# 终端 2：静态页面
python3 -m http.server 8000
```

验证通过的 curl 脚本会话（3–4 岁档，B01→B03，见 `test/verify-session.sh`）：

1. `GET /api/health` → `{"status":"ok",...,"version":"0.2"}` ✅
2. `POST /api/sessions {"age_band":"3-4"}` → session 创建，`current_beat_id: "B01"` ✅
3. `POST .../turns {"choice_id":"start"}` → B01 文本 + 2 个选项 ✅
4. 选“水壶” → B02 文本（含饮酒解释句）+ 2 个选项 ✅
5. 选“三碗就走不动了” → B03 文本 + 2 个选项 ✅
6. `GET /api/audio/B01.wav` → 200，`audio/wav` ✅
7. `index.html` / `app.js` / `styles.css` 经 http.server 均 200 ✅；`node --check app.js` 通过 ✅

未验证项：真实 Rust server 联调（server agent 并行开发中，待其就绪后按同一脚本重跑）；真实浏览器里的自动播放/语音识别行为（需人工在浏览器点一遍）。
