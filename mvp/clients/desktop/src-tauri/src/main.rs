// 武松打虎 · 儿童 AI 讲故事桌面客户端（Tauri 壳）
//
// 壳本身不含任何业务逻辑：界面是 SvelteKit 静态产物（../build），
// 所有讲故事内容都来自服务端（默认 http://localhost:8080，可在
// 客户端“家长设置：服务器地址”里改）。客户端不含任何 API key；
// 设备令牌存在本机 localStorage，绝不写死进代码。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
