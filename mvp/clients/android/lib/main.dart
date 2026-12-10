/// 武松打虎 · 儿童 AI 讲故事 Android 客户端（MVP slice 2）
/// 与 Web 客户端（slice 1）同款 UX 契约：
/// 年龄选择 → B01–B08 讲述（大字 + 播放 + 选择按钮）→ 固定收尾 + 再讲一遍。
/// 语音是辅助：命中只高亮，不自动推进。
library;

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'api.dart';
import 'audio_service.dart';
import 'config.dart';
import 'token_store.dart';
import 'voice_service.dart';

const Map<String, String> kBeatTitles = {
  'B01': '出发',
  'B02': '酒店喝酒',
  'B03': '店家提醒',
  'B04': '上山',
  'B05': '老虎来了',
  'B06': '打趴老虎',
  'B07': '天亮下山',
  'B08': '结尾点题',
};
const int kTotalBeats = 8;
const String kSafetyLine = '遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。';

int beatNumber(String beatId) {
  final n = int.tryParse(beatId.replaceFirst('B', ''));
  return n ?? 1;
}

void main() {
  runApp(const WusongApp());
}

class WusongApp extends StatelessWidget {
  final String apiBaseUrl;
  final ApiClient? api;
  final AudioService? audioService;
  final VoiceService? voiceService;
  final TokenStore? tokenStore;

  /// [apiBaseUrl] 默认走 [kApiBaseUrl]（模拟器 10.0.2.2:8080）。
  /// widget test 注入 Fake ApiClient（见 test/session_flow_test.dart）
  /// 与 Fake 音频；联调地址见 tool/record_episode.dart。
  const WusongApp({
    super.key,
    this.apiBaseUrl = kApiBaseUrl,
    this.api,
    this.audioService,
    this.voiceService,
    this.tokenStore,
  });

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: '武松打虎',
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: Colors.orange),
        useMaterial3: true,
      ),
      home: StoryPage(
        api: api ?? ApiClient(baseUrl: apiBaseUrl),
        audio: audioService ?? RealAudioService(),
        voice: voiceService ?? VoiceService(),
        tokenStore: tokenStore ?? const SecureTokenStore(),
      ),
    );
  }
}

enum _Screen { start, story, end }

class StoryPage extends StatefulWidget {
  final ApiClient api;
  final AudioService audio;
  final VoiceService voice;
  final TokenStore tokenStore;
  const StoryPage({
    super.key,
    required this.api,
    required this.audio,
    required this.voice,
    required this.tokenStore,
  });

  @override
  State<StoryPage> createState() => _StoryPageState();
}

class _StoryPageState extends State<StoryPage> {
  _Screen _screen = _Screen.start;
  String _ageBand = '3-4';
  bool _serverOk = false;
  bool _checking = true;
  String? _serverError;

  String? _sessionId;
  Turn? _turn;
  bool _loadingTurn = false;
  bool _isPlaying = false;
  String _audioState = '';
  String? _matchedChoiceId;
  String _voiceMessage = '';
  bool _voiceListening = false;
  String _endText = '';

  // 设备令牌（slice 3）：存在安全存储，绝不写死进代码。
  String? _deviceToken;
  String? _savedSessionId;
  String _tokenStatus = '';
  final TextEditingController _tokenController = TextEditingController();

  @override
  void initState() {
    super.initState();
    _loadTokenAndSession();
    _checkHealth();
  }

  Future<void> _loadTokenAndSession() async {
    String? token;
    String? saved;
    try {
      token = await widget.tokenStore.readToken();
      saved = await widget.tokenStore.readSessionId();
    } catch (_) {
      // 安全存储不可用时当作无令牌，页面会提示家长输入。
      token = null;
      saved = null;
    }
    if (!mounted) return;
    setState(() {
      _deviceToken = token;
      _savedSessionId = saved;
      _tokenStatus =
          token == null ? '未保存令牌：请家长在下面粘贴设备令牌。' : '已保存设备令牌。';
    });
    widget.api.deviceToken = token;
  }

