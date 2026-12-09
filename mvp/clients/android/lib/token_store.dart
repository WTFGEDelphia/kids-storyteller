/// 设备令牌与续讲会话 id 的存储（slice 3）。
///
/// 生产实现用 flutter_secure_storage：Android 上是
/// EncryptedSharedPreferences（AES 加密，密钥在 Android Keystore），
/// iOS 上是 Keychain。令牌绝不写明文文件、不进代码、不进 git。
/// widget test 用 [InMemoryTokenStore] 注入，不碰平台通道。
library;

import 'package:flutter_secure_storage/flutter_secure_storage.dart';

const String kDeviceTokenKey = 'wusong_device_token';
const String kSessionIdKey = 'wusong_session_id';

abstract class TokenStore {
  Future<String?> readToken();
  Future<void> writeToken(String token);
  Future<void> deleteToken();
  Future<String?> readSessionId();
  Future<void> writeSessionId(String sessionId);
  Future<void> deleteSessionId();
}

class SecureTokenStore implements TokenStore {
  final FlutterSecureStorage _storage;
  const SecureTokenStore([this._storage = const FlutterSecureStorage()]);

  @override
  Future<String?> readToken() => _storage.read(key: kDeviceTokenKey);

  @override
  Future<void> writeToken(String token) =>
      _storage.write(key: kDeviceTokenKey, value: token);

  @override
  Future<void> deleteToken() => _storage.delete(key: kDeviceTokenKey);

  @override
  Future<String?> readSessionId() => _storage.read(key: kSessionIdKey);

  @override
  Future<void> writeSessionId(String sessionId) =>
      _storage.write(key: kSessionIdKey, value: sessionId);

  @override
  Future<void> deleteSessionId() => _storage.delete(key: kSessionIdKey);
}

class InMemoryTokenStore implements TokenStore {
  final Map<String, String> _map = {};
  @override
  Future<String?> readToken() async => _map[kDeviceTokenKey];
  @override
  Future<void> writeToken(String token) async {
    _map[kDeviceTokenKey] = token;
  }

  @override
  Future<void> deleteToken() async => _map.remove(kDeviceTokenKey);
  @override
  Future<String?> readSessionId() async => _map[kSessionIdKey];
  @override
  Future<void> writeSessionId(String sessionId) async {
    _map[kSessionIdKey] = sessionId;
  }

  @override
  Future<void> deleteSessionId() async => _map.remove(kSessionIdKey);
}
