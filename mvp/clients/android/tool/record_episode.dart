/// 对正在运行的服务器（localhost:8080）做真实联调，并把响应录成
/// test/fixtures/episode-{3-4,5-6}.json，供 widget test 回放。
///
/// 用法（服务器须已在 :8080 运行，本脚本不启动、不停止服务器；
/// slice 3 起接口要 Bearer：令牌取环境变量 WUSONG_DEVICE_TOKEN，
/// 未设置时读 ../../server/data/dev-token.txt（相对本包目录
/// mvp/clients/android）——令牌只进内存，绝不打印、不写 fixture）：
///   WUSONG_DEVICE_TOKEN=wusong_... dart run tool/record_episode.dart
///   dart run tool/record_episode.dart   # 自动读 dev-token.txt
///
/// 校验：每档 8 轮、B01–B08 顺序、每轮 ≤ 3 句、选择数（3–4 岁 2 个，
/// 5–6 岁 3 个）、8 条音频全部 200、第 9 轮 409、禁用词 0 命中。
/// 任一失败即 exit 1。录制的 fixture 只含服务器返回的讲述文本与选择，
/// 不含任何 key。
library;

import 'dart:convert';
import 'dart:io' show File, Platform, exit;

import 'package:wusong_story/api.dart';

const String kLiveBaseUrl = 'http://localhost:8080';
const List<String> kBanned = ['打死', '血', '杀', '咬死'];

String loadDevToken() {
  final env = Platform.environment['WUSONG_DEVICE_TOKEN'];
  if (env != null && env.isNotEmpty) return env.trim();
  final file = File('../../server/data/dev-token.txt');
  if (file.existsSync()) return file.readAsStringSync().trim();
  // ignore: avoid_print
  print('缺少设备令牌：设置 WUSONG_DEVICE_TOKEN 或放好 ../../server/data/dev-token.txt');
  exit(1);
}

Future<void> main() async {
  final api = ApiClient(baseUrl: kLiveBaseUrl)
    ..deviceToken = loadDevToken();
  var failed = false;
  void check(bool ok, String msg) {
    // ignore: avoid_print
    print('${ok ? 'PASS' : 'FAIL'} $msg');
    if (!ok) failed = true;
  }

  check(await api.checkHealth(), 'health ok');

  for (final band in ['3-4', '5-6']) {
    final session = await api.createSession(band);
    check(session.currentBeatId == 'B01', '[$band] 会话从 B01 开始');
    final turns = <Map<String, dynamic>>[];
    var choiceId = 'start';
    var choiceText = '';
    for (var i = 0; i < 8; i++) {
      final turn = await api.postTurn(session.sessionId,
          choiceId: choiceId, choiceText: choiceText);
      final beat = 'B0${i + 1}';
      check(turn.beatId == beat, '[$band] 第 ${i + 1} 轮是 $beat');
      final sentences = splitSentences(turn.text);
      check(sentences.isNotEmpty && sentences.length <= 3,
          '[$band] $beat 句数 ${sentences.length}（≤3）');
      check(!kBanned.any(turn.text.contains), '[$band] $beat 禁用词 0 命中');
      final expectedChoices = band == '3-4' ? 2 : 3;
      if (i < 7) {
        check(turn.choices.length == expectedChoices,
            '[$band] $beat 选择数 ${turn.choices.length}（应 $expectedChoices）');
        check(!turn.isEnd, '[$band] $beat 未结束');
      } else {
        check(turn.isEnd, '[$band] B08 is_end=true');
      }
      // 音频：带 Bearer 取字节（slice 3），只校验长度与 WAV 头
      final bytes = await api.fetchAudioBytes(
          turn.audioUrl ?? '/api/audio/$beat.wav');
      check(bytes.isNotEmpty, '[$band] $beat 音频非空');
      check(bytes.length >= 12 &&
              String.fromCharCodes(bytes.sublist(0, 4)) == 'RIFF',
          '[$band] $beat 音频是 WAV');
      // 下一轮用本轮第一个选择
      if (turn.choices.isNotEmpty) {
        choiceId = turn.choices.first.id;
        choiceText = turn.choices.first.label;
      }
      turns.add({
        'session_id': turn.sessionId,
        'beat_id': turn.beatId,
        'next_beat_id': turn.nextBeatId,
        'text': turn.text,
        'audio_url': turn.audioUrl,
        'choices': turn.choices
            .map((c) => {'id': c.id, 'label': c.label})
            .toList(),
        'is_end': turn.isEnd,
        'fallback': turn.fallback,
      });
      // ignore: avoid_print
      print('  [$band] $beat fallback=${turn.fallback} ${turn.text}');
    }
    // 第 9 轮应 409
    try {
      await api.postTurn(session.sessionId,
          choiceId: 'again', choiceText: '再讲一遍');
      check(false, '[$band] 第 9 轮应 409');
    } on ApiException catch (e) {
      check(e.statusCode == 409, '[$band] 第 9 轮 409（实际 ${e.statusCode}）');
    }
    final out = File('test/fixtures/episode-$band.json');
    await out.create(recursive: true);
    await out.writeAsString(
        const JsonEncoder.withIndent('  ').convert(turns));
    // ignore: avoid_print
    print('录制：${out.path}（${turns.length} 轮）');
  }

  if (failed) {
    // ignore: avoid_print
    print('联调失败');
    exit(1);
  }
  // ignore: avoid_print
  print('联调全部通过');
}
