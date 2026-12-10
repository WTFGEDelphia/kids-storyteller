# 武松打虎 · 讲故事服务器（MVP slice 3）

Rust / Axum + Tokio 后端。故事：SOURCE_BIBLE v0.2《武松打虎》，世界文件
`../content/world.json`（版本 0.2，已锁定），音频 `../content/audio/`（Piper xiao_ya）。
Web 客户端（如已构建）在 `../clients/web/`，由 `/` 直接提供静态文件。

Slice 3 新增：会话与轮次持久化到 SQLite（重启后可续讲），设备 token
认证（`Authorization: Bearer`），家长密码（Argon2id）管理 token 的签发与吊销。

## 启动

```bash
cd mvp/server
export QWEN_API_KEY="<你的 Qwen API key>" # 必填：运行时从环境变量读取，绝不写进文件
cargo run --release # 或./target/release/wusong-story-server
```

默认监听 `0.0.0.0:8080`。环境变量（全部可选，除 `QWEN_API_KEY`）：

| 变量 | 默认值 | 说明 |
|---|---|---|
| `QWEN_API_KEY` | —（必填） | Qwen API key；未设置时所有轮次走世界文件兜底旁白 |
| `QWEN_BASE_URL` | `http://100.72.217.1:18000/v1` | Strata 端点（fei 已确认的新端点） |
| `QWEN_MODEL` | `qwen4-35b-a3b` | 模型 |
| `QWEN_DIAG_LOG` | `diagnostics.jsonl` | Qwen 空回复/解析错误诊断 JSONL 文件（服务器工作目录）；设为空字符串则关闭文件记录 |
| `WORLD_PATH` | `../content/world.json` | 世界文件 |
| `AUDIO_DIR` | `../content/audio/` | 节拍音频目录 |
| `WEB_DIR` | `../clients/web/` | Web 客户端静态目录；不存在时 `/` 返回 JSON 提示 |
| `PORT` | `8080` | 监听端口 |
| `STT_SIDECAR_URL` | `http://127.0.0.1:8765` | faster-whisper sidecar 地址（slice C）；sidecar 不在时 `POST /api/stt` 返回 503，故事流程不受影响 |
| `TTS_SIDECAR_URL` | `http://127.0.0.1:8766` | Piper TTS sidecar 地址（slice D1，声音 xiao_ya）；sidecar 不在或合成失败时轮次仍成功，音频回落到本节静态录音 |
| `TTS_CACHE_DIR` | `data/tts-cache` | 每轮合成音频缓存（按故事版本+节拍+文本哈希命名，gitignored）；重复轮次直接命中缓存，不再合成 |
| `DATABASE_PATH` | `data/wusong.db` | SQLite 文件路径（gitignored，见“持久化”） |
| `TUNNEL_PROXY` | （派生） | 显式指定 Tailscale 隧道代理；未设置时从 `HTTPS_PROXY` 把端口 3128 换成 3130 派生；都没有则直连 |
| `RUST_LOG` | `wusong_story_server=info` | 日志级别 |

代理说明：Qwen 经 Tailscale 隧道代理访问。本机 `HTTPS_PROXY` 指向 3128
端口（egress），隧道代理是同一主机 3130 端口。代码只记录代理的 host:port，
绝不记录代理凭据；`QWEN_API_KEY` 也绝不记入日志。

模型参数（2026-12-09 验证轮已定，slice 3 未改动）：temperature 0.7，top_p 0.8，
top_k 20，max_tokens 2000，thinking ON——**不发送**任何 `reasoning_effort` /
`thinking` 参数（Strata 默认即 thinking on，fei 已决定保持开启）。

## 持久化（slice 3）

- 数据库：`mvp/server/data/wusong.db`（`DATABASE_PATH` 可改），已加入
`.gitignore`，绝不进 git。随库只有 `migrations/` 里的 SQL 文件。
- 迁移：`migrations/0001_init.sql`，前向编号，启动时由 SQLx 自动应用；
已应用的迁移文件**绝不修改**，改 schema 只加新迁移。
- 表结构（`0001_init.sql` 为准）：

