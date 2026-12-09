# MVP Slice 1 报告 — 武松打虎可玩的第一版

- 日期：2026-12-09
- 基线：架构 v1.6 已冻结；故事 SOURCE_BIBLE v0.2 已定稿；Qwen 默认端点 `http://100.72.217.1:18000/v1`，模型 `qwen4-35b-a3b`，温度 0.7 / top_p 0.8 / top_k 20，max_tokens 800，thinking ON
- 结论：**Web 端一整集 B01–B08 已跑通**（服务器 + 网页客户端 + 内容包），Android/Flutter 是下一个 slice

## 建了什么

```
mvp/
├── SLICE-1-REPORT.md          # 本报告
├── e2e-20261209.jsonl         # 端到端实测日志（3–4 岁会话，全 8 轮）
├── content/
│   ├── world.json             # 武松打虎世界文件 v0.2（已锁定，8 节拍，含年龄分档选择）
│   ├── check_world.py         # 世界文件校验脚本（全部通过）
│   ├── README.md
│   └── audio/B01.wav … B08.wav   # Piper xiao_ya 旁白（B08 已按固定收尾重录，14.7s；原盲听版保留为 B08-blind-test.wav）
├── server/                    # Rust Axum + Tokio（wusong-story-server）
│   ├── Cargo.toml  src/main.rs  src/world.rs  src/rules.rs  src/qwen.rs
│   ├── README.md  verification-20261209.md
│   └── target/release/wusong-story-server   # 已编译的 release 二进制
└── clients/web/               # 静态 HTML + JS 客户端（index.html / app.js / styles.css）
    ├── README.md
    └── test/stub-server.py  test/verify-session.sh   # 仅供测试的桩与验证脚本
```

## 安装了什么

- Rust 工具链：rustup stable，cargo/rustc **1.100.1**，装在 `~/.cargo` / `~/.rustup`（标准位置）
- Flutter/Dart：**未装**（本 slice 不需要，Android slice 再装）
- Piper 声音复用验证轮的 `validation/tts/venv/`（xiao_ya 模型），B08 重录时用过；重录产生的 `g2pW` 缓存目录已从 `mvp/content/audio/` 清掉

## 启动方法

```bash
cd workspace/goals/ai-storytelling-for-3-6-year-olds-water-margin/mvp/server
export QWEN_API_KEY="<你的 Qwen API key>"   # 必填，只走环境变量，绝不写进文件
./target/release/wusong-story-server        # 监听 0.0.0.0:8080
# 浏览器打开 http://localhost:8080/
```

- 不设 `QWEN_API_KEY` 也能启动，每轮走世界文件兜底旁白（响应带 `fallback: true`）。
- 另见 `server/README.md`（全部环境变量）与 `clients/web/README.md`（单独用 `python3 -m http.server` 的方式）。

## 端到端验证（2026-12-09 11:07–11:08 CST，本人实测）

3–4 岁会话，全 8 轮，`e2e-20261209.jsonl`：

| 轮 | 节拍 | 耗时 | 句数 | 选择 | 备注 |
|---|---|---|---|---|---|
| 1 | B01 出发 | 6.11s | 3 | 2 |  live 模型 |
| 2 | B02 酒店喝酒 | 5.86s | 3 | 2 | 含“小朋友不能喝酒”解释 ✓ |
| 3 | B03 店家提醒 | 2.72s | 3* | 2 | *见下注 |
| 4 | B04 上山 | 4.43s | 3 | 2 | **fallback**（Qwen 返回空内容，见下） |
| 5 | B05 老虎来了 | 4.20s | 3 | 2 | live 模型 |
| 6 | B06 打趴老虎 | 4.97s | 3 | 2 | live 模型 |
| 7 | B07 天亮下山 | 3.43s | 3 | 2 | live 模型 |
| 8 | B08 结尾点题 | 0.00s | 3 | 2 | **固定脚本，不调模型**，`is_end: true` |

