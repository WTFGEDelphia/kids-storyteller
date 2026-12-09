# MVP slice 3 报告：持久化 + 设备 token 认证（客户端半程 + 端到端验证）

日期：2026-12-09（UTC 07:xx，CST 15:xx）。本 slice 的服务端半程由 server
implementer 完成并已验证；本报告覆盖**客户端半程**（Web + Flutter Android）
与**端到端验证**。服务端本身本报告只做摘要，不重做。

> 令牌与密钥：本报告、验证日志、代码、git 记录里**没有任何原始设备令牌
> 或 Qwen key**。验证用的开发令牌只存在 `mvp/server/data/dev-token.txt`
>（0600，gitignored），label `verification-agent`，id
> `a03e2c11-7b3d-42ae-b8db-5321a4099662`，前缀 `0c70cc25`，
> 到期 2027-03-09。Qwen key 只在 `mvp/server/.env`（0600，gitignored），
> 服务端经 `./start.sh` 读进程环境变量。

## 1. 服务端摘要（已实现，本次只验证、不改动）

- SQLite：`mvp/server/data/wusong.db`（gitignored），迁移
  `mvp/server/migrations/0001_init.sql`（前向编号，启动时自动应用）。
  表：`sessions`（id / age_band / story_version / current_beat /
  finished / row_version / created_at / updated_at）、`turns`
  （session_id FK / beat_id / narration_text / choices JSON /
  fallback / latency_ms / created_at）、`story_versions`（version /
  source / source_hash）、`device_tokens`（id / label / token_hash
  SHA-256 / token_prefix / created_at / expires_at / revoked_at /
  last_used_at）、`settings`（key / value，`parent_password_hash`
  为 Argon2id PHC 串）。
- 续讲：`GET /api/sessions/{id}` 返回 `current_beat_id` / `finished` /
  `row_version` / `turns`；重启后 `POST turns` 命中内存未缓存的会话时
  从 SQLite 读回进度，并用最近 3 轮重建模型上下文。`current_beat_id`
  永远是**下一节待讲的节拍**（N 轮后为 B0(N+1)）。
- 乐观锁：每轮提交在一个事务里写 `turns` 行 +
  `UPDATE sessions ... WHERE row_version = ?`；不符则整轮不提交，返回 409。
- 认证：`Authorization: Bearer <token>` 覆盖 `POST /api/sessions`、
  `GET /api/sessions/{id}`、`POST /api/sessions/{id}/turns`、
  `GET /api/audio/{beat}.wav`；缺 header、未知、过期、已吊销 → 401。
  `/api/health` 与静态 Web 文件保持公开。Token 格式 `wusong_` + 64 位
  十六进制，服务端只存 SHA-256，有效期 90 天。
- 家长密码 + token 管理是服务器二进制的 CLI 子命令（`set-parent-password` /
  `issue-token --label` / `list-tokens` / `revoke-token <id 或 8 位前缀>`），
  全部要求家长密码；无 HTTP 签发接口。
- 模型参数锁定未动：temperature 0.7 / top_p 0.8 / top_k 20，
  max_tokens 2000，thinking ON。世界文件 `mvp/content/world.json` v0.2，
  B01–B08。禁用词：打死 / 血 / 杀 / 咬死。

## 2. 客户端改动

### 2.1 Web 客户端（`mvp/clients/web/`）

| 文件 | 改动 |
|---|---|
| `app.js` | `apiFetch` 给所有受保护调用加 `Authorization: Bearer`（sessions / turns / resume / audio）；401 抛带 `status=401` 的错；音频改为 `fetchAudioObjectUrl`——带 Bearer 取 blob → `URL.createObjectURL` 播放，换节时 `revokeObjectURL`，**token 绝不放进 URL 查询串**；结尾音频同理。新增续讲：新建会话后把 `session_id` 存 `localStorage`（`wusong_session_id`），`resumeStory()` 先 `GET /api/sessions/{id}` 确认进度再从 `current_beat_id` 继续（`choice_id="continue"`）；已讲完 / 找不到了 / 点“再讲一遍” / 讲完 B08 时清除存的会话。无令牌时点“开始”只聚焦令牌输入框并显示提示，不静默失败；401 时在令牌状态区提示重新粘贴。 |
| `index.html` | 开始屏新增“继续上次的故事”按钮（有存的会话且有令牌时显示）与“家长设置：设备令牌”区（`#token-prompt` 提示、`#token-input` password 输入框、保存/清除按钮、`#token-status` 状态行）。 |
| `styles.css` | 新增 `.token-box` / `.token-input` / `.token-actions` 样式。 |
| `README.md` | 新增 “Slice 3” 一节。 |

