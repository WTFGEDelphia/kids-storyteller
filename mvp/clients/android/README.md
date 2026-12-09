# 武松打虎 · 儿童 AI 讲故事 Android 客户端（MVP slice 2）

Flutter 客户端，对接 `mvp/server` 的同一套 `/api`（与 Web 客户端 slice 1 同款 UX 契约）。
故事：SOURCE_BIBLE v0.2《武松打虎》，B01–B08；音频为 Piper xiao_ya 预录音。

## 服务器地址

**默认 `http://10.0.2.2:8080`**（`lib/config.dart` 里 `kApiBaseUrl`，改这一行即可换后端）。

- Android 模拟器：`10.0.2.2` 是模拟器眼中的宿主机 localhost，服务器跑在宿主机 `:8080` 时用这个地址。
- 真机：改成宿主机局域网 / Tailscale 地址，例如 `http://100.72.217.1:8080`（服务器须监听 `0.0.0.0:8080`，默认即是）。
- 本机联调：widget test 与 `tool/record_episode.dart` 用 `http://localhost:8080`。

客户端永远直连服务器，不走代理（`lib/api.dart` 里 `findProxy = (_) => 'DIRECT'`：
本机开发环境的 egress 代理会把 `localhost:8080` 挡掉返回 400）。

## 构建与运行

```bash
# 1. 环境（本机已装好，见“本机工具链”）
export PATH="$HOME/.flutter/bin:$HOME/opt/jdk17/bin:$HOME/.android-sdk/platform-tools:$PATH"
export JAVA_HOME=$HOME/opt/jdk17 ANDROID_HOME=$HOME/.android-sdk
export GRADLE_USER_HOME=$HOME/.gradle TAR_OPTIONS="--no-same-owner"

# 2. 服务器先在 :8080 跑起来（不要停；见 mvp/server/README.md，用 ./start.sh）
# 3. 构建 debug APK（首次约 10 分钟：下载 Gradle 依赖 + CMake）
flutter build apk --debug
# 产物：build/app/outputs/flutter-apk/app-debug.apk（debug 签名）

# 4. 装到设备/模拟器
adb install -r build/app/outputs/flutter-apk/app-debug.apk
flutter run   # 或直接点桌面图标启动

# 5. 检查与测试
flutter analyze                        # 静态检查
flutter test test/session_flow_test.dart   # widget test（fixture 回放，见下）
dart run tool/record_episode.dart      # 对 :8080 真实联调并刷新 fixture
```

### 构建命令的完整环境变量（Gradle 走 egress 代理时需要）

`flutter build` 背后是 Gradle；沙箱的 egress 代理密码每次调用轮换，
所以每次构建前要在**同一条命令里**现生成 `~/.gradle/gradle.properties`
（0600，`systemProp.http/https.proxy*`），并导出：

```bash
PASS=$(python3 -c "import os;from urllib.parse import urlparse;print(urlparse(os.environ['HTTPS_PROXY']).password)")
cat > ~/.gradle/gradle.properties <<EOF
systemProp.http.proxyHost=hatch-egress-proxy
systemProp.http.proxyPort=3128
systemProp.http.proxyUser=hatch-runtime
systemProp.http.proxyPassword=$PASS
systemProp.https.proxyHost=hatch-egress-proxy
systemProp.https.proxyPort=3128
systemProp.https.proxyUser=hatch-runtime
systemProp.https.proxyPassword=$PASS
EOF
export JDK_JAVA_OPTIONS="-Djava.net.preferIPv4Stack=true -Djavax.net.ssl.trustStore=$HOME/opt/cacerts-proxy.jks -Djavax.net.ssl.trustStorePassword=changeit"
export GRADLE_OPTS="-Djava.net.preferIPv4Stack=true -Dhttp.proxyHost=hatch-egress-proxy -Dhttp.proxyPort=3128 -Dhttp.proxyUser=hatch-runtime -Dhttp.proxyPassword=$PASS -Dhttps.proxyHost=hatch-egress-proxy -Dhttps.proxyPort=3128 -Dhttps.proxyUser=hatch-runtime -Dhttps.proxyPassword=$PASS"
```

## 本机工具链（2026-12-09 在这台 VM 上搭好，全部在 home 目录下）

