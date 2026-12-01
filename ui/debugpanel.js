/* X-HiBer NeoKeil Debug 内嵌面板：Rust 后端拉起 sidecar，面板用 iframe 嵌入 */
(() => {
  const panel = document.getElementById("nkd-panel");
  const frame = document.getElementById("nkd-frame");
  const btn = document.getElementById("btnNeoKeil");
  const led = document.getElementById("ledNeoKeil");
  const urlText = document.getElementById("nkd-url");
  const closeBtn = document.getElementById("nkd-close");
  if (!panel || !frame || !btn) return;

  const invoke = (cmd, args) => {
    const t = window.__TAURI__;
    if (t && t.core && t.core.invoke) return t.core.invoke(cmd, args || {});
    if (t && t.invoke) return t.invoke(cmd, args || {});
    return Promise.reject(new Error("Tauri API 不可用（请在桌面版中使用）"));
  };

  let port = 0;
  let busy = false;

  async function ensureBackend() {
    if (port) return port;
    const r = await invoke("neokeil_start");
    port = r.port;
    frame.src = `http://127.0.0.1:${port}/?theme=dark`;
    urlText.textContent = `127.0.0.1:${port}`;
    return port;
  }

  async function toggle() {
    if (busy) return;
    busy = true;
    try {
      if (panel.classList.contains("nkd-hidden")) {
        await ensureBackend();
        panel.classList.remove("nkd-hidden");
        btn.classList.add("is-active");
      } else {
        panel.classList.add("nkd-hidden");
        btn.classList.remove("is-active");
      }
    } catch (e) {
      console.error("NeoKeil 启动失败", e);
      urlText.textContent = String(e && e.message ? e.message : e);
    } finally {
      busy = false;
    }
  }

  btn.addEventListener("click", toggle);
  if (closeBtn) {
    closeBtn.addEventListener("click", () => {
      panel.classList.add("nkd-hidden");
      btn.classList.remove("is-active");
    });
  }

  // 启动后预拉起 sidecar，保证“一个 GUI 内随时可调试”
  setTimeout(() => {
    ensureBackend().catch((e) => console.warn("NeoKeil 后端预启动失败", e));
  }, 800);

  // 支持以 --open-debug 启动时直接展开调试面板（便于自动化/固定布局）
  setTimeout(async () => {
    try {
      const boot = await invoke("get_bootstrap");
      if (boot && boot.open_debug && panel.classList.contains("nkd-hidden")) {
        await ensureBackend();
        panel.classList.remove("nkd-hidden");
        btn.classList.add("is-active");
      }
    } catch (e) {
      /* 忽略 */
    }
  }, 1200);

  setInterval(async () => {
    try {
      const s = await invoke("neokeil_status");
      if (s.running && s.port) port = s.port;
      if (led) led.style.background = s.running ? "#22b14c" : "transparent";
    } catch (e) {
      /* 非 Tauri 环境忽略 */
    }
  }, 2500);
})();