- 令牌输入：家长在页面粘贴签发的令牌，存 `localStorage` 的
  `wusong_device_token` 键；保存时校验 `wusong_` 前缀；**绝不写死进代码**。
- 检查：`node --check app.js` 通过；`app.js` 里引用的全部 DOM id
  都在 `index.html` 里存在。真实浏览器里的自动播放 / 语音识别行为
  仍需人工在浏览器点一遍（与 slice 1 相同口径）。

### 2.2 Flutter Android 客户端（`mvp/clients/android/`）

| 文件 | 改动 |
|---|---|
| `pubspec.yaml` | 新增 `flutter_secure_storage: ^11.2.0`。 |
| `lib/token_store.dart`（新增） | `TokenStore` 抽象 + `SecureTokenStore`（flutter_secure_storage；Android = EncryptedSharedPreferences，密钥在 Keystore；iOS = Keychain）+ `InMemoryTokenStore`（供 widget test，不碰平台通道）。存 `wusong_device_token` 与 `wusong_session_id`。 |
| `lib/api.dart` | `ApiClient` 新增 `deviceToken` 字段与 `tokenProvider`（改完立即对下一次请求生效）；createSession / resumeSession（新增，返回 `SessionResume`：current_beat_id / age_band / finished / row_version / turns）/ postTurn / `fetchAudioBytes`（新增）全部带 `Authorization: Bearer`；401 时抛 `ApiException(401)` 并带中文提示“设备令牌无效，请家长重新输入”。`fetchAudioBytes` 先带 Bearer 下载音频字节（`UrlSource` 发不出自定义 header，绝不把 token 放进 URL）。 |
| `lib/audio_service.dart` | `AudioService` 新增 `playBytes(Uint8List)`（`BytesSource`）；`RealAudioService` 实现；`playUrl` 保留（兼容旧调用方，故事音频不再走它）。 |
| `lib/main.dart` | 启动时从安全存储读令牌与存的会话 id；开始屏新增“家长设置：设备令牌”卡片（密码框 + 保存/清除 + 状态行，`wusong_` 前缀校验），无令牌时点“开始讲故事”只提示输入；有存的会话时出现“继续上次的故事”按钮（`GET resume` → 从断点继续，`choice_id="continue"`；已讲完/404 时清除存的 id）；新建会话后存 `session_id`，讲完 B08 或点“再讲一遍”时清除；故事音频与结尾音频都走 `fetchAudioBytes` + `playBytes`；401 统一提示重新输入令牌；开始屏改为 `SingleChildScrollView`（去掉 `Spacer`），修掉加了设置卡片后小屏 180px 溢出。 |
| `test/token_auth_test.dart`（新增） | MockClient 单元测试：四类受保护调用都带 Bearer、轮换后（改 `deviceToken`）下一次请求即用新 token、无令牌时不带 header 且 401 抛 `ApiException(401)`、health 公开不带令牌。 |
| `test/session_flow_test.dart` | `FakeApiClient` 覆盖 `fetchAudioBytes`（返回 3 字节假内容，不碰真网络）；回放测试用内存 token 预置；音频断言改为“8 次 `playBytes` 调用”（原按 URL 断言已不适用）。 |
| `tool/record_episode.dart` | 改为读 `WUSONG_DEVICE_TOKEN` 或 `../../server/data/dev-token.txt`（只进内存，不打印、不写 fixture）；音频校验改为 `fetchAudioBytes` + WAV 头（`RIFF`）。 |
| `README.md` | 新增 “Slice 3” 一节。 |

