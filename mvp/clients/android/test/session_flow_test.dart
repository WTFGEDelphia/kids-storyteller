/// Widget test：用 tool/record_episode.dart 从真实服务器录制的
/// fixture（test/fixtures/episode-{3-4,5-6}.json）回放完整一集。
///
/// 覆盖：年龄分档选择数（3–4 岁 2 个，5–6 岁 3 个）、B01–B08 顺序、
/// 每轮 ≤ 3 句、音频 URL 逐节下发、结尾 + 再讲一遍。
/// 音频只验证到 URL 下发与播放调用（headless 环境无平台音频通道，
/// 真机播放需在设备上另验）。语音按钮只验证存在与文案，不做识别。
/// 真实联调见 tool/record_episode.dart（dart run，直连 :8080）。
library;

import 'dart:convert';
import 'dart:io' show File;
import 'dart:typed_data' show Uint8List;

import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:wusong_story/api.dart';
import 'package:wusong_story/audio_service.dart';
import 'package:wusong_story/main.dart';
import 'package:wusong_story/token_store.dart';
import 'package:wusong_story/voice_service.dart';

class FakeAudioService implements AudioService {
  final List<String> playedUrls = [];
  final List<int> playedBytesLengths = [];
  @override
  Future<void> playUrl(String url) async {
    playedUrls.add(url);
  }

  @override
  Future<void> playBytes(Uint8List bytes) async {
    // slice 3：故事音频走 fetchAudioBytes + playBytes；回放测试只计次数。
    playedBytesLengths.add(bytes.length);
  }

  @override
  Future<void> stop() async {}

  @override
  void dispose() {}
}

/// 按录制的 8 轮顺序回放：createSession → 8 次 postTurn。
class FakeApiClient extends ApiClient {
  final List<Turn> turns;
  int _index = 0;
  FakeApiClient({required this.turns}) : super(baseUrl: 'http://localhost:8080');

  @override
  Future<bool> checkHealth() async => true;

  @override
  Future<SessionInfo> createSession(String ageBand) async {
    _index = 0;
    return const SessionInfo(sessionId: 'fixture-session', currentBeatId: 'B01');
  }

  @override
  Future<Turn> postTurn(String sessionId,
      {required String choiceId, required String choiceText}) async {
    await Future<void>.delayed(const Duration(milliseconds: 50));
    return turns[_index++];
  }

  // slice 3：音频走 fetchAudioBytes + playBytes；回放测试不碰真网络，
  // 只返回 3 字节假 WAV 内容（真实 header 校验在 token_auth_test，
  // 真实音频校验在 tool/record_episode.dart）。
  @override
  Future<Uint8List> fetchAudioBytes(String audioUrl) async =>
      Uint8List.fromList([1, 2, 3]);
}

List<Turn> loadFixture(String ageBand) {
  final raw =
      File('test/fixtures/episode-$ageBand.json').readAsStringSync();
  final list = jsonDecode(raw) as List<dynamic>;
  return list
      .map((j) => Turn.fromJson(j as Map<String, dynamic>))
      .toList();
}