- **句长**：服务器计数每轮 3 句，全部合规。注：我自己的校验脚本把 B03 数成 4 句，是因为引号残留 `”` 被当成一句（验证轮已知的计数器小毛病 #5，服务器计数器已修，3 句为准）。
- **禁用词**：打死 / 血 / 杀 / 咬死，8 轮 **0 命中**。
- **饮酒解释**：提到酒的轮次（B02、B04、B08）**3/3 都有解释**；B04 是兜底旁白 + 规则补的解释句。
- **剧透**：B06 之前无“打趴下/逃进深山”提前泄露（B01–B05 文本实测无）。
- **音频**：8 条 `/api/audio/B0X.wav` 全部 200，`audio/wav`，B01 401KB … B08 648KB（新录）。
- **会话结束**：第 9 轮返回 **409**，符合设计。
- **网页**：`GET /` 200（4119B HTML），`app.js` / `styles.css` 均 200；网页客户端另用测试桩全量验证过（`clients/web/test/verify-session.sh` 全部通过），但**真实浏览器里点一遍**（自动播放、语音辅助按钮）尚未人工验证。
- **Key 卫生**：`grep` 全量核查，`mvp/` 下无任何文件含 API key（key 只通过 exec 环境变量传入测试进程）。

## 发现的问题（已如实记录）

1. **延迟超 2 秒目标**：模型轮次 2.7–6.1s，p50 约 4.4s。原因与验证轮一致：thinking ON + 约 2/3 轮次触发重试（两次模型调用）。这是 fei 已知的“思考开着 vs 2 秒目标”冲突，本 slice 未改。
2. **B04 一次 Qwen 空回复**：服务器日志 `Qwen returned empty content`，走世界文件兜底旁白，响应 `fallback: true`，故事未中断。这是验证轮第 17 轮同款问题（重试返回空内容、无诊断），服务器已兜底，但根因（Strata 空回复）未定位。
3. **B02 模型旁白有一次漏掉饮酒事实**：服务器 agent 的第二轮实测里，B02 模型只讲了招牌没提酒，饮酒规则因此没触发；兜底旁白始终带该事实。属提示词内容缺口，非服务器 bug，待提示词微调。
4. **饮酒解释可能近重复**：模型自己写了弱版解释时，规则会再补一句标准句（验证轮遗留 #4，未修）。
5. **截断可能丢结尾提问**：验证轮遗留 #3，未修。

## 还缺什么（MVP 验收未完成项）

- **Android / Flutter 客户端**：未建，是下一个 slice（本 slice 按任务要求先保 Web 跑通）。
- **SvelteKit + Tauri 壳**：Web 客户端现为最小静态 HTML+JS，v1.6 的 SvelteKit/Tauri 壳待后续 slice 替换。
- **持久化**：会话只存内存，重启丢失；SQLite + sqlite-vec、设备 token、家长密码等 v1.6 后端项未做。
- **语音**：网页只有 SpeechRecognition 辅助占位（命中只高亮、不自动推进），未接 faster-whisper 服务端 STT；按已定决策语音是辅助档，按钮为主。
- **TTS**：旁白为离线预生成音频；实时 TTS、CosyVoice 已跳过（fei 决定），ViiTorVoice-NAR 仅注册为候选（见 `validation/tts/viitor-voice-nar-candidate.md`），未采用。
- **CI / 打包**：GitHub CI、多形态部署（Docker/Cloudflare/二进制）未做；未建 GitHub 仓库、未推送任何代码（本地骨架而已）。

## 下一步建议

1. 下一个 slice：Flutter Android 客户端，对接同一套 `/api`，跑通一集。
2. 提示词微调：B02 强制出现饮酒事实；饮酒“已解释”判断放宽，消灭近重复。
3. 空回复诊断：Qwen 空内容时记 usage/finish_reason，定位 Strata 空回复根因。
