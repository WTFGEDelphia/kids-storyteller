# 武松打虎 · 桌面客户端（Tauri + SvelteKit，slice B）

儿童 AI 讲故事的桌面端：SvelteKit 前端 + Tauri（Rust）壳，跑在 Windows / macOS / Linux 上。

> 架构 v1.6 冻结基线定的桌面客户端就是 Tauri + SvelteKit。本 slice
> 把已有的 Web 客户端（`mvp/clients/web`，静态 HTML/JS）原样移植成
> SvelteKit 应用、套上 Tauri 壳；**Web 客户端本身没有改**。

## 与 Web 客户端的对应关系

| Web 客户端（`mvp/clients/web`） | 桌面客户端（本目录） |
|---|---|
| `index.html` 三个画面：开始 / 讲故事 / 结尾 | `src/routes/+page.svelte` 同样三个画面 |
| `app.js` 会话、轮次、音频、语音（辅助） | `src/lib/api.js`（API 层）+ `+page.svelte`（界面） |
| `styles.css` 大字体、大按钮、暖黄底 | `src/app.css`（`styles.css` 原样移植 + 服务器地址设置样式） |
| `API_BASE = ""`（同源） | 服务器地址可配置，默认 `http://localhost:8080`，存在 localStorage 的 `wusong_server_url` 键 |
| 令牌存 `localStorage` 的 `wusong_device_token` 键 | 同键，同一台机器上两个客户端可共用令牌与续讲会话（`wusong_session_id` 同键） |
| 续讲 `GET /api/sessions/{id}` | 相同 |
| 音频：fetch + Bearer 取 blob → object URL | 相同（令牌绝不放进 URL） |

行为差异只有两处：

1. **服务器地址可改**：Tauri 壳跑在 `tauri://localhost` 上、没有同源后端，
   所以默认地址必须是绝对地址 `http://localhost:8080`。开始屏“家长设置：
   服务器地址”里可以改成别的地址（例如服务器在另一台电脑上），保存后
   立即重新检查连接；“恢复默认”回到 `http://localhost:8080`。
2. **随时说话 + 自动播放**：与 Web 客户端同一行为（自动播 + 随时插话，
   见 `mvp/clients/web/README.md`）。桌面端用 MediaRecorder + 服务端 STT
   实现按住说话（`src/lib/api.js` 的 `postStt` / `blobToBase64`，轮次走
   `postTurn` 的 `child_text`），不再是 Web Speech API 占位。注意：Tauri
   webview 里麦克风权限与 MediaRecorder 支持尚未在真机上实测，见下文
   “未验证项”。

服务端 API 契约见 `mvp/clients/web/README.md`（health / sessions / turns / audio）。
客户端不含任何 API key；所有讲故事内容都来自服务端。

## 文件

| 文件 | 作用 |
|---|---|
| `package.json` / `svelte.config.js` / `vite.config.js` | SvelteKit（adapter-static，单页应用，fallback 到 `index.html`） |
| `src/routes/+page.svelte` | 三个画面（开始 / 讲故事 / 结尾） |
| `src/routes/+layout.svelte` | 引入全局样式 |
| `src/lib/api.js` | API 层：健康检查、会话、轮次、音频、STT、令牌与服务器地址存储 |
| `src/app.css` | 样式（由 `styles.css` 移植） |
| `src-tauri/Cargo.toml` / `src/main.rs` | Tauri 壳（Rust），只负责开窗口、加载前端静态产物 |
| `src-tauri/tauri.conf.json` | Tauri 配置：窗口 900×800、dev 端口 1420、打包目标 all、**无签名**；WiX 语言 `zh-CN`（产品名是中文，MSI 数据库代码页必须是 936 而非默认的 1252，否则 WiX light 报 LGHT0311，见 `mvp/SLICE-B-REPORT.md`） |
| `src-tauri/capabilities/default.json` | 权限：只开 `core:default`（应用不用任何 Tauri JS API，直接 fetch 调服务端） |
| `src-tauri/icons/` | 应用图标（暖黄底 + 虎纹，PIL 生成） |
| `test/verify-build.sh` | 构建产物检查（见下） |

## 运行方式

前置：Node ≥ 20（本机 `node --version` 为 24）、Rust 稳定版。Linux 上
`cargo check` / `cargo tauri build` 还需要系统库（见“Linux 系统库”一节）。

```bash
cd mvp/clients/desktop
npm install

# 方式 A：开发模式（前端热重载 + Tauri 窗口）
npm run tauri dev

# 方式 B：只跑前端（浏览器里看，不开 Tauri 窗口）
npm run dev          # http://localhost:1420

# 方式 C：打包（产物在 src-tauri/target/release/bundle/）
npm run tauri build
```

无论哪种方式，都要先启动服务端（默认 `http://localhost:8080`）：

```bash
cd mvp/server
./start.sh           # 监听 :8080
```

再在客户端“家长设置”里粘贴家长签发的设备令牌（以 `wusong_` 开头）。

## Linux 系统库（只影响本机 `cargo check` / 打包，不影响 CI 的 Windows 构建）

Tauri 的 webview（webkit2gtk）需要系统开发库。本机（Ubuntu 24.04）没有
装这些库、也没有 sudo，所以用“下载 .deb、解包到 `~/opt/tauri-sysdeps`”
的方式提供头文件与 `.pc`，不改系统：

```bash
# 见 ~/opt/tauri-sysdeps/resolve_deps.py（下载 libgtk-3-dev、
# libwebkit2gtk-4.1-dev、libappindicator3-dev、librsvg2-dev 的依赖闭包）
cd ~/opt/tauri-sysdeps
python3 resolve_deps.py
# 解包后用下面的环境变量再 cargo check（见 SLICE-B-REPORT.md）
```

## 检查

```bash
cd mvp/clients/desktop
npm run build        # SvelteKit 构建（adapter-static → build/）
npm run check        # svelte-check（0 errors / 0 warnings）
./test/verify-build.sh   # 构建产物检查：index.html + 关键文案 + API 调用
cd src-tauri
cargo check          # Tauri 壳类型检查（Linux 需先配好系统库，见上）
```

## CI

`.github/workflows/ci.yml` 的 `desktop` 作业在 `windows-latest` 上构建：

1. `npm ci` + `npm run build`（SvelteKit 前端）
2. `npm run tauri build`（Tauri Windows 打包，**无签名**：没有 Apple Developer
   账号，也没有 Windows 签名证书；产物为未签名的 `.msi` / `.exe`）

Windows  runner 自带 WebView2，不需要额外装系统库。

## 未验证项

- **Tauri webview 里的麦克风**：MediaRecorder + getUserMedia 在 WebView2
  里是否能拿到麦克风、按住说话是否真能录音，尚未在真机 Windows 上实测。
  代码走的是与 Web 客户端同一流程（`postStt` + `child_text`），CI 只验证
  构建产物包含这些调用，不验证真机录音。请 fei 在 Windows 上点一遍。
- **真实浏览器里的自动播放**：自动播依赖录音播完的 `ended` 事件；若
  浏览器拦截自动播放，客户端用 10 秒兜底延迟继续讲，但孩子听不到声音，
  仍需点“播放”。Web 端的 jsdom 验证见 `mvp/clients/web/test/verify-autoplay.js`。