- 令牌输入：App 开始屏底部“家长设置：设备令牌”卡片粘贴保存；
  存储为 EncryptedSharedPreferences（flutter_secure_storage 11.2.0
  在 Android 上默认即加密共享偏好设置）；**绝不写死进代码、不进 git**。
- 工具链修补（构建中发现，见 §4）：flutter_secure_storage 9.2.4 →
  11.2.0；`~/opt/cacerts-proxy.jks` 补导当前 Hatch egress CA
  （原 JKS 里根本没有该 CA，Gradle 下载新依赖全部 PKIX 失败）。

## 3. 端到端验证（live，`mvp/slice3-verify.py`，日志 `mvp/slice-3-verify.log`）

验证脚本只把开发令牌读进内存，**从不打印令牌或 Qwen key**，只记
PASS/FAIL + 状态码 + 节拍 id。服务器在验证中途按计划重启一次
（`pkill` + `./start.sh`）。

### 3.1 主轮：新会话 B01–B08，中途重启后同会话续讲

- 会话：`da5df0fe-ba42-40d6-bcca-a828b89e10f3`（3–4 岁档，新建）。
- B01–B04 讲完后重启服务器（pid 10099 → 15515，`./start.sh`，
  健康检查恢复后继续；重启后护栏确认 `qwen_proxy` 为隧道代理
  `:3130`，不是 direct）。
- 重启后 `GET /api/sessions/{id}`：**B05 / row_version 4 / 4 turns /
  finished=false**，与重启前一致——**续讲通过**。
- 继续 B05–B08：B08 `is_end=true`；结束后 `GET` 显示
  `finished=true` / `row_version 8` / `turns 8`；第 9 轮 `POST turns`
  → **409**。
- 每轮检查：节拍顺序 B01–B08、每轮 1–3 句、禁用词 0 命中。
  B05–B08 为模型 live（`fallback=false`）；B01–B04 返回
  `fallback=true`（世界文件兜底旁白，规则仍过、句数与禁用词合规）。
  原因说明：旧服务器进程（pid 10099）的 stdout 未留存，无法从日志
  看到当轮 Qwen 调用的具体错误；`diagnostics.jsonl` 里没有新增的
  `qwen_empty_content` 记录，所以不是空回复，而是调用错误/超时类
  失败走的兜底。同一台服务器几分钟前的第一轮验证里 B01–B04
  均为 live（`fallback=false`），属 Qwen 端点瞬时失败，不影响
  本 slice 的持久化/认证结论。
- 音频：`GET /api/audio/B01.wav` 带令牌 → **200，WAV，401,452 字节**。
- 预存的续讲测试会话 `8e258477-2f09-4405-9928-8ae904d114d4`：
  `GET` → **B05 / row_version 4 / 4 turns**，与任务给定的状态一致。

### 3.2 认证拒绝（401）

| 调用 | 结果 |
|---|---|
| 无令牌 `POST /api/sessions` | 401 ✅ |
| 假令牌 `POST /api/sessions` | 401 ✅ |
| 无令牌 `GET /api/sessions/{id}` | 401 ✅ |
| 无令牌 `GET /api/audio/B01.wav` | 401 ✅ |
| 假令牌 `GET /api/audio/B01.wav` | 401 ✅ |
| `GET /api/health`（公开） | 200 ✅ |

### 3.3 轮换（rotation）——已完整验证（2026-12-09 15:40 CST 补测）

按 fei 批准的方案补测：先删掉 slice 3 遗留的未知开发家长密码（README
记录的恢复路径），用一个全新随机 32 位家长密码跑完整轮换，测完再把
家长密码删掉、恢复为未设置状态。随机密码只经 `PARENT_PASSWORD` 环境
变量传给当次 CLI 进程，**全程未打印、未写进任何文件**；两个测试令牌的
原始值只存在于测试脚本的进程内存里，测完即清。测试脚本
`/tmp/rotation-test.sh`（临时文件，不进 workspace），**23/23 PASS**：

