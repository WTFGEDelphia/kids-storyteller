# STT 基线验证（validation week 2, part 2/3）— 已完成 2026-12-09

## 结果

- **裁决：语音辅助。**规划基线原样（tiny + 字符关键词）意图命中率 **66.1%**
  （37/56），落在 v1.6 的 60–79% 档。
- small + 字符关键词 82.1%（刚过线，余量 2 句）；拼音容错关键词后 tiny
  83.9%、small 89.3%（+哨棒变体 92.9%）。
- 详见 `stt_results_summary.md`；全量数据见
  `stt_results_tiny_20261209T020937Z.json` /
  `stt_results_small_20261209T021234Z.json`。

## 过程记录（阻塞已解除）

- Hugging Face 访问审批 `7920735f` 已批准，tiny/small 模型均下载完成。
- av 19.0.2 与 faster-whisper 1.2.1 不兼容（`metadata_errors` TypeError），
  已降级到 av 15.1.0。
- Edge TTS 不可用（代理下 WebSocket 升级失败），改用 Google Translate TTS
  合成 56 条音频；**合成音，非真实儿童录音**，真实儿童验证集仍未满足。
