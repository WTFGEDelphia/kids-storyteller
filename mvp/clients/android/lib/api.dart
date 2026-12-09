/// 与 mvp/server 的 API 契约（见 server/README.md，slice 1 同款，slice 3 加认证与续讲）。
///
/// - GET  /api/health（公开）
/// - POST /api/sessions            {"age_band": "3-4" | "5-6"}（Bearer）
/// - GET  /api/sessions/{id}      续讲：返回 current_beat_id / finished / row_version（Bearer）
/// - POST /api/sessions/{id}/turns {"choice_id"?, "choice_text"?}（Bearer）
/// - GET  /api/audio/{beat}.wav   （Bearer；本客户端用 fetchAudioBytes 取字节
///   再经 BytesSource 播放，绝不把 token 放进 URL，也不用无 header 的 UrlSource）
///
/// 约定：创建会话只返回 session_id + current_beat_id，不含讲述文本；
/// 客户端随后发一轮 choice_id="start" 取第一节拍。B08 轮次 is_end=true，
/// 固定脚本收尾，不调模型；讲完后再调 turns 返回 409。
/// 无令牌 / 令牌无效、过期、已吊销 → 401（ApiException statusCode 401）。
library;

import 'dart:convert';
import 'dart:io' show HttpClient;
import 'dart:typed_data' show Uint8List;

import 'package:http/http.dart' as http;
import 'package:http/io_client.dart' show IOClient;

class Choice {
  final String id;
  final String label;
  const Choice({required this.id, required this.label});

  factory Choice.fromJson(Map<String, dynamic> j) =>
      Choice(id: j['id'] as String, label: j['label'] as String);
}

class SessionInfo {
  final String sessionId;
  final String currentBeatId;
  const SessionInfo({required this.sessionId, required this.currentBeatId});
}

/// GET /api/sessions/{id} 的续讲快照（slice 3）。
class SessionResume {
  final String sessionId;
  final String currentBeatId;
  final String ageBand;
  final bool finished;
  final int rowVersion;
  final int turns;
  const SessionResume({
    required this.sessionId,
    required this.currentBeatId,
    required this.ageBand,
    required this.finished,
    required this.rowVersion,
    required this.turns,
  });

  factory SessionResume.fromJson(Map<String, dynamic> j) => SessionResume(
        sessionId: j['session_id'] as String,
        currentBeatId: j['current_beat_id'] as String? ?? 'B01',
        ageBand: j['age_band'] as String? ?? '3-4',
        finished: j['finished'] as bool? ?? false,
        rowVersion: (j['row_version'] as num?)?.toInt() ?? 0,
        turns: (j['turns'] as num?)?.toInt() ?? 0,
      );
}

class Turn {
  final String sessionId;
  final String beatId;
  final String? nextBeatId;
  final String text;
  final String? audioUrl;
  final List<Choice> choices;
  final bool isEnd;
  final bool fallback;
  const Turn({
    required this.sessionId,
    required this.beatId,
    required this.nextBeatId,
    required this.text,
    required this.audioUrl,
    required this.choices,
    required this.isEnd,
    required this.fallback,
  });

  factory Turn.fromJson(Map<String, dynamic> j) => Turn(
        sessionId: j['session_id'] as String,
        beatId: j['beat_id'] as String? ?? '',
        nextBeatId: j['next_beat_id'] as String?,
        text: j['text'] as String? ?? '',
        audioUrl: j['audio_url'] as String?,
        choices: (j['choices'] as List<dynamic>? ?? [])
            .map((c) => Choice.fromJson(c as Map<String, dynamic>))
            .toList(),
        isEnd: j['is_end'] as bool? ?? false,
        fallback: j['fallback'] as bool? ?? false,
      );
}

class ApiException implements Exception {
  final String message;
  final int? statusCode;
  const ApiException(this.message, [this.statusCode]);
  @override
  String toString() => 'ApiException($statusCode): $message';
}

class ApiClient {
  final String baseUrl;
  final http.Client _http;

  /// 设备令牌（slice 3）。由调用方从安全存储读出后设置；
  /// [tokenProvider] 优先于 [deviceToken]，每次请求现取（支持轮换后即时生效）。
  /// 令牌绝不写进代码、日志或 URL。
  String? deviceToken;
  Future<String?> Function()? tokenProvider;

  /// 默认直连：故事服务器永远是本机 / 模拟器宿主机 / 局域网地址，
  /// 绝不能走系统 egress 代理（代理会把 localhost:8080 挡掉返回 400）。
  ApiClient({required this.baseUrl, http.Client? httpClient})
      : _http = httpClient ??
            IOClient(HttpClient()..findProxy = (_) => 'DIRECT');