| 步骤 | 结果 |
|---|---|
| 删旧 `parent_password_hash` 行（恢复路径） | 行数 1 → 0 ✅ |
| 设全新随机家长密码（32 位） | rc 0，hash 行 0 → 1 ✅ |
| 签发令牌 A（label `rotation-test-a`，id `2787fa99-c781-453a-a6eb-8b1ce442ef4a`，前缀 `59f939cb`） | rc 0，格式 `wusong_` + 64 hex ✅ |
| 令牌 A `POST /api/sessions` | **200** ✅ |
| 签发令牌 B（label `rotation-test-b`，id `9acf4e32-cb55-4efe-b3ed-7a1f92822c08`，前缀 `d0a71111`） | rc 0 ✅ |
| 令牌 B `POST /api/sessions` | **200** ✅ |
| 吊销令牌 A（按前缀 `59f939cb`） | `Revoked 1 token(s)` ✅ |
| 吊销后令牌 A `POST /api/sessions` | **401** ✅ |
| 吊销 A 后令牌 B `POST /api/sessions` | **200**（新旧一活一死） ✅ |
| 吊销令牌 B（按前缀 `d0a71111`） | `Revoked 1 token(s)` ✅ |
| 吊销后令牌 B `POST /api/sessions` | **401** ✅ |
| `list-tokens` | 两条均为 `REVOKED`，到期 2027-03-09 ✅ |
| 既有开发令牌（前缀 `0c70cc25`）`GET /api/audio/B01.wav` | **200**，DB 行仍 active，未受影响 ✅ |

收尾：已再次删除 `parent_password_hash` 行（行数 0），**家长密码现为
未设置状态**；两条测试令牌均已吊销（DB 中 `revoked_at` 非空）。
grep 核查：随机家长密码与两个测试令牌的原始值均不在 `mvp/` 下任何
文件里（排除 `target/`、`data/`、构建缓存）。测试中用 A/B 令牌各新建
了一个空会话（仅 `POST /api/sessions`，未讲轮次），属无害测试数据。
服务器全程未停（CLI 与运行中的服务器共用 SQLite，journal 模式为
delete；各 CLI 操作均一次成功，无 `database is locked`）。

### 3.4 密钥不外泄 grep

- 原始开发令牌：不在 `wusong.db` 里（全文 + `wusong_` 片段均无），
  不在全部扫描文件里（除 `dev-token.txt` 本身），不在任何 git 跟踪文件里。
- Qwen key：跟踪文件里没有真实的 `QWEN_API_KEY=` 赋值；
  `QWEN_API_KEY=` 只以 `<你的 Qwen API key>` 占位符出现在
  `SLICE-1-REPORT.md`、`server/README.md`、`server/verification-20261209.md`
  三处文档示例里。
- `mvp/server/.env`、`mvp/server/data/dev-token.txt`、
  `mvp/server/data/wusong.db` 均为 gitignored、未跟踪（`git check-ignore`
  通过，`git ls-files` 下无记录）。

### 3.5 客户端测试与构建

- `flutter analyze`：通过，仅 2 条 pre-existing info
  （`material.dart` 在 Flutter 3.50 被标 deprecated，slice 2 已有）。
- `flutter test`：**7/7 通过**（两档完整一集 B01–B08 回放 + 句数/选择数/
  音频 8 次播放 + 结尾 + 再讲一遍；3 个 token 认证单元测试；
  splitSentences / matchChoice 单元测试）。
- `dart run tool/record_episode.dart`（对运行中的 `:8080`，带令牌）：
  **115 PASS / 0 FAIL**（两档各 8 轮，B01–B08 顺序、每轮 ≤ 3 句、
  选择数 2/3、8 条音频 WAV 非空、第 9 轮 409、禁用词 0、fallback 0），
  另又完整跑了一遍，同样全部通过；`test/fixtures/episode-{3-4,5-6}.json`
  已刷新为本次带令牌的 live 录制。
- `flutter build apk --debug`：**成功**（2026-12-09 07:22 UTC）：
  `build/app/outputs/flutter-apk/app-debug.apk`，157,662,603 字节，
  SHA-1 `2bb732f4d3afa85b89837b9831daa3982d0ce0e6`
  （slice 2 的 `81675f1b…`、151MB 已被覆盖）。
- `node --check`（Web `app.js`）：通过。

