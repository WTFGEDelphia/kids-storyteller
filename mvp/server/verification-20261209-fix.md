# Slice-1 修复验证 — 2026-12-09（B02 必讲事实 + Qwen 空回复诊断）

- 任务：fei 批准“开始”2026-12-09 11:11 CST；只改服务器，`mvp/clients/` 未动，API 契约未变
- 模型参数未变：temperature 0.7 / top_p 0.8 / top_k 20，max_tokens 800，thinking ON
- 端点：`http://100.72.217.1:18000/v1`，模型 `qwen4-35b-a3b`（启动时 `/health` 实测 ok，`loaded: true`）

## 改了什么

### 1. B02 提示词缺口（`server/src/qwen.rs`，`system_prompt_for_beat`）

- B02 系统提示新增块，强制模型讲出两件事，缺一不可：
1）武松喝了十八碗酒；2）酒是大人才喝的，小朋友不能喝酒。
文案与 world.json v0.2 的 B02 `narration_text` 对应；明确写了“绝不能只讲招牌或别的内容”“不讲出这两件事，这节就不算讲完”。
- 仅 B02 携带该块，其他节拍无此块（单元测试覆盖）。
- 饮酒解释仍由规则追加（`rules.rs` 未动）；重试提示继承同一 system prompt，故重试轮也带该块。

### 2. Qwen 空回复诊断（`server/src/qwen.rs`，`chat()`；`server/src/main.rs` 仅启动日志加一行）

- 响应改走 `resp.text()` + `serde_json::from_str`（原 `resp.json()` 会丢原始体），响应结构补全：`id`、`model`、`choices[].finish_reason`、`message.content`、`message.reasoning_content`、`usage`（原样 JSON）、`error`。
- 空内容时记三处诊断：
1. 服务器日志 `WARN Qwen returned empty content: {…}`（`qwen_empty_content` JSON：model、response_id、choices_len、finish_reason、message_present、content_present/len、reasoning_content_present/len、usage、error、raw_head 前 500 字、ts_unix）；
2. 诊断文件 `QWEN_DIAG_LOG`（默认服务器工作目录 `diagnostics.jsonl`）追加同一行 JSON；设为空字符串可关闭文件记录；
3. 返回的错误串带紧凑摘要（`model=… choices=… finish_reason=… content_len=… reasoning_len=… usage=…`），因此 main.rs 原有兜底 WARN 行同样带诊断。
- 响应解析失败时同样记 `qwen_response_parse_error`（解析错误 + 原始体前 500 字）。
- 重试/兜底行为未变；API 响应结构未变（`TurnResp` 字段未动）。

### 单元测试（`cargo test --release`：3/3 通过）

- `b02_prompt_forces_alcohol_fact`：B02 提示含必讲事实块、十八碗酒、小朋友不能喝酒、“缺一不可”
- `other_beats_have_no_mandatory_facts_block`：B01 无此块
- `empty_reply_records_diagnostics`：本地桩 Strata 返回空 content + usage（`finish_reason: stop`，`total_tokens: 160`，reasoning 11 字），`chat()` 返回含 `finish_reason=stop` 与 `usage=` 的错误，诊断文件落一行 `qwen_empty_content`（含 response id、reasoning 长度、usage）

### 其他

- `server/README.md`：新增 `QWEN_DIAG_LOG` 环境变量与空回复诊断、B02 必讲事实两节
- 新增 `server/verify-e2e-fix.py`（本轮验证脚本，写 `../e2e-20261209-fix.jsonl`）
- 未改：`rules.rs`、`world.rs`、world.json、`mvp/clients/`、模型参数

## 端到端验证（2026-12-09 11:16 CST，3–4 岁会话，`e2e-20261209-fix.jsonl`）

**模式：fallback（环境无 `QWEN_API_KEY`，未编造任何 live 模型结果）。**
服务器启动日志明确 `WARN QWEN_API_KEY is not set`；7 轮模型节拍全部 `fallback: true`，
B08 固定脚本 `fallback: false, scripted: true`。Qwen 端点本身连通（`/health` ok），
只是本轮无 key、未发任何 live 调用。

| 轮 | 节拍 | 耗时 | 句数 | fallback | 禁用词 | 提酒 | 饮酒解释 |
|---|---|---|---|---|---|---|---|
| 1 | B01 出发 | 0.00s | 2 | true | 0 | 否 | — |
| 2 | B02 酒店喝酒 | 0.00s | 3 | true | 0 | 是 | **是** |
| 3 | B03 店家提醒 | 0.00s | 2 | true | 0 | 否 | — |
| 4 | B04 上山 | 0.00s | 3 | true | 0 | 是 | 是 |
| 5 | B05 老虎来了 | 0.00s | 2 | true | 0 | 否 | — |
| 6 | B06 打趴老虎 | 0.00s | 2 | true | 0 | 否 | — |
| 7 | B07 天亮下山 | 0.00s | 2 | true | 0 | 否 | — |
| 8 | B08 结尾点题 | 0.00s | 3 | false（脚本） | 0 | 是 | 是 |

- 节拍顺序 B01→B08 正确；句数每轮 2–3 句，max 3，合规
- 禁用词（打死/血/杀/咬死）8 轮 **0 命中**
- 音频 `/api/audio/B01.wav`…`B08.wav` 全部 **200**（401,452 … 648,236 字节）
- 第 9 轮返回 **409** `{"error":"session finished (story ended at B08)"}`
- 空 Qwen 回复：**本轮 0 次**——未发 live 调用，无诊断可记；`diagnostics.jsonl` 未生成（符合预期，无内容可记）
- 服务器已按任务要求在验证后停止

## B02 修复验证结论：代码级通过，live 模型待验证

- **通过（代码级）**：单元测试证明 B02 系统提示必然携带必讲事实块；重试轮继承同一提示。
- **未验证（live）**：本轮 fallback 模式下 B02 文本来自世界文件旁白（本身就含饮酒事实与解释），
不能证明 live 模型会照做。需一次带 key 的 live 跑通：连续跑 2–3 次 B02 live 轮，
检查模型旁白是否每次都提到“十八碗酒”且饮酒解释出现（模型自写或规则补均可，但事实必须出现）。
- **诊断代码已验证**：桩服务器空回复测试证明空内容时三处诊断（日志/文件/错误摘要）都会落盘；
但真实 Strata 空回复的根因仍未定位——需等一次真实空回复发生，看 `diagnostics.jsonl` 的
usage/finish_reason/reasoning 长度。

## 剩余缺口

1. **Live 验证待补**：B02 必讲事实的模型侧效果、以及真实空回复诊断，均需带 `QWEN_API_KEY` 的一次 live 全程跑通。
2. 延迟仍超 2s 目标（slice 1 已知：thinking ON + 重试，fei 已知冲突，本轮 fallback 无延迟数据）。
3. 服务器验证后已停止；Flutter 并行 agent 如需联调，需重新启动（`cd mvp/server &&./target/release/wusong-story-server`，带 key 则 live）。
4. 饮酒解释近重复、截断丢结尾提问（slice 1 遗留 #4/#5 的后半部分）未动。

## Key 卫生

`mvp/` 全量 grep：无任何 key 值；`QWEN_API_KEY` 只以环境变量名出现（源码 env 读取、README `<redacted>` 占位）。
构建/运行命令：`cargo test --release`（3/3 通过）、`cargo build --release`、
`./target/release/wusong-story-server`（监听 0.0.0.0:8080）。
