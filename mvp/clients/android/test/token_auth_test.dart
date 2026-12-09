/// Slice 3 认证单元测试（不碰真服务器、不碰平台安全存储通道）。
///
/// 覆盖：createSession / resumeSession / postTurn / fetchAudioBytes
/// 都带 Authorization: Bearer；401 时抛 ApiException(401)；
/// token 轮换后（改 deviceToken）下一次请求即用新 token；
/// SessionResume 解析 current_beat_id / finished / row_version。
library;

import 'dart:convert';
import 'dart:typed_data' show Uint8List;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:wusong_story/api.dart';

void main() {
  test('受保护调用都带 Bearer，轮换后即用新 token', () async {
    final seen = <String, String?>{};
    http.Response json(Map<String, Object?> j) => http.Response.bytes(
        utf8.encode(jsonEncode(j)), 200,
        headers: {'content-type': 'application/json'});
    final mock = MockClient((req) async {
      seen['${req.method} ${req.url.path}'] =
          req.headers['Authorization'];
      if (req.url.path == '/api/sessions' && req.method == 'POST') {
        return json({'session_id': 's1', 'current_beat_id': 'B01'});
      }
      if (req.url.path == '/api/sessions/s1' && req.method == 'GET') {
        return json({
          'session_id': 's1',
          'story_id': 'wusong-fights-tiger',
          'version': '0.2',
          'age_band': '3-4',
          'current_beat_id': 'B05',
          'finished': false,
          'row_version': 4,
          'turns': 4,
          'created_at': 1,
          'updated_at': 2,
        });
      }
      if (req.url.path == '/api/sessions/s1/turns') {
        return json({
          'session_id': 's1',
          'beat_id': 'B05',
          'next_beat_id': 'B06',
          'text': '老虎来啦。',
          'audio_url': '/api/audio/B05.wav',
          'choices': [
            {'id': 'a', 'label': '躲起来'},
            {'id': 'b', 'label': '拿起哨棒'},
          ],
          'is_end': false,
          'fallback': false,
        });
      }
      if (req.url.path == '/api/audio/B05.wav') {
        return http.Response.bytes(Uint8List.fromList([1, 2, 3]), 200);
      }
      return http.Response('not found', 404);
    });
    final api = ApiClient(baseUrl: 'http://localhost:8080', httpClient: mock)
      ..deviceToken = 'wusong_testtoken1';

    await api.createSession('3-4');
    final resume = await api.resumeSession('s1');
    expect(resume.currentBeatId, 'B05');
    expect(resume.finished, isFalse);
    expect(resume.rowVersion, 4);
    expect(resume.turns, 4);
    await api.postTurn('s1', choiceId: 'start', choiceText: '');
    final bytes = await api.fetchAudioBytes('/api/audio/B05.wav');
    expect(bytes.length, 3);
    expect(
        seen.values.every((h) => h == 'Bearer wusong_testtoken1'), isTrue,
        reason: '四类受保护调用都应带同一个 Bearer');

    // 轮换：改 deviceToken 后下一次请求即用新 token。
    api.deviceToken = 'wusong_testtoken2';
    await api.createSession('3-4');
    expect(seen['POST /api/sessions'], 'Bearer wusong_testtoken2');
  });

  test('无令牌时不带 Authorization，服务端 401 时抛 401', () async {
    final mock = MockClient((req) async {
      expect(req.headers.containsKey('Authorization'), isFalse);
      return http.Response(
          '{"error":"unauthorized: missing Authorization: Bearer <token>"}',
          401);
    });
    final api = ApiClient(baseUrl: 'http://localhost:8080', httpClient: mock);
    expect(
        () async => api.createSession('3-4'),
        throwsA(isA<ApiException>()
            .having((e) => e.statusCode, 'statusCode', 401)));
    expect(
        () async => api.resumeSession('s1'),
        throwsA(isA<ApiException>()
            .having((e) => e.statusCode, 'statusCode', 401)));
    expect(
        () async => api.fetchAudioBytes('/api/audio/B01.wav'),
        throwsA(isA<ApiException>()
            .having((e) => e.statusCode, 'statusCode', 401)));
  });

  test('health 是公开接口，不带令牌也能调', () async {
    final mock = MockClient((req) async {
      expect(req.headers.containsKey('Authorization'), isFalse);
      return http.Response(
          '{"status":"ok","story":"wusong-fights-tiger","version":"0.2","model":"qwen4-35b-a3b"}',
          200);
    });
    final api = ApiClient(baseUrl: 'http://localhost:8080', httpClient: mock);
    expect(await api.checkHealth(), isTrue);
  });
}