| 表 | 列 |
|---|---|
| `sessions` | `id TEXT PK`（UUID）、`age_band`、`story_version`（创建时锁定，如 `0.2`）、`current_beat`、`finished INTEGER`、`row_version INTEGER`（乐观锁，每轮 +1）、`created_at`、`updated_at`（Unix 秒） |
| `turns` | `id INTEGER PK AUTOINCREMENT`、`session_id FK`、`beat_id`、`narration_text`、`choices TEXT`（JSON：本轮孩子的选择，如 `{"choice_id":"c1","choice_text":"…"}`，无选择为 `{}`）、`fallback INTEGER`、`latency_ms`、`created_at`（Unix 秒） |
| `story_versions` | `version TEXT PK`、`source`（世界文件路径）、`source_hash`（启动时文件的 SHA-256）、`created_at` |
| `device_tokens` | 见“设备 token 认证” |
| `settings` | `key TEXT PK`、`value TEXT`；`parent_password_hash` 存家长密码的 Argon2id PHC 串 |

- 续讲：重启后，`POST /api/sessions/{id}/turns` 命中内存未缓存的会话时，
自动从 SQLite 读回 `current_beat` / `finished` / `row_version`，并用
最近 3 轮的 `turns` 重建模型上下文（最近 6 条 user/assistant 轮换，
与 `post_turn` 的写入格式一致）。内存仍是热缓存，SQLite 是事实来源。
- 乐观锁：每轮提交在**一个事务**里写 `turns` 行 + `UPDATE sessions...
WHERE row_version =?`；版本号不符则整轮不提交，返回 409（“session was
modified concurrently”），内存会话也不推进。
- sqlite-vec：**本 slice 未引入**。当前无向量检索需求（世界文件 8 个节拍，
规则引擎直接按 `beat_id` 取数），不值得为它加一个 SQLite 扩展与构建依赖；
如后续要做语义检索再评估。

## 设备 token 认证（slice 3）

- 所有会话/轮次/音频接口都要求 `Authorization: Bearer <token>`：
`POST /api/sessions`、`GET /api/sessions/{id}`、
`POST /api/sessions/{id}/turns`、`GET /api/audio/{beat}.wav`。
缺 header、token 未知/过期/已吊销 → **401**（`{"error":"unauthorized: …"}`）。
- 公开的只有 `GET /api/health` 和静态 Web 文件（`/` 及 `../clients/web/` 下的资源）。
- Token 格式：`wusong_` + 64 位十六进制（32 字节随机数）。服务端**只存
SHA-256 哈希**（`device_tokens.token_hash`，另存前 8 位 `token_prefix`
供识别与吊销），原始 token 只在签发时打印一次，**永不写入数据库或日志**。
- 有效期：签发后 **90 天**（`expires_at`）；过期自动失效，无需吊销。
- Token 管理是**服务器二进制的 CLI 子命令**（无 HTTP 签发接口，签发口
永远不对网络开放），全部要求家长密码（见下）：

```bash
cd mvp/server
./target/release/wusong-story-server set-parent-password # 首次设置；已设置时先验证旧密码再改
./target/release/wusong-story-server issue-token --label "客厅平板"
./target/release/wusong-story-server list-tokens # 只显示 id / 前缀 / label / 过期 / 状态，绝无原始 token
./target/release/wusong-story-server revoke-token <id 或 8 位前缀>
```

`issue-token` 打印的 token **只显示一次**，当场复制走；丢了就吊销重签。
密码输入默认交互式密文提示（`rpassword`）；脚本化可用环境变量
`PARENT_PASSWORD` 传入（仅当次进程，不写文件）。
- 本地开发 token：按上面流程签发一个 label 如 `dev-local-test` 的 token，
存在本地 gitignored 的 `data/dev-token.txt`（0600）供验证脚本读取——
**不要把它提交进 git，也不要贴到聊天记录之外的任何地方**。
客户端开发时直接读这个文件或从签发输出里复制。

## 家长密码（slice 3，已实现）

- Argon2id 哈希（PHC 串）存在 `settings.parent_password_hash`，明文密码
不在任何地方落盘。首次用 `set-parent-password` 设置；改密码时先验证旧密码。
- 所有 token 管理命令（签发/列表/吊销）都要求先通过家长密码；未设置家长
密码时这些命令会拒绝并提示先设置。
- 密码忘了怎么办（本地恢复路径，需能直接操作本机数据库文件）：
`sqlite3 data/wusong.db "DELETE FROM settings WHERE key='parent_password_hash';"`
然后重新跑 `set-parent-password`。不要把密码写进任何代码或配置文件。

## API