  Future<void> _saveToken() async {
    final token = _tokenController.text.trim();
    if (token.isEmpty) {
      setState(() => _tokenStatus = '请先粘贴令牌再点保存。');
      return;
    }
    if (!token.startsWith('wusong_')) {
      setState(() => _tokenStatus = '令牌格式不对，应以 wusong_ 开头，请检查后重新粘贴。');
      return;
    }
    await widget.tokenStore.writeToken(token);
    _tokenController.clear();
    widget.api.deviceToken = token;
    if (!mounted) return;
    setState(() {
      _deviceToken = token;
      _tokenStatus = '已保存设备令牌。';
    });
  }

  Future<void> _clearToken() async {
    await widget.tokenStore.deleteToken();
    await widget.tokenStore.deleteSessionId();
    widget.api.deviceToken = null;
    if (!mounted) return;
    setState(() {
      _deviceToken = null;
      _savedSessionId = null;
      _tokenStatus = '已清除令牌。';
    });
  }

  /// 续讲（slice 3）：GET /api/sessions/{id} 确认进度，再从 current_beat 继续。
  Future<void> _resumeStory() async {
    final savedId = _savedSessionId;
    if (savedId == null || _deviceToken == null) return;
    setState(() => _loadingTurn = true);
    try {
      final info = await widget.api.resumeSession(savedId);
      if (info.finished) {
        await widget.tokenStore.deleteSessionId();
        if (!mounted) return;
        setState(() {
          _savedSessionId = null;
          _serverError = '上次的故事已经讲完了，开始一个新故事吧。';
        });
        return;
      }
      _sessionId = info.sessionId;
      _ageBand = info.ageBand;
      await _postTurn(choiceId: 'continue', choiceText: '');
      if (!mounted) return;
      setState(() => _screen = _Screen.story);
    } on ApiException catch (e) {
      if (e.statusCode == 404) {
        await widget.tokenStore.deleteSessionId();
        if (!mounted) return;
        setState(() => _savedSessionId = null);
      }
      setState(() => _serverError =
          e.statusCode == 401 ? '设备令牌无效，请家长重新输入。' : '找不回上次的故事了（${e.statusCode ?? ''}）。');
    } finally {
      if (mounted) setState(() => _loadingTurn = false);
    }
  }

  @override
  void dispose() {
    _tokenController.dispose();
    widget.audio.dispose();
    super.dispose();
  }

  Future<void> _checkHealth() async {
    setState(() => _checking = true);
    final ok = await widget.api.checkHealth();
    if (!mounted) return;
    setState(() {
      _serverOk = ok;
      _checking = false;
      if (ok) _serverError = null;
    });
  }

  Future<void> _startStory() async {
    if (_deviceToken == null || _deviceToken!.isEmpty) {
      setState(() => _tokenStatus = '请家长先在下面粘贴设备令牌，才能开始讲故事。');
      return;
    }
    setState(() {
      _serverError = null;
      _loadingTurn = true;
    });
    try {
      final session = await widget.api.createSession(_ageBand);
      _sessionId = session.sessionId;
      await widget.tokenStore.writeSessionId(session.sessionId);
      if (mounted) setState(() => _savedSessionId = session.sessionId);
      await _postTurn(choiceId: 'start', choiceText: '');
      if (!mounted) return;
      setState(() => _screen = _Screen.story);
    } on ApiException catch (e) {
      setState(() => _serverError = e.statusCode == 401
          ? '设备令牌无效，请家长重新输入。'
          : '服务器连不上（${e.statusCode ?? ''}），请检查服务器是否在 :8080 运行。');
    } finally {
      if (mounted) setState(() => _loadingTurn = false);
    }
  }

  Future<void> _postTurn({required String choiceId, required String choiceText}) async {
    final sid = _sessionId;
    if (sid == null) return;
    setState(() {
      _loadingTurn = true;
      _matchedChoiceId = null;
      _voiceMessage = '';
    });
    try {
      final turn = await widget.api.postTurn(sid, choiceId: choiceId, choiceText: choiceText);
      if (!mounted) return;
      if (turn.isEnd) {
        await widget.audio.stop();
        await widget.tokenStore.deleteSessionId();
        setState(() {
          _endText = turn.text;
          _screen = _Screen.end;
          _turn = turn;
          _savedSessionId = null;
        });
        if (turn.audioUrl != null) {
          unawaited(_playEndAudio(turn.audioUrl!));
        }
        return;
      }
      setState(() => _turn = turn);
      _setupAudio(turn.audioUrl);
    } on ApiException catch (e) {
      setState(() => _serverError = e.statusCode == 401
          ? '设备令牌无效，请家长重新输入。'
          : '获取讲述失败（${e.statusCode ?? ''}）。');
      setState(() => _screen = _Screen.start);
    } finally {
      if (mounted) setState(() => _loadingTurn = false);
    }
  }