  Future<Map<String, String>> _headers({bool json = false}) async {
    final headers = <String, String>{};
    if (json) headers['Content-Type'] = 'application/json';
    final token = await tokenProvider?.call() ?? deviceToken;
    if (token != null && token.isNotEmpty) {
      headers['Authorization'] = 'Bearer $token';
    }
    return headers;
  }

  String resolveUrl(String pathOrUrl) {
    if (pathOrUrl.startsWith('http://') ||
        pathOrUrl.startsWith('https://')) {
      return pathOrUrl;
    }
    return baseUrl + pathOrUrl;
  }

  Future<bool> checkHealth() async {
    try {
      final res = await _http
          .get(Uri.parse('$baseUrl/api/health'))
          .timeout(const Duration(seconds: 5));
      if (res.statusCode != 200) return false;
      final j = jsonDecode(res.body) as Map<String, dynamic>;
      return j['status'] == 'ok';
    } catch (_) {
      return false;
    }
  }

  Future<SessionInfo> createSession(String ageBand) async {
    final res = await _http
        .post(Uri.parse('$baseUrl/api/sessions'),
            headers: await _headers(json: true),
            body: jsonEncode({'age_band': ageBand}))
        .timeout(const Duration(seconds: 10));
    if (res.statusCode != 200) {
      throw ApiException(
          res.statusCode == 401 ? '设备令牌无效，请家长重新输入' : '创建会话失败',
          res.statusCode);
    }
    final j = jsonDecode(res.body) as Map<String, dynamic>;
    return SessionInfo(
      sessionId: j['session_id'] as String,
      currentBeatId: j['current_beat_id'] as String? ?? 'B01',
    );
  }

  /// 续讲（slice 3）：GET /api/sessions/{id}。未知会话 404，
  /// 无令牌 / 令牌无效 401。
  Future<SessionResume> resumeSession(String sessionId) async {
    final res = await _http
        .get(Uri.parse('$baseUrl/api/sessions/$sessionId'),
            headers: await _headers())
        .timeout(const Duration(seconds: 10));
    if (res.statusCode != 200) {
      throw ApiException(
          res.statusCode == 401
              ? '设备令牌无效，请家长重新输入'
              : res.statusCode == 404
                  ? '找不回上次的故事了'
                  : '续讲失败',
          res.statusCode);
    }
    return SessionResume.fromJson(
        jsonDecode(res.body) as Map<String, dynamic>);
  }

  Future<Turn> postTurn(
    String sessionId, {
    required String choiceId,
    required String choiceText,
  }) async {
    final res = await _http
        .post(Uri.parse('$baseUrl/api/sessions/$sessionId/turns'),
            headers: await _headers(json: true),
            body:
                jsonEncode({'choice_id': choiceId, 'choice_text': choiceText}))
        .timeout(const Duration(seconds: 30));
    if (res.statusCode != 200) {
      throw ApiException(
          res.statusCode == 401 ? '设备令牌无效，请家长重新输入' : '获取讲述失败',
          res.statusCode);
    }
    return Turn.fromJson(jsonDecode(res.body) as Map<String, dynamic>);
  }

  /// 带 Bearer 取节拍音频字节（slice 3）。audioplayers 的 UrlSource
  /// 发不出自定义 header，所以先下载字节再用 BytesSource 播放；
  /// 绝不把 token 放进 URL 查询串。
  Future<Uint8List> fetchAudioBytes(String audioUrl) async {
    final res = await _http
        .get(Uri.parse(resolveUrl(audioUrl)), headers: await _headers())
        .timeout(const Duration(seconds: 15));
    if (res.statusCode != 200) {
      throw ApiException(
          res.statusCode == 401 ? '设备令牌无效，请家长重新输入' : '获取录音失败',
          res.statusCode);
    }
    return res.bodyBytes;
  }
}

/// 按中文句末标点切句（保留标点），与 Web 客户端的显示规则一致。
/// 服务器每轮保证 ≤ 3 句；本函数只做显示切分，不做校验。
List<String> splitSentences(String text) {
  const terminators = {'。', '！', '？', '；'};
  final out = <String>[];
  final buf = StringBuffer();
  for (final ch in text.runes.map(String.fromCharCode)) {
    buf.write(ch);
    if (terminators.contains(ch)) {
      final s = buf.toString().trim();
      if (s.isNotEmpty) out.add(s);
      buf.clear();
    }
  }
  final tail = buf.toString().trim();
  if (tail.isNotEmpty) out.add(tail);
  return out;
}