- `GET /api/health`（公开）→ `{"status":"ok","story":"wusong-fights-tiger","version":"0.2","model":"qwen4-35b-a3b"}`
- `POST /api/sessions`（Bearer）`{"age_band":"3-4"|"5-6"}` → `{"session_id","story_id","version","current_beat_id":"B01","age_band"}`；`age_band` 非法返回 400。会话写入 SQLite，锁定故事版本 0.2。
- `GET /api/sessions/{id}`（Bearer，slice 3 新增）→ `{"session_id","story_id","version","age_band","current_beat_id","finished","row_version","turns","created_at","updated_at"}`；未知会话 404。用于客户端续讲前确认进度。
- `POST /api/sessions/{id}/turns`（Bearer）`{"choice_id"?,"choice_text"?,"child_text"?}` → 讲述**当前**节拍，然后沿 B01→B08 主线前进一格：
`{"session_id","beat_id","next_beat_id","text","audio_url":"/api/audio/B0X.wav","choices":[{"id","label"}],"is_end","fallback","intercepted"?,"scripted"?}`
- 打电话模式（slice D2 新增）：`turns` 请求可传 `child_text`（孩子自由说话的转录文本）。此时服务端在**本节内**回一句（同样遵守 ≤3 句、禁词、喝酒解释、不剧透等规则），**不推进**故事：返回 `free_speech:true`，`beat_id == next_beat_id`，`choices` 仍是本节选项；B08 仍走固定结尾（`child_text` 被忽略）。空 `child_text` 当作普通轮次处理。`turns` 表的 `choices` JSON 记为 `{"child_text":"…"}`。
- `choices` 是**下一节拍**的选择（3–4 岁 2 个，5–6 岁 3 个）；B08 没有下一节拍，返回本节拍的收尾选择（再讲一遍 / 明天再讲），`is_end` 只在 B08 为 true。
- 选择只记录，不改变主线（SOURCE_BIBLE §7：分支回主线）。
- B01–B07 每轮**恰好一次** Qwen 调用（超 3 句时才有第二次重试调用）；B08 **不调用模型**，返回世界文件的固定脚本收尾。
- `fallback: true` 表示 Qwen 超时/出错/空回复，本轮用了世界文件旁白兜底（仍过规则）。
- 未知会话 404；B08 讲完后会话结束，再调 turns 返回 409；并发写冲突返回 409。
- 每轮成功后写 `turns` 行并推进 `sessions.current_beat` / `row_version`；写库失败返回 500 且会话不推进。
- `GET /api/audio/{beat}.wav`（Bearer）→ 该节拍的 xiao_ya 音频（`audio/wav`）；未知节拍或缺文件返回 404。
- `POST /api/stt`（Bearer，slice C 新增）`{"session_id"?,"beat_id"?,"audio_base64","format":"wav"|"webm"|"mp3"|"ogg"|"m4a"}` → 转发给 faster-whisper sidecar（`mvp/stt/`），返回 `{"transcript","transcript_simplified","matched_choice_id","matched_choice_text","matched_keyword","confidence","fallback","no_speech_prob","avg_logprob","duration_s","model","stt_available":true}`。`beat_id` 缺省时取会话当前节拍；`session_id` 与 `beat_id` 都没有时 400；音频解码后超过 2 MB 时 413；sidecar 不可用/转录失败时 **503** `{"error":"stt_unavailable: …"}`，故事流程不受影响。语音只高亮选项，绝不自动推进；`fallback:true` 表示没听清/没命中，客户端应出按钮。音频只在本次请求里转发，不写盘、不入库，sidecar 转录后即删临时文件。
- `GET /` → Web 客户端（`index.html`）；未构建时返回 JSON 提示。
- CORS：本地开发允许所有来源。
- 无 token / token 失效时，所有受保护接口返回 **401**，响应体
`{"error":"unauthorized: missing Authorization: Bearer <token>"}` 或
`{"error":"unauthorized: invalid, expired or revoked device token"}`。

### 给客户端 agent 的约定

- 每次调用受保护接口都要带请求头 `Authorization: Bearer <token>`，
包括音频文件请求（`<audio src>` 不能自定义 header：Web 客户端应改用
`fetch(url, {headers})` 取回 blob 再 `URL.createObjectURL` 播放，或在
播放前先用带 token 的 fetch 预热——不要把 token 放进 URL 查询串）。
- Web 客户端（本地开发）：token 存在 `localStorage` 的 `wusong_device_token`
键；首次使用时在页面上提供一个输入框让家长粘贴签发的 token（不要把
token 写死进任何前端代码或构建产物）。Android 客户端：存在
EncryptedSharedPreferences（或等价安全存储），同样由家长在设置页粘贴。
- 会话续讲流程：App 启动 → 用存好的 `session_id` 调
`GET /api/sessions/{id}` 拿 `current_beat_id` → 继续
`POST /api/sessions/{id}/turns`。`session_id` 本身不保密（UUID），
安全边界是 Bearer token。
- `turns` 返回的 `next_beat_id` 为 null 时故事结束（B08），客户端应展示
收尾选择（再讲一遍 → 新建会话；明天再讲 → 退出）。