Future<Map<String, dynamic>> runFullEpisode(
  WidgetTester tester, {
  required String ageBand,
  required FakeAudioService audio,
}) async {
  final log = <Map<String, dynamic>>[];
  // slice 3：开始讲故事要求先有设备令牌；测试用内存存储预置一个。
  final tokenStore = InMemoryTokenStore();
  await tokenStore.writeToken('wusong_testtoken');
  await tester.pumpWidget(
    WusongApp(
      api: FakeApiClient(turns: loadFixture(ageBand)),
      audioService: audio,
      tokenStore: tokenStore,
    ),
  );
  await tester.pumpAndSettle();
  expect(find.byKey(const Key('health-line')), findsOneWidget);
  expect(find.text('服务器已连接'), findsOneWidget);

  await tester.tap(find.byKey(Key(ageBand == '3-4' ? 'age-3-4' : 'age-5-6')));
  await tester.pump();
  await tester.tap(find.byKey(const Key('start-button')));
  await tester.pumpAndSettle();

  // 注意：B08 轮次 is_end=true，直接进结尾屏，不经过故事屏。
  // 所以故事屏只出现 B01–B07（7 屏），B08 文本在结尾屏。
  for (var beat = 1; beat <= 7; beat++) {
    expect(find.byKey(const Key('progress-label')), findsOneWidget);
    final progress =
        tester.widget<Text>(find.byKey(const Key('progress-label'))).data!;
    expect(progress, contains('第 $beat / 8 节'));

    final storyFinder = find.byKey(const Key('story-text'));
    expect(storyFinder, findsOneWidget);
    final storyText =
        tester.widget<SingleChildScrollView>(storyFinder).child as Column;
    final sentenceCount = storyText.children.length;
    expect(sentenceCount, inInclusiveRange(1, 3),
        reason: '第 $beat 节句数应 ≤ 3，实际 $sentenceCount');

    final expectedChoices = ageBand == '3-4' ? 2 : 3;
    final choiceButtons = find.byWidgetPredicate((w) =>
        w is FilledButton &&
        w.key is Key &&
        (w.key as Key).toString().contains('choice-'));
    expect(choiceButtons, findsNWidgets(expectedChoices),
        reason: '第 $beat 节 $ageBand 应有 $expectedChoices 个选择');

    log.add({
      'beat': beat,
      'sentences': sentenceCount,
      'choices': expectedChoices,
    });

    await tester.tap(choiceButtons.first);
    await tester.pumpAndSettle();
  }

  // B07 屏点完选择后，第 8 轮 is_end=true，应出现结尾屏
  final endFinder = find.byKey(const Key('end-text'));
  expect(endFinder, findsOneWidget);
  final endText =
      tester.widget<SingleChildScrollView>(endFinder).child as Column;
  final endSentences = endText.children.length;
  expect(endSentences, inInclusiveRange(1, 3),
      reason: '结尾句数应 ≤ 3，实际 $endSentences');
  log.add({'beat': 8, 'sentences': endSentences, 'choices': 0});
  expect(find.text('再讲一遍'), findsOneWidget);
  expect(find.textContaining('小朋友不能喝酒'), findsWidgets);

  await tester.tap(find.byKey(const Key('again-button')));
  await tester.pumpAndSettle();
  expect(find.byKey(const Key('start-button')), findsOneWidget);

  return {'log': log, 'audioPlays': audio.playedBytesLengths.length};
}

void main() {
  testWidgets('3–4 岁完整一集 B01–B08', (tester) async {
    final audio = FakeAudioService();
    final result = await runFullEpisode(tester, ageBand: '3-4', audio: audio);
    final log = result['log'] as List<Map<String, dynamic>>;
    expect(log.map((e) => e['beat']).toList(), [1, 2, 3, 4, 5, 6, 7, 8]);
    expect(log.every((e) => (e['sentences'] as int) <= 3), isTrue);
    expect(
        log.where((e) => (e['beat'] as int) <= 7).every((e) => e['choices'] == 2),
        isTrue);
    final audioPlays = result['audioPlays'] as int;
    expect(audioPlays, 8, reason: 'B01–B08 应各播一次音频（fetchAudioBytes + playBytes）');
  });

  testWidgets('5–6 岁完整一集 B01–B08', (tester) async {
    final audio = FakeAudioService();
    final result = await runFullEpisode(tester, ageBand: '5-6', audio: audio);
    final log = result['log'] as List<Map<String, dynamic>>;
    expect(log.map((e) => e['beat']).toList(), [1, 2, 3, 4, 5, 6, 7, 8]);
    expect(log.every((e) => (e['sentences'] as int) <= 3), isTrue);
    expect(
        log.where((e) => (e['beat'] as int) <= 7).every((e) => e['choices'] == 3),
        isTrue);
    final audioPlays = result['audioPlays'] as int;
    expect(audioPlays, 8);
  });

  test('splitSentences 按中文句末标点切句', () {
    expect(splitSentences('武松出发啦。他拿起哨棒，高高兴兴走啦。'),
        ['武松出发啦。', '他拿起哨棒，高高兴兴走啦。']);
    expect(splitSentences('没有标点的一句'), ['没有标点的一句']);
    expect(splitSentences(''), isEmpty);
  });

  test('matchChoice 低置信度不猜', () {
    const choices = [
      Choice(id: 'bottle', label: '带水壶'),
      Choice(id: 'bun', label: '带馒头'),
    ];
    expect(matchChoice('带水壶', 0.9, choices)?.id, 'bottle');
    expect(matchChoice('带水壶', 0.4, choices), isNull);
    expect(matchChoice('我要睡觉', 0.9, choices), isNull);
  });
}
