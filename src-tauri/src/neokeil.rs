//! NeoKeil 调试后端（sidecar）管理：随主窗口一起启动，无控制台窗口。
//!
//! 集成方式：X-HiBer-DebugStudio 的 Rust 后端拉起 `neokeil-debug.exe`（隐藏窗口），
//! 前端通过 `neokeil_start` 拿到端口后，把调试面板 iframe 指向该端口。

use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::State;

pub struct NeoKeilState {
    child: Mutex<Option<Child>>,
    port: Mutex<Option<u16>>,
}

impl Default for NeoKeilState {
    fn default() -> Self {
        Self {
            child: Mutex::new(None),
            port: Mutex::new(None),
        }
    }
}

impl NeoKeilState {
    pub fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        *self.port.lock().unwrap() = None;
    }

    /// 可执行文件查找顺序：应用同目录 → 开发目录（K:/Hardware 布局）
    fn backend_path() -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("neokeil-debug.exe"));
                candidates.push(dir.join("neokeil-debug"));
            }
        }
        if let Some(manifest) = option_env!("CARGO_MANIFEST_DIR") {
            let base = PathBuf::from(manifest);
            for rel in [
                "../../X-HiBer-NeoKeilDebug/build/neokeil-debug.exe",
                "../../../X-HiBer-NeoKeilDebug/build/neokeil-debug.exe",
            ] {
                candidates.push(base.join(rel));
            }
        }
        candidates.into_iter().find(|p| p.exists())
    }
}

#[tauri::command]
pub fn neokeil_start(state: State<'_, NeoKeilState>) -> Result<Value, String> {
    if let Some(p) = *state.port.lock().unwrap() {
        return Ok(json!({ "running": true, "port": p, "url": format!("http://127.0.0.1:{}/", p) }));
    }

    let exe = NeoKeilState::backend_path()
        .ok_or_else(|| "找不到 neokeil-debug.exe（应与主程序放在同一目录）".to_string())?;

    let mut cmd = Command::new(&exe);
    cmd.arg("--port")
        .arg("0")
        .arg("--hide-console")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动调试后端失败: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取调试后端输出".to_string())?;

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let deadline = Duration::from_secs(15);
    let start = Instant::now();
    let mut port: Option<u16> = None;
    while start.elapsed() < deadline {
        let remain = deadline.saturating_sub(start.elapsed());
        match rx.recv_timeout(remain) {
            Ok(line) => {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    let ready = v.get("ready").and_then(|x| x.as_bool()).unwrap_or(false);
                    if ready {
                        if let Some(p) = v.get("port").and_then(|x| x.as_u64()) {
                            port = Some(p as u16);
                            break;
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }

    let p = match port {
        Some(p) => p,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("调试后端未在 15 秒内就绪".to_string());
        }
    };

    *state.port.lock().unwrap() = Some(p);
    *state.child.lock().unwrap() = Some(child);

    // 继续排空 stdout，避免后端写满管道阻塞
    std::thread::spawn(move || loop {
        if rx.recv_timeout(Duration::from_secs(60)).is_err() {
            continue;
        }
    });

    Ok(json!({ "running": true, "port": p, "url": format!("http://127.0.0.1:{}/", p) }))
}

#[tauri::command]
pub fn neokeil_stop(state: State<'_, NeoKeilState>) -> Value {
    state.stop();
    json!({ "running": false })
}

#[tauri::command]
pub fn neokeil_status(state: State<'_, NeoKeilState>) -> Value {
    let p = *state.port.lock().unwrap();
    json!({ "running": p.is_some(), "port": p })
}
