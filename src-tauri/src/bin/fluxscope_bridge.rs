// 无 GUI 的 FluxScope 数据桥：供 VS Code 扩展内嵌示波器使用。
// 只依赖 fluxscope_core 的引擎与 tiny_http，不启动 Tauri/WebView。
#[path = "../bridge.rs"]
mod bridge;

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut port: u16 = 18080;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--port" && i + 1 < args.len() {
            port = args[i + 1].parse().unwrap_or(port);
            i += 1;
        }
        i += 1;
    }

    let profile = fluxscope_core::models::StudioProfile::load_or_default(None);
    let engine = fluxscope_core::engine::TelemetryEngine::new(profile);
    let actual = bridge::spawn(engine, port);
    if actual == 0 {
        eprintln!("[fluxscope-bridge] no free port near {port}");
        std::process::exit(1);
    }
    println!("{{\"ready\":true,\"port\":{actual}}}");
    let _ = std::io::stdout().flush();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
