# TTS validation

Blind listening test for the Piper narrator voices (see
`tts-blind-test-summary.md`): xiao_ya won 8/8 beats and is the MVP
narrator, chaowen second, huayan third.

## Model files (not in git)

The Piper voice models (`voices/*.onnx`, ~63 MB each) and the G2P model
(`g2pW/g2pw.onnx`, ~159 MB) are intentionally excluded from the repo —
GitHub rejects files over 100 MB. Re-download them from
`rhasspy/piper-voices` (22050 Hz mono medium: `zh_CN-xiao_ya-medium`,
`zh_CN-chaowen-medium`, `zh_CN-huayan-medium`) and place them under
`voices/` / `g2pW/` to regenerate the clips. The blind-test audio and
scoring sheet are committed (`audio/`, `blind/`, `wusong-tts-blind-test.zip`).
