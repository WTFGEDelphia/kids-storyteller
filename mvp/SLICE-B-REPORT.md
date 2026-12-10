# Slice B 报告：Tauri + SvelteKit 桌面壳（2026-12-10）

> 架构 v1.6 冻结基线定的桌面客户端。Web 客户端（`mvp/clients/web`）**没有改**；
> 本 slice 是把它的三个画面与 API 契约移植成 SvelteKit 应用、套上 Tauri 壳。

## 做了什么

- `mvp/clients/desktop/`：SvelteKit（adapter-static，单页应用）+ Tauri 2 壳。
  - `src/routes/+page.svelte`：开始（年龄选择）/ 讲故事 / 结尾，与 Web 客户端一一对应。
  - `src/lib/api.js`：API 层（health / sessions / turns / audio），Bearer 认证、
    音频 fetch + Bearer 取 blob，令牌绝不放进 URL。
  - `src/app.css`：`styles.css` 原样移植 + 服务器地址设置样式。
  - 服务器地址**可配置**：默认 `http://localhost:8080`，存在 localStorage 的
    `wusong_server_url` 键；开始屏“家长设置：服务器地址”可改、可恢复默认。
    （Tauri 壳跑在 `tauri://localhost` 上、没有同源后端，所以不能用 Web 客户端的同源 `""`。）
  - 令牌与续讲会话与 Web 客户端**同键**（`wusong_device_token` / `wusong_session_id`），
    同一台机器上两个客户端可共用。
  - 语音（辅助）与 Web 客户端同一占位逻辑（只高亮、不自动推进）；Tauri webview
    一般不支持 Web Speech API，按钮会显示“此浏览器不支持语音”。
  - `src-tauri/`：Tauri 2 壳（`main.rs` 只开窗口）、`tauri.conf.json`（窗口 900×800、
    dev 端口 1420、打包目标 all、**无签名**）、`capabilities/default.json`
    （只开 `core:default`；应用不用任何 Tauri JS API，直接 fetch 调服务端，
    服务端开着 permissive CORS）、PIL 生成的应用图标。
- `.github/workflows/ci.yml`：新增 `desktop` 作业（`windows-latest`）：
  `npm ci` → `npm run check` → `npm run build` → `verify-build.sh` →
  `npm run tauri build`（无签名；Windows runner 自带 WebView2）。
- `mvp/clients/desktop/test/verify-build.sh`：构建产物检查（18 项，见下）。

## 本地验证（Linux VM）

- `npm run build`：通过（SvelteKit，`build/` 含 `index.html` + JS bundle）。
- `npm run check`（svelte-check）：0 errors / 0 warnings。
- `./test/verify-build.sh`：18/18 PASS。
- 桩联调：`mvp/clients/web/test/stub-server.py`（:8080）+ `python -m http.server` 伺服
  `build/`（:8931）：`GET /api/health` → `{"status":"ok","version":"0.2"}`；
  `POST /api/sessions` → 会话 `stub-d5a7ac17`；`POST .../turns`（`choice_id=start`）→
  B01 文本 + 2 个选项；`GET /api/audio/B01.wav` → 200 `audio/wav`；`build/` 首页 200。
  （桩服务器与静态服务器验证后已停掉，:8080 / :8931 均已释放。）
- `cargo check`（Tauri 壳）：**通过**。Tauri v2.13.0，`Finished dev profile in 2m 43s`，
  exit 0（用 `~/opt/tauri-sysdeps` 的 `PKG_CONFIG_PATH`，见上）。
  注意：`cargo check` 只做类型检查，不链接、不跑 GUI；真实窗口与 Windows 打包由 CI 验证。

## Linux 系统库（只影响本机 cargo check，不影响 CI 的 Windows 构建）

本机没有 webkit2gtk/gtk 开发库、也没有 sudo，所以用“下载 .deb、解包到
`~/opt/tauri-sysdeps`”的方式提供头文件与 `.pc`，不改系统。
`~/opt/tauri-sysdeps/resolve_deps.py` 从 archive.ubuntu.com 拉了
`libgtk-3-dev` / `libwebkit2gtk-4.1-dev` / `libappindicator3-dev` / `librsvg2-dev`
的依赖闭包（409 个包，0 失败），解包到 `~/opt/tauri-sysdeps/root`（766M），
`.pc` 的 `prefix=/usr` 已改写为该目录；再用

```bash
export PKG_CONFIG_PATH=/home/hatch/opt/tauri-sysdeps/root/usr/lib/x86_64-linux-gnu/pkgconfig:/home/hatch/opt/tauri-sysdeps/root/usr/share/pkgconfig
cargo check   # 在 mvp/clients/desktop/src-tauri
```

## 未验证项

- 真实 Tauri 窗口里的点击流程（无头 VM 没有图形界面/浏览器，需在 Windows 或
  带桌面的 Linux 上人工点一遍：开始 → 8 节 → 结尾，含令牌保存、续讲、服务器地址切换）。
- 桌面壳对**真实 Rust server** 的联调（本 slice 只对桩做过 API 契约验证；
  真实 server 的 `:8080` 联调与 B01–B08 全程待补）。
- Windows 打包产物（`.msi` / `.exe`）的实际安装运行——由 CI 的 `desktop` 作业验证。

## 提交与 CI

- Commit：`e01376a3f2874e6e8ccec418a4e5b36299e9360c`（一个 commit；初版 `7ec70d2`、
  WiX 修复 amend 后 `7663e6e`、本报告定稿 amend 后 `e01376a`；remote main
  与本地 HEAD 一致，tree `172ac2ed8e8c15f03e17b2af2307e7a50baf9cb8` 已验证）。
  `e01376a` 与 `7663e6e` 的唯一差别是本报告文件的文字。
- CI run 4（初版 `7ec70d2`）：https://github.com/WTFGEDelphia/kids-storyteller/actions/runs/48467261692
  **failure**：Rust / Flutter / macOS / Content 均 success，只有
  `Tauri desktop (Windows, unsigned)` 在 `npm run tauri build` 失败。
  Rust release 构建本身 3m 50s 通过；失败在 WiX MSI 打包（`light.exe`
  `LGHT0311`）：产品名“武松打虎 · 儿童 AI 讲故事”是中文，MSI 数据库
  默认代码页 1252 装不下中文。修复：`tauri.conf.json` 加
  `bundle.windows.wix.language: "zh-CN"`（MSI 语言 2052 → 代码页 936），
  产品名保持中文。
- CI run 5（修复后 `7663e6e`）：https://github.com/WTFGEDelphia/kids-storyteller/actions/runs/48468795937
  **success**：5 个作业全部 success（Rust server、Flutter Android、
  Content validation、macOS / iOS、Tauri desktop (Windows, unsigned)）。
- CI run 6（最终 `e01376a`）：https://github.com/WTFGEDelphia/kids-storyteller/actions/runs/48470167342
  **success**：5 个作业全部 success。Windows 上 SvelteKit 前端构建 +
  Tauri 打包（未签名 `.msi` / `.exe`）均通过。