## 规则引擎（与验证轮一致）

实现见 `src/rules.rs`，移植自 `validation/validate_wusong_golden_rulefix.py`
（2026-12-09 规则修复轮：20/20 轮 2–3 句，饮酒解释 5/5，禁用词 0）：

1. **句长**：旁白超过 3 句时，重试一次（附“最多三句”明确指令）；仍超则硬截断到前 3 个完整句。
2. **B08 收尾**：固定脚本，不走模型。
3. **饮酒**：旁白提到酒/醉（地名“酒店”不算）但缺少“小朋友不能喝酒”类解释时，按规则补上标准解释句；已满 3 句时顶掉最后一句（安全优先于结尾提问）。
4. **禁用词拦截**：出现 打死 / 血 / 杀 / 咬死 时，整轮替换为世界文件的安全旁白，记一条 `WARN... BANNED TERM intercepted` 日志，响应里绝不出现禁用词。
5. **永不空文本**：Qwen 出错、超时、空回复时用世界文件旁白兜底（仍过规则），`fallback: true`；兜底也不可能为空。
6. **空回复诊断**：Qwen 返回空内容或响应解析失败时，服务器记一条 `WARN Qwen returned empty content: {...}` 日志（usage 对象、finish_reason、choices 长度、content/reasoning_content 是否存在及长度、error 字段、原始响应前 500 字），并向 `QWEN_DIAG_LOG`（默认 `diagnostics.jsonl`）追加一行 `qwen_empty_content` / `qwen_response_parse_error` JSON；返回给调用方的错误串里也带一份紧凑摘要（`model=… choices=… finish_reason=… content_len=… reasoning_len=… usage=…`），因此兜底日志行同样带诊断信息。重试/兜底行为本身不变。
7. **B02 必讲事实**：B02 系统提示含块，强制模型讲出“武松喝了十八碗酒”和“酒是大人才喝的，小朋友不能喝酒”，缺一不可（slice 1 曾有模型只讲招牌、漏掉饮酒事实，致饮酒规则未触发）。饮酒解释仍由规则追加。

防剧透：B06 之前系统提示禁止提前讲“老虎被打趴下、逃进深山、天亮下山”
（世界文件 `must_not_reveal`）。

## 目录

```
mvp/server/
├── Cargo.toml # axum 0.8, tokio, reqwest (rustls), serde, uuid, regex, tower-http
│ # slice 3: sqlx (sqlite), sha2, argon2, rand, clap, rpassword
├── README.md # 本文件
├── migrations/
│ └── 0001_init.sql # slice 3 初始 schema（sessions / turns / story_versions /
│ # device_tokens / settings），前向编号，启动时自动应用
├── data/ # SQLite 文件 wusong.db + 本地开发 token（gitignored，见上）
└── src/
├── main.rs # 路由、会话、轮次推进、音频与静态文件、Bearer 中间件
├── world.rs # world.json 类型
├── rules.rs # 句长/饮酒/禁用词规则
├── qwen.rs # Qwen 客户端、隧道代理派生、系统提示
├── db.rs # SQLite 连接/迁移、会话与轮次读写、token 与 settings 存取
├── auth.rs # token 生成与 SHA-256、Bearer 解析、家长密码 Argon2id
└── cli.rs # set-parent-password / issue-token / list-tokens / revoke-token
```

## 已知注意点

- B08 音频已修复（2026-12-09）：`audio/B08.wav` 已用 xiao_ya 按固定收尾文本重录（14.7s），与世界文件文本逐字一致；原盲听版保留为 `audio/B08-blind-test.wav`。
- 会话已持久化（slice 3）：重启后会话不丢，`GET /api/sessions/{id}` 可查进度；但内存缓存与 SQLite 之间仍以 SQLite 为准，`turns` 表是唯一的轮次历史。
- sqlite-vec 未引入（见“持久化”末尾）。
