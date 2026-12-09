# TTS 盲听对比总结 — Piper 三档声音 vs CosyVoice（缺席）

- 日期：2026-12-09；故事：武松打虎（SOURCE_BIBLE v0.2 §7，B01–B08）
- 结论先说：**本次不能定 narrator，也不能完成架构 v1.6 要求的 Piper vs CosyVoice 盲听**。
  没有人类听过任何片段；CosyVoice 在本机无法运行（见 §4）。
  但 Piper 一侧已完整就绪：三档中文声音 × 8 节拍 = 24 条音频，盲听文件已做好，
  只差一次人类试听即可出结论。

## 1. 本机环境实测

| 项目 | 结果 |
|---|---|
| GPU | 无（`nvidia-smi` 不存在） |
| CPU / 内存 | 4 核；检查时可用内存仅约 380 MB（总量 7.8 GB，swap 已用 465 MB） |
| 磁盘 | home 盘 149 GB 可用 |
| ffmpeg / ffprobe | 有（/usr/bin/ffmpeg） |
| Piper | 原本无；**已安装** `piper-tts`（pip，含 `[zh]` extra） |
| CosyVoice | 无；未安装（见 §4） |
| espeak-ng 二进制 | 无（Piper 自带 phonemizer 数据，不依赖系统 espeak-ng） |

## 2. 安装记录（Piper，可复现）

- 虚拟环境：`validation/tts/venv/`（约 423 MB），`pip install piper-tts` 后补装
  `piper-tts[zh]`（pinyin 声音需要 `g2pW` + `unicode_rbnf`；缺失时 chaowen/xiao_ya
  直接报错，见 generate-log.json 前 16 条失败记录）。
- 中文声音（全部来自 `rhasspy/piper-voices`，MD5 与官方 `voices.json` 逐个核对一致）：
  - `zh_CN-huayan-medium.onnx` 63,201,294 B，espeak 音素，22050 Hz
  - `zh_CN-chaowen-medium.onnx` 63,221,984 B，pinyin 音素，22050 Hz
  - `zh_CN-xiao_ya-medium.onnx` 63,221,984 B，pinyin 音素，22050 Hz
  - 注：官方中文声音共 4 档（另有 huayan-x_low 未下载，低音质，无必要）
- 声音模型目录：`validation/tts/voices/`（约 181 MB）

## 3. 实测的三个声音（文本完全相同，见 `lines-b01-b08.json`）

每节拍 2–3 句，取自 SOURCE_BIBLE v0.2 §7，避开禁用词（打死、血、死、杀、咬死）；
“喝酒”按 v0.2 本集例外保留，B02 紧跟解释句。24 条全部合成成功，
均为 22050 Hz 单声道 16-bit PCM WAV。

### 客观指标（`metrics.json`，机器测量，非听感）

| 声音 | 8 节拍总时长 | 平均语速 | 平均 RMS | 单条时长范围 | 合成速度 |
|---|---|---|---|---|---|
| piper-huayan | 65.9 s | **4.55 字/秒（最快）** | −16.0 dBFS | 7.2–11.7 s | 每条约 2–3 s |
| piper-chaowen | 88.9 s | 3.37 字/秒 | −16.6 dBFS | 9.0–15.5 s | 每条约 7–21 s |
| piper-xiao_ya | 83.5 s | 3.59 字/秒 | −17.1 dBFS | 9.0–14.2 s | 每条约 7–11 s |

| 节拍 | huayan | chaowen | xiao_ya | 字数 |
|---|---|---|---|---|
| B01 出发 | 7.23 s | 9.01 s | 9.10 s | 30 |
| B02 酒店喝酒 | 11.70 s | 15.48 s | 14.22 s | 54 |
| B03 店家提醒 | 7.52 s | 11.59 s | 10.17 s | 36 |
| B04 上山 | 8.87 s | 12.59 s | 11.22 s | 43 |
| B05 老虎来了 | 7.98 s | 11.02 s | 10.30 s | 37 |
| B06 打趴老虎 | 7.65 s | 9.61 s | 9.04 s | 33 |
| B07 天亮下山 | 7.34 s | 9.30 s | 9.17 s | 31 |
| B08 结尾点题 | 7.62 s | 10.31 s | 10.33 s | 36 |

### 客观发现（均未经过人耳验证）

1. **语速**：huayan 明显快于另两者（4.55 vs 3.4–3.6 字/秒），三档总时长差 23 秒。
   对 3–6 岁讲故事，慢速通常更友好——这是一个**倾向 chaowen/xiao_ya 的弱信号，
   不是结论**；语速是否合适、咬字是否清楚，必须人耳判断。
2. **响度一致**：三档 RMS 在 −14.7 至 −18.1 dBFS 之间，无爆音；
   峰值虽触及满刻度，但每条仅 2–3 个采样点（0.001–0.002%），属正常瞬态，不可听。
   盲听文件已再做响度归一化（−16 LUFS），三档音量差异已抹平。