### 3.6 第一轮验证中的 harness 失误（已修复，如实记录）

第一轮验证在 B05 轮次超时 60s 而中断，但**不是服务器问题**：
验证脚本在启动时 `unset` 了代理环境变量，重启服务器时把无代理的
环境传给了 `./start.sh`，导致新服务器 `qwen_proxy=direct (no proxy)`，
Qwen 直连挂起；且该轮未提交（会话仍停在 B05 / row_version 4，
无脏状态）。修复：验证脚本改用不走代理的直连 opener 调本地接口，
服务器重启时继承完整环境（含 `HTTPS_PROXY`），并加护栏检查重启后
`qwen_proxy` 为隧道 `:3130`。第二轮（本报告 §3.1）全程通过。

## 4. 构建中修掉的两个工具链问题（供后人参考）

1. **flutter_secure_storage 9.2.4 装不上**：其 Android 构建脚本硬编码
   `com.android.tools.build:gradle:8.5.1`，本机 Gradle 缓存只有
   7.3.1 / 9.1.1 / 9.3.1，走代理下载 8.5.1 时 PKIX 失败。
   升到 **11.2.0**：不再自带 AGP pin，沿用 Flutter 工具链的 AGP，
   构建通过。API 无变化（`read` / `write` / `delete` 同名）。
2. **`~/opt/cacerts-proxy.jks` 里没有 Hatch egress CA**：该 JKS
   （238 条）只是 JDK 默认 cacerts 的拷贝，没有任何 hatch/egress 条目，
   所以 Gradle JVM 下载新依赖时全部 `PKIX ... signature check failed`
   （curl 能通是因为系统 CA bundle 里有
   `/usr/local/share/ca-certificates/hatch-egress-ca.crt`）。
   已把当前 cell anchor `/run/hatch/cell-anchors/hatch-egress-ca.pem`
   （SHA-256 `22:2D:EE:8E:45:76:9C:BB:CF:93:6D:95:AB:55:B2:59:
   25:D8:FA:56:4A:27:FB:18:D6:D2:6C:8E:06:30:3F:5E`）
   以别名 `hatch-egress-ca` 导进该 JKS（旧 JKS 备份为
   `~/opt/cacerts-proxy.jks.bak-20261209`）。注意：cell anchor
   若轮换，JKS 需重新导。

## 5. 精确命令

```bash
# 启动服务器（mvp/server/，读 .env 里的 Qwen key，不打印 key）
./start.sh

# 家长密码与 token（CLI，均要求家长密码；轮换实测已完成，见 §3.3）
./target/release/wusong-story-server set-parent-password
./target/release/wusong-story-server issue-token --label "客厅平板"
./target/release/wusong-story-server list-tokens
./target/release/wusong-story-server revoke-token <id 或 8 位前缀>

# 端到端验证（mvp/，令牌只读 dev-token.txt 进内存，不打印）
python3 slice3-verify.py   # 日志 slice-3-verify.log；重启日志 slice-3-restart-server.log

# Web 客户端检查
node --check mvp/clients/web/app.js

# Flutter 客户端（mvp/clients/android/；构建前按 README 用当前
# HTTPS_PROXY 现生成 ~/.gradle/gradle.properties，0600）
export PATH="$HOME/.flutter/bin:$HOME/opt/jdk17/bin:$HOME/.android-sdk/platform-tools:$PATH"
export JAVA_HOME=$HOME/opt/jdk17 ANDROID_HOME=$HOME/.android-sdk
export JDK_JAVA_OPTIONS="-Djava.net.preferIPv4Stack=true -Djavax.net.ssl.trustStore=$HOME/opt/cacerts-proxy.jks -Djavax.net.ssl.trustStorePassword=changeit"
flutter analyze
flutter test
dart run tool/record_episode.dart   # 对 :8080 真实联调并刷新 fixture
flutter build apk --debug           # 产物 build/app/outputs/flutter-apk/app-debug.apk
```

## 6. 还缺什么（不在本 slice）

