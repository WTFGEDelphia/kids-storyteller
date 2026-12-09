# TTS 候选登记：ViiTorVoice-NAR（留后续优化口子）

- 登记日期：2026-12-09
- 登记人决定：fei（“先登记候选，留后续优化的口子”）
- 状态：**候选，未采用**。MVP 旁白仍为 Piper xiao_ya，第二选择 chaowen；CosyVoice 补测已跳过。

## 候选是什么

- 原版：https://github.com/viitor-ai/viitor-voice-nar — 非自回归语音生成，零样本声音克隆、局部改词、情绪/副语言控制，首帧约 60ms，Apache 2.0，2026-06 发布，375 星，6 提交。
- 封装版：https://github.com/OpenTTSGroup/viitor-voice-nar-open-tts — OpenAI 兼容 `POST /v1/audio/speech`，单 CUDA 容器，模型约 11GB，24 星，1 提交。
- 官方报的数字（公司自报，未独立验证）：Seed-TTS 中文 WER 0.99%、英文 1.32%，英文说话人相似度 0.734。

## 可能的提升点

1. 克隆声音：5–15 秒授权参考音频可克隆讲故事者音色，不限于 Piper 固定三档。
2. 情绪控制：`<|emotion-happy|>` 等标签 + CFG，可做起伏、笑声等副语言。
3. 局部改词：只重生成改动片段，周围音频不动，适合离线预生成旁白的修词。
4. 24kHz 输出（Piper 为 22050Hz）。

## 硬限制（采用前必须解决）

- 无儿童听感证据：无 MOS、无 3–6 岁盲听；WER 是“听得清”，不是“孩子觉得好听”。
- 必须 CUDA：11GB 权重，无 CPU 回退；本机跑不了，需 GPU 机。
- 很新：原版 6 提交、封装版 1 提交，无生产验证；超 30 秒长文本分块拼接，接缝可能可闻。
- 克隆须授权：只能用成年人讲故事者的授权录音当参考，不克隆孩子声音。
- 低延迟对我们无用：旁白离线预生成，60ms 首帧不产生收益。

## 采用条件（满足才换）

在 GPU 机上用同一参考声音合成 B01–B08 同文本，与 Piper xiao_ya 做一轮盲听；盲听胜出才替换，否则保留 xiao_ya。

## 相关文件

- 盲听结果：validation/tts/blind/（xiao_ya 8/8 胜出）
- 盲听总结：validation/tts/tts-blind-test-summary.md