| 工具 | 位置 / 版本 |
|---|---|
| Flutter | `~/.flutter`，3.50.2 stable（Dart 3.14.2） |
| JDK | `~/opt/jdk17`，Temurin 17.0.21 |
| Android SDK | `~/.android-sdk`：platform-tools、platform 35/36、build-tools 35.0.0/36.0.0、NDK 28.2.13676358、CMake 3.22.1 |
| Gradle | 9.5.0（wrapper 自动解包，`~/.gradle/wrapper/dists/.../aca6g93cdtcf0oapcfka748qh/`） |
| 代理 CA | `~/opt/cacerts-proxy.jks`（egress 代理 MITM 用的 Hatch CA，已导入；密码 `changeit`） |

已知沙箱坑（都已绕过，写在这里防重踩）：

1. **JVM 双栈 socket 会被沙箱拦截**：Java 默认建 IPv6 双栈 socket，
   连 `127.0.0.1` 时源地址变成 Tailscale ULA，数据被吞、Gradle daemon 报
   `Broken pipe`。解法：所有 JVM 都加 `-Djava.net.preferIPv4Stack=true`
   （`JDK_JAVA_OPTIONS` 会透传给 daemon；`org.gradle.jvmargs` 里写了也**不生效**，
   Gradle 会过滤掉它——`android/gradle.properties` 里仍留着一行，双保险）。
2. **Gradle 下载走代理要信任 Hatch CA**，否则 `PKIX path building failed`；
   解法：`javax.net.ssl.trustStore=~/opt/cacerts-proxy.jks`。
3. **Gradle wrapper 曾被 tar 的属主还原卡住**：`TAR_OPTIONS="--no-same-owner"`。
4. **Gradle 模板默认 `-Xmx8G`**：本机只有 8GB 内存，`android/gradle.properties`
   已改成 `-Xmx2G`；同时 `org.gradle.daemon=false`（单进程构建）。
5. **`/tmp` 只有 512MB 且 VM 重启会被清空**：大文件（Gradle/NDK zip）放 `~/tmp-work/`。
6. `platforms/android-35` 与 `android-36` 目录有“inconsistent location”警告：
   手工解包的目录名与 sdkmanager 期望的不一致，仅警告，不影响构建。

## 界面与行为（与 Web 客户端一致）

- 开始屏：选年龄（3–4 岁 / 5–6 岁）→ 健康检查 → 开始讲故事。
- 故事屏：第 X / 8 节 + 节拍标题 + 大字旁白（按句分段）+ 播放按钮
  （自动播当前节录音，可暂停/重播）+ 语音（辅助）按钮 + 选择按钮。
- 结尾屏：B08 固定收尾文本 + 黄色安全句 + “再讲一遍”按钮。
- 语音是辅助档：`speech_to_text` 听一次，命中只高亮选项（琥珀色），
  由孩子自己点按钮确认；听不清 / 没命中 / 置信度 < 0.5 时直接提示点按钮，
  绝不猜、绝不自动推进。
- 音频：`audioplayers` 播 `GET /api/audio/{beat}.wav`（xiao_ya 录音）。

## Slice 3（2026-12-09）：设备 token 认证 + 续讲

服务端（见 `mvp/server/README.md`）把会话存进 SQLite、所有会话/轮次/音频接口
改为 Bearer 认证后，本客户端同步改动：

- **令牌存储**：`flutter_secure_storage: ^11.2.0`（`lib/token_store.dart`，
  `SecureTokenStore`；Android = EncryptedSharedPreferences，密钥在 Keystore；
  widget test 用 `InMemoryTokenStore` 注入）。令牌绝不写死进代码、不进 git。
  注：9.2.4 版的 Android 构建脚本硬编码 AGP 8.5.1，本机 Gradle 缓存没有该版本、
  走代理下载又报 PKIX，因此升到 11.2.0（不再自带 AGP pin，沿用 Flutter 工具链
  的 AGP）；另发现 `~/opt/cacerts-proxy.jks` 里根本没有 Hatch egress CA，
  已把当前 cell anchor（`/run/hatch/cell-anchors/hatch-egress-ca.pem`，
  SHA-256 `22:2D:EE:8E:…:3F:5E`）导进该 JKS，否则 Gradle 下载新依赖全部 PKIX 失败。
- **令牌输入**：开始屏底部“家长设置：设备令牌”卡片（密码框 + 保存/清除），
  格式校验 `wusong_` 前缀；无令牌时点“开始讲故事”只提示输入，不发请求。