  /// 音频（slice 3）：先带 Bearer 下载字节，再用 BytesSource 播放。
  /// 绝不把 token 放进 URL，也不用发不出 header 的 UrlSource。
  Future<void> _setupAudio(String? audioUrl) async {
    if (audioUrl == null) {
      setState(() {
        _audioState = '本节没有录音，只看文字讲';
        _isPlaying = false;
      });
      return;
    }
    setState(() => _audioState = '正在准备录音……');
    try {
      final bytes = await widget.api.fetchAudioBytes(audioUrl);
      await widget.audio.playBytes(bytes);
      if (mounted) {
        setState(() {
          _isPlaying = true;
          _audioState = '正在播放小雅姐姐的声音';
        });
      }
    } catch (_) {
      if (mounted) setState(() => _audioState = '点“播放”听小雅姐姐讲');
    }
  }

  Future<void> _playEndAudio(String audioUrl) async {
    try {
      final bytes = await widget.api.fetchAudioBytes(audioUrl);
      await widget.audio.playBytes(bytes);
    } catch (_) {
      // 结尾录音播不出来时只看文字，不报错打断结尾屏。
    }
  }

  Future<void> _togglePlay() async {
    final turn = _turn;
    if (turn?.audioUrl == null) return;
    if (_isPlaying) {
      await widget.audio.stop();
      setState(() {
        _isPlaying = false;
        _audioState = '已暂停，点“播放”继续听';
      });
    } else {
      _setupAudio(turn!.audioUrl);
    }
  }

  Future<void> _listenVoice() async {
    if (_voiceListening) return;
    setState(() {
      _voiceListening = true;
      _voiceMessage = '正在听，请说出你的选择……';
    });
    final result = await widget.voice.listenOnce();
    if (!mounted) return;
    setState(() => _voiceListening = false);
    if (!result.available || result.transcript.trim().isEmpty) {
      setState(() => _voiceMessage = '没听清，请点下面的按钮选一个吧。');
      return;
    }
    final matched = matchChoice(
        result.transcript, result.confidence, _turn?.choices ?? const []);
    if (matched != null) {
      setState(() {
        _matchedChoiceId = matched.id;
        _voiceMessage = '你说的是：“${result.transcript}”→ 点下面高亮的按钮确认。';
      });
    } else {
      setState(() => _voiceMessage =
          '你说的是：“${result.transcript}”，没找到对应的选项，请点下面的按钮选一个吧。');
    }
  }