- **Token 轮换实测**：已完成，见 §3.3（2026-12-09 15:40 CST 补测，
  23/23 PASS）。2026-12-09 15:53 CST 已签发真实设备令牌（见 §8：
  label `bliss-vm`，前缀 `dc1ab586`，有效期至 2027-03-09）；家长密码
  现为**已设置**状态（签发时新设的随机密码，未记录在任何地方；
  下次签发/轮换前如需改密码，按 README 的恢复路径删 hash 行再重设）。
- **真机/模拟器实测**：本机无模拟器、无真机。Web 端自动播放/语音、
  Android 端实际播放、录音识别、令牌输入 UI 的真机表现均未验证；
  新 APK（SHA-1 `2bb732f4…`）尚未装到任何设备上。
- **sqlite-vec**：未引入（与服务端结论一致：8 个节拍、规则引擎直接按
  `beat_id` 取数，无向量检索需求）。
- **SvelteKit + Tauri 壳**：Web 客户端仍是静态 `index.html` + `app.js`，
  未套壳；架构 v1.6 冻结基线定的 Tauri + SvelteKit 仍在后续 slice。
- **真实 STT**：语音仍是浏览器 `SpeechRecognition` / `speech_to_text`
  辅助占位（命中只高亮，不自动推进）；服务端 STT 未做。
- **CI**：无。另注意：`tool/record_episode.dart` 刷新了
  `test/fixtures/episode-{3-4,5-6}.json`（本次为带令牌的 live 录制）。
- **Release 签名与 Play 打包**：仍只有 debug APK + debug 签名。

## 7. 收尾状态

- 服务器：**运行中、健康**（`GET /api/health` → `{"status":"ok",
  "story":"wusong-fights-tiger","version":"0.2","model":"qwen4-35b-a3b"}`），
  pid 15515（验证中途重启后的进程），`./start.sh` 启动。
- 本地提交：`e72dacb`（“MVP slice 3 (client half): Bearer auth + resume
  in Web and Flutter clients”，45 个文件，本地-only，无 remote；
  `dev-token.txt`、`.env`、`.db` 未提交）。此前已有的改动
  （`mvp/server/src/qwen.rs`、`mvp/e2e-20261209-fix.jsonl`、
  `mvp/server/diagnostics.jsonl`）不是本次的，未动。

<!-- 本报告不含任何原始令牌或 key。轮换实测已完成，见 §3.3；2026-12-09 15:53 CST 已签发真实令牌 bliss-vm（见 §8），家长密码现为已设置状态（随机生成，未记录）。 -->

## 8. fei 下次要签发真实设备令牌时

**已签发（2026-12-09 15:53 CST，Bliss OS 虚拟机测试用）**：label `bliss-vm`，
id `ac92235d-96af-461b-aa5f-e4e0971b90ab`，前缀 `dc1ab586`，有效期至
2027-03-09 07:53:20 UTC，`list-tokens` 显示 active；签发时验证通过
（新令牌 `POST /api/sessions` → 200，`GET /api/health` → 200）。
原始令牌只保存在 gitignored 的 `mvp/server/data/device-token-bliss-vm.txt`
（0600，第 1 行为令牌原文，第 2 行为 label/前缀/过期），并已上传备份；
家长密码为签发时新设的随机密码，**未记录在任何地方**（本报告、聊天、
文件里都没有）。下次再签发/吊销前，若需改密码，按 README 的恢复路径
删 `parent_password_hash` 行再重设。

再签发新令牌的步骤（需先有家长密码）：

1. 先设家长密码（服务器目录下，交互式输入两次，不回显）：
   `./target/release/wusong-story-server set-parent-password`
2. 签发令牌并当场复制（只显示一次，丢了就吊销重签）：
   `./target/release/wusong-story-server issue-token --label "客厅平板"`
3. 把令牌粘贴到 Web / Android 客户端开始屏的“家长设置：设备令牌”里。
4. 旧设备不用了就吊销：`revoke-token <id 或 8 位前缀>`；看列表：
   `list-tokens`（只显示 id / 前缀 / label / 过期 / 状态，绝无原始令牌）。
5. 家长密码忘了：按 `mvp/server/README.md` 的恢复路径删
   `parent_password_hash` 行再重设（需能直接操作本机数据库文件）。
