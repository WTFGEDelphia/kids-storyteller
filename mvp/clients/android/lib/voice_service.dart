/// 语音（辅助）：一次识别，命中只高亮选项，绝不自动推进。
/// 听不清 / 没命中 / 置信度低时直接回按钮，绝不猜。
/// （锁定决策：语音是辅助档，主交互永远是按钮。）
library;

import 'package:speech_to_text/speech_to_text.dart' as stt;

import 'api.dart';

class VoiceResult {
  final String transcript;
  final double confidence; // 0..1，识别器没给时为 0
  final bool available; // 设备是否支持语音识别
  const VoiceResult({
    required this.transcript,
    required this.confidence,
    required this.available,
  });
}

class VoiceService {
  final stt.SpeechToText _speech = stt.SpeechToText();

  /// 听一次（最长 10 秒），返回识别文本与置信度。
  /// 不支持 / 启动失败 / 出错时返回 available=false 或空文本，调用方回按钮。
  Future<VoiceResult> listenOnce() async {
    try {
      final available = await _speech.initialize();
      if (!available) {
        return const VoiceResult(transcript: '', confidence: 0, available: false);
      }
      String transcript = '';
      double confidence = 0;
      await _speech.listen(
        onResult: (r) {
          if (r.finalResult) {
            transcript = r.recognizedWords;
            confidence = r.confidence;
          }
        },
        listenOptions: stt.SpeechListenOptions(
          localeId: 'zh_CN',
          listenFor: const Duration(seconds: 10),
        ),
      );
      // 等识别结束（系统回调或超时）
      for (var i = 0; i < 120; i++) {
        if (!_speech.isListening) break;
        await Future<void>.delayed(const Duration(milliseconds: 100));
      }
      if (_speech.isListening) await _speech.stop();
      return VoiceResult(
          transcript: transcript, confidence: confidence, available: true);
    } catch (_) {
      return const VoiceResult(transcript: '', confidence: 0, available: false);
    }
  }
}

/// 把识别文本对到某个选项上（与 Web 客户端同款规则：去空白后双向包含）。
/// 置信度 < 0.5 或无文本时返回 null，调用方不猜、直接提示点按钮。
Choice? matchChoice(String transcript, double confidence, List<Choice> choices) {
  final t = transcript.replaceAll(RegExp(r'\s+'), '');
  if (t.isEmpty || confidence < 0.5) return null;
  for (final c in choices) {
    final label = c.label.replaceAll(RegExp(r'\s+'), '');
    if (label.isNotEmpty && (label.contains(t) || t.contains(label))) {
      return c;
    }
  }
  return null;
}