3. **头尾静音**：pinyin 声音（chaowen/xiao_ya）原始输出带 0.2–0.38 s 前导静音，
   huayan 几乎为 0。盲听文件已用 ffmpeg 去除头尾静音，避免靠静音猜出声音。
4. **合成耗时**：pinyin 声音每条 7–21 s（BERT G2P 开销大），huayan 2–3 s。
   按架构，旁白是离线预生成，不影响运行时延迟；若将来要实时合成，huayan 更合适。
5. **音色/自然度/咬字准确性：无法从指标得出**——这是盲听要解决的问题。

## 4. CosyVoice 缺席的原因（实测 + 官方数据，非猜测）

- 本机**无 GPU**，检查时**可用内存仅约 380 MB**。
- CosyVoice2-0.5B 模型下载实测总量 **4.86 GB**（Hugging Face API 当日查询，
  其中 `llm.pt` 2.02 GB、`flow.pt` 0.45 GB；另含英文 Blank 模型约 0.99 GB），
  另需 PyTorch 等依赖数 GB；社区文档给出的运行要求为 **6–8 GB VRAM、GPU 推荐**，
  CPU 单独运行延迟显著增加。CosyVoice 官方 README 要求 Python 3.10 + conda + pynini，
  本机是 Python 3.12 且无 conda。
- 结论：在本机安装并跑通 CosyVoice **不可行**（内存/GPU/环境三项都不满足），
  因此**没有尝试安装**——装了也跑不起来，且 4.86 GB 下载 + torch 会挤占本就紧张的内存。
  如需补测 CosyVoice，应在有 GPU 的机器（如 seclead）或云 GPU 上跑，
  用同一份 `lines-b01-b08.json` 文本合成，再并入盲听集。

## 5. 推荐（当前能说的范围）

- **不能定 narrator**：没有人类听力结果，任何“选谁”都是编造。
  架构 v1.6 要求的 “Piper vs CosyVoice 盲听后定一个 narrator” **未完成**。
- **客观上的候选排序（仅供盲听时参考）**：若只看语速，chaowen ≈ xiao_ya > huayan
  （慢速更适合 3–6 岁）；但音色、自然度、咬字三项未知，盲听结果可能推翻排序。
- **不建议现在排除任何一档**：三档全部进入盲听（24 条已备好），
  听完再按评分表总评定夺。

## 6. 盲听怎么进行（已就绪）

- 盲听文件：`validation/tts/blind/N01–N24.wav`（匿名编号，顺序已打乱，
  已去头尾静音、响度归一化 −16 LUFS，22050 Hz 单声道）。
- 评分表：`validation/tts/blind/listening-sheet.md`（每节拍 3 条，4 个维度 1–5 分 + 总评）。
- 答案：`validation/tts/blind/mapping.json`（**听之前不要打开**）。
- 建议听众：fei（家长）先听；如可能，再让一个 3–6 岁孩子试听最喜欢的 2–3 条。
- 听完后：把评分表结果发回，即可定 narrator；如届时 CosyVoice 已在 GPU 机器上补测，
  可把 CosyVoice 的 8 条按同样流程编号加入同一轮盲听。

## 7. 文件清单

| 文件 | 说明 |
|---|---|
| `validation/tts/lines-b01-b08.json` | 盲听文本（B01–B08，2–3 句/节拍） |
| `validation/tts/audio/B0X-piper-{huayan,chaowen,xiao_ya}.wav` | 24 条原始合成音频（22050 Hz） |
| `validation/tts/blind/N01–N24.wav` | 24 条盲听音频（匿名、去静音、响度归一化） |
| `validation/tts/blind/mapping.json` | 盲听编号 → 原始文件对照（答案） |
| `validation/tts/blind/listening-sheet.md` | 盲听评分表 |
| `validation/tts/metrics.json` | 24 条客观指标（时长/语速/响度/静音） |
| `validation/tts/generate-log.json` | 合成日志（含前 16 条失败与修复记录） |
| `validation/tts/generate.py` / `analyze.py` | 合成 / 指标 + 盲听集生成脚本，可复现 |
| `validation/tts/voices/*.onnx(+.json)` | 三档 Piper 中文声音模型（MD5 已核对） |
| `validation/tts/venv/` | Piper 运行环境（`piper-tts[zh]`） |

## 8. 待办（validation week 2 剩余）

1. **人类盲听**：fei 按评分表听完 24 条，定 Piper 三档中的首选（或全否）。
2. **CosyVoice 补测**：在有 GPU 的机器上跑 CosyVoice2-0.5B（模型 4.86 GB，需 6–8 GB VRAM），
   同文本合成 8 条，编号并入盲听集，与 Piper 首选再比一轮。
3. **定 narrator 后**：按架构把选定声音写入配置，并复测一次完整 8 节拍连贯试听
   （单条好听 ≠ 整集连贯）。