  void _resetToStart() {
    setState(() {
      _sessionId = null;
      _turn = null;
      _screen = _Screen.start;
      _endText = '';
      _matchedChoiceId = null;
      _voiceMessage = '';
    });
    unawaited(widget.tokenStore.deleteSessionId());
    _savedSessionId = null;
    _checkHealth();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('武松打虎')),
      body: switch (_screen) {
        _Screen.start => _buildStart(context),
        _Screen.story => _buildStory(context),
        _Screen.end => _buildEnd(context),
      },
    );
  }

  Widget _buildStart(BuildContext context) {
    // 开始屏内容已超过一屏（加了家长设置卡片）：用可滚动列，替代原来的
    // Spacer，避免小屏溢出 180px（widget test 800x600 即复现）。
    return SingleChildScrollView(
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('武松打虎', style: TextStyle(fontSize: 32, fontWeight: FontWeight.bold)),
          const SizedBox(height: 8),
          const Text('小朋友，今天想听几岁的故事？', style: TextStyle(fontSize: 20)),
          const SizedBox(height: 24),
          _AgeButton(
            key: const Key('age-3-4'),
            label: '3–4 岁',
            sub: '每次选 1 个，共 2 个选择',
            selected: _ageBand == '3-4',
            onTap: () => setState(() => _ageBand = '3-4'),
          ),
          const SizedBox(height: 16),
          _AgeButton(
            key: const Key('age-5-6'),
            label: '5–6 岁',
            sub: '每次选 1 个，共 3 个选择',
            selected: _ageBand == '5-6',
            onTap: () => setState(() => _ageBand = '5-6'),
          ),
          const SizedBox(height: 24),
          if (_checking)
            const Text('正在连接服务器……', key: Key('health-line'))
          else if (_serverOk)
            const Text('服务器已连接', key: Key('health-line'))
          else
            const Text('服务器未连接', key: Key('health-line')),
          if (_serverError != null) ...[
            const SizedBox(height: 12),
            Text(_serverError!, key: const Key('server-error'),
                style: const TextStyle(color: Colors.red, fontSize: 16)),
            const SizedBox(height: 8),
            OutlinedButton(
              key: const Key('retry-btn'),
              onPressed: _checkHealth,
              child: const Text('重试连接'),
            ),
          ],
          const SizedBox(height: 24),
          if (_savedSessionId != null) ...[
            OutlinedButton(
              key: const Key('resume-button'),
              onPressed: _loadingTurn ? null : _resumeStory,
              style: OutlinedButton.styleFrom(
                padding: const EdgeInsets.symmetric(vertical: 16),
                textStyle: const TextStyle(fontSize: 20),
              ),
              child: const Text('继续上次的故事'),
            ),
            const SizedBox(height: 12),
          ],
          FilledButton(
            key: const Key('start-button'),
            onPressed: _loadingTurn ? null : _startStory,
            style: FilledButton.styleFrom(
              padding: const EdgeInsets.symmetric(vertical: 18),
              textStyle: const TextStyle(fontSize: 22),
            ),
            child: Text(_loadingTurn ? '正在开始……' : '开始讲故事'),
          ),
          const SizedBox(height: 20),
          // 家长设置（slice 3）：设备令牌存安全存储，绝不写死进代码。
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const Text('家长设置：设备令牌',
                      style:
                          TextStyle(fontSize: 18, fontWeight: FontWeight.bold)),
                  const SizedBox(height: 8),
                  const Text('请家长粘贴服务器签发的设备令牌（以 wusong_ 开头）。令牌只存在这台设备的安全存储里。',
                      style: TextStyle(fontSize: 15)),
                  const SizedBox(height: 12),
                  TextField(
                    key: const Key('token-input'),
                    controller: _tokenController,
                    obscureText: true,
                    decoration: const InputDecoration(
                      labelText: '设备令牌',
                      hintText: 'wusong_……',
                      border: OutlineInputBorder(),
                    ),
                  ),
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      Expanded(
                        child: FilledButton(
                          key: const Key('token-save-button'),
                          onPressed: _saveToken,
                          child: const Text('保存令牌'),
                        ),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: OutlinedButton(
                          key: const Key('token-clear-button'),
                          onPressed: _clearToken,
                          child: const Text('清除令牌'),
                        ),
                      ),
                    ],
                  ),
                  if (_tokenStatus.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    Text(_tokenStatus, key: const Key('token-status'),
                        style: const TextStyle(fontSize: 15)),
                  ],
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildStory(BuildContext context) {
    final turn = _turn;
    final n = beatNumber(turn?.beatId ?? 'B01');
    final sentences = splitSentences(turn?.text ?? '');
    return Padding(
      padding: const EdgeInsets.all(20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text('第 $n / $kTotalBeats 节 · ${kBeatTitles[turn?.beatId] ?? turn?.beatId ?? ''}',
                    key: const Key('progress-label'),
                    style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold)),
              ),
              if (turn?.fallback == true)
                const Chip(key: Key('offline-tag'), label: Text('离线讲述')),
            ],
          ),
          const SizedBox(height: 6),
          LinearProgressIndicator(value: n / kTotalBeats),
          const SizedBox(height: 16),
          Expanded(
            child: SingleChildScrollView(
              key: const Key('story-text'),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: sentences
                    .map((s) => Padding(
                          padding: const EdgeInsets.only(bottom: 12),
                          child: Text(s, style: const TextStyle(fontSize: 26, height: 1.5)),
                        ))
                    .toList(),
              ),
            ),
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              FilledButton.icon(
                key: const Key('play-button'),
                onPressed: turn?.audioUrl == null ? null : _togglePlay,
                icon: Icon(_isPlaying ? Icons.pause : Icons.play_arrow),
                label: Text(_isPlaying ? '暂停' : '播放'),
              ),
              const SizedBox(width: 12),
              Expanded(child: Text(_audioState, key: const Key('audio-state'))),
            ],
          ),
          const SizedBox(height: 8),
          OutlinedButton.icon(
            key: const Key('voice-button'),
            onPressed: _voiceListening ? null : _listenVoice,
            icon: const Icon(Icons.mic),
            label: Text(_voiceListening ? '正在听……' : '语音（辅助）'),
          ),
          if (_voiceMessage.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Text(_voiceMessage, key: const Key('voice-result'),
                  style: const TextStyle(fontSize: 16)),
            ),
          const SizedBox(height: 12),
          if (_loadingTurn)
            const Text('正在想下一节……', key: Key('turn-hint'))
          else
            ...(turn?.choices ?? []).asMap().entries.map((e) {
              final idx = e.key;
              final c = e.value;
              final matched = _matchedChoiceId == c.id;
              return Padding(
                padding: const EdgeInsets.only(bottom: 12),
                child: FilledButton(
                  key: Key('choice-${c.id}'),
                  onPressed: () => _postTurn(choiceId: c.id, choiceText: c.label),
                  style: FilledButton.styleFrom(
                    padding: const EdgeInsets.symmetric(vertical: 16),
                    backgroundColor: matched ? Colors.amber : null,
                    foregroundColor: matched ? Colors.black : null,
                    textStyle: const TextStyle(fontSize: 20),
                  ),
                  child: Text('${idx + 1}. ${c.label}'),
                ),
              );
            }),
        ],
      ),
    );
  }

  Widget _buildEnd(BuildContext context) {
    final sentences = splitSentences(_endText);
    return Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('故事讲完啦', style: TextStyle(fontSize: 28, fontWeight: FontWeight.bold)),
          const SizedBox(height: 16),
          Expanded(
            child: SingleChildScrollView(
              key: const Key('end-text'),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: sentences
                    .map((s) => Padding(
                          padding: const EdgeInsets.only(bottom: 12),
                          child: Text(s, style: const TextStyle(fontSize: 24, height: 1.5)),
                        ))
                    .toList(),
              ),
            ),
          ),
          Container(
            padding: const EdgeInsets.all(16),
            decoration: BoxDecoration(
              color: Colors.amber.shade100,
              borderRadius: BorderRadius.circular(12),
            ),
            child: Text(kSafetyLine, style: const TextStyle(fontSize: 18)),
          ),
          const SizedBox(height: 20),
          FilledButton(
            key: const Key('again-button'),
            onPressed: _resetToStart,
            style: FilledButton.styleFrom(
              padding: const EdgeInsets.symmetric(vertical: 18),
              textStyle: const TextStyle(fontSize: 22),
            ),
            child: const Text('再讲一遍'),
          ),
        ],
      ),
    );
  }
}

class _AgeButton extends StatelessWidget {
  final String label;
  final String sub;
  final bool selected;
  final VoidCallback onTap;
  const _AgeButton({
    super.key,
    required this.label,
    required this.sub,
    required this.selected,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return OutlinedButton(
      onPressed: onTap,
      style: OutlinedButton.styleFrom(
        padding: const EdgeInsets.symmetric(vertical: 20, horizontal: 16),
        side: BorderSide(
            color: selected ? Colors.orange : Colors.grey, width: selected ? 3 : 1),
        backgroundColor: selected ? Colors.orange.shade50 : null,
      ),
      child: Column(
        children: [
          Text(label, style: const TextStyle(fontSize: 26)),
          const SizedBox(height: 4),
          Text(sub, style: const TextStyle(fontSize: 16)),
        ],
      ),
    );
  }
}
