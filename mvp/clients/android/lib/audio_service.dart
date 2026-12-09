/// 音频播放抽象：播服务器的节拍录音 /api/audio/{beat}.wav。
///
/// 抽象成接口是为了 widget test 可以注入 Fake（headless 环境没有
/// 平台音频通道）。线上实现用 audioplayers。
library;

import 'dart:typed_data' show Uint8List;

import 'package:audioplayers/audioplayers.dart';

abstract class AudioService {
  Future<void> playUrl(String url);
  /// 播已下载的音频字节（slice 3：音频接口要 Bearer，UrlSource 发不出
  /// 自定义 header，所以先由 ApiClient.fetchAudioBytes 取字节再播这里）。
  Future<void> playBytes(Uint8List bytes);
  Future<void> stop();
  void dispose();
}

class RealAudioService implements AudioService {
  final AudioPlayer _player = AudioPlayer();

  @override
  Future<void> playUrl(String url) async {
    await _player.stop();
    await _player.play(UrlSource(url));
  }

  @override
  Future<void> playBytes(Uint8List bytes) async {
    await _player.stop();
    await _player.play(BytesSource(bytes));
  }

  @override
  Future<void> stop() async => _player.stop();

  @override
  void dispose() => _player.dispose();
}