- **Bearer**：`ApiClient`（`lib/api.dart`）的 createSession / resumeSession /
  postTurn / fetchAudioBytes 全部带 `Authorization: Bearer`（`deviceToken`
  字段或 `tokenProvider`，改完立即对下一次请求生效）；401 时抛
  `ApiException(401)`，界面提示“设备令牌无效，请家长重新输入”。
- **音频**：`audioplayers` 的 `UrlSource` 发不出自定义 header，改为
  `ApiClient.fetchAudioBytes` 先带 Bearer 下载字节，再用 `AudioService.playBytes`
  （`BytesSource`）播放；token 绝不放进 URL 查询串。
- **续讲**：新建会话后把 `session_id` 也存进安全存储；开始屏有存的会话时
  出现“继续上次的故事”按钮，走 `GET /api/sessions/{id}`（`SessionResume`）
  确认 `current_beat_id` / `finished` / `row_version` 后从断点继续
  （`choice_id="continue"`）；讲完或会话找不到了就清除存的 id。
- **开始屏可滚动**：加了设置卡片后内容超出一屏，改成 `SingleChildScrollView`
  （去掉 `Spacer`），修掉小屏 180px 溢出。
- **测试**：新增 `test/token_auth_test.dart`（MockClient：四类调用都带 Bearer、
  轮换后即用新 token、无令牌不带 header 且 401 抛 401、health 公开）；
  `test/session_flow_test.dart` 用内存 token 预置 + `FakeApiClient.fetchAudioBytes`
  覆盖；`tool/record_episode.dart` 改为读 `WUSONG_DEVICE_TOKEN` 或
  `../server/data/dev-token.txt`（只进内存，不打印、不写 fixture），
  音频校验改为 `fetchAudioBytes` + WAV 头。`flutter test` **7/7 通过**，
  `flutter analyze` 通过（仅 2 条 pre-existing `material.dart` deprecated info）。
- **debug APK**：`flutter build apk --debug` **成功**（2026-12-09 07:22 UTC）：
  `build/app/outputs/flutter-apk/app-debug.apk`，157,662,603 字节，
  SHA-1 `2bb732f4d3afa85b89837b9831daa3982d0ce0e6`（slice 2 的是
  `81675f1b…`，151MB，已被覆盖）。构建中修了两个工具链问题：
  flutter_secure_storage 9.2.4 → 11.2.0（去掉 AGP 8.5.1 硬编码），以及
  `~/opt/cacerts-proxy.jks` 补导当前 Hatch egress CA（原 JKS 里根本没有）。

## 验证结果（2026-12-09，服务器重启后重验）

| 检查 | 结果 |
|---|---|
| `flutter analyze` | 通过，只有 2 条 info（`material.dart` 在 Flutter 3.50 被标记 deprecated，改用 `material_ui`；info 级，构建不受影响） |
| 真实联调 `dart run tool/record_episode.dart`（对运行中的 `:8080`，新二进制 max_tokens 2000） | **115 PASS / 0 FAIL**：两档各 8 轮，B01–B08 顺序、每轮 ≤ 3 句、选择数 2/3、8 条音频全部 200、第 9 轮 409、禁用词 0、fallback 0 |
| `flutter test`（`test/fixtures/episode-{3-4,5-6}.json` 回放） | **4/4 通过**：两档完整一集、句数、选择数、8 条音频 URL 下发、结尾 + 再讲一遍 |
| `flutter build apk --debug` | **成功**：`build/app/outputs/flutter-apk/app-debug.apk`，151MB，SHA-1 `81675f1bda92c9ff911be3c0cc1faa0e6c2dca94`，包名 `com.wusong.story.wusong_story`，minSdk 24 / targetSdk 36 |

**如实说明——没有真机验证**：本机无模拟器、无真机（`adb devices` 为空）。
音频只验证到 URL 下发与播放调用（headless 环境无平台音频通道），
语音识别（`speech_to_text`）只验证了按钮与匹配逻辑的单元测试，
**真机上的实际播放、录音识别、自动播放行为尚未验证**，需在设备上补测。

## 还缺什么（不在本 slice）

- 真机/模拟器实测（播放、语音、不同屏幕尺寸、横竖屏）。
- Release 签名与 Play 打包（现在只有 debug APK + debug 签名）。
- 持久化（会话只存内存）、SvelteKit/Tauri 壳、服务端 STT、CI。
- `material.dart` deprecated 的 2 条 info：后续可迁到 `material_ui`。
