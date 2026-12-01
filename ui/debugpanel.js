/* X-HiBer NeoKeil Debug 停靠面板：Rust 后端拉起 sidecar，面板停靠在右侧读值抽屉右边 */
(() => {
  const panel = document.getElementById("nkd-panel");
  const frame = document.getElementById("nkd-frame");
  const btn = document.getElementById("btnNeoKeil");
  const led = document.getElementById("ledNeoKeil");
  const urlText = document.getElementById("nkd-url");
  const closeBtn = document.getElementById("nkd-close");
  const resizer = document.getElementById("nkd-resizer");
  if (!panel || !frame || !btn) return;

  // 底部堆叠：把 pages-host 包进 .main-col，调试面板作为其下方子项，
  // 右侧读值抽屉保持完整可见，波形区只缩放高度、不缩窄。
  const workspace = document.querySelector(".workspace-body");
  const pagesHost = document.querySelector(".pages-host");
  if (workspace && pagesHost) {
    let col = workspace.querySelector(".main-col");
    if (!col) {
      col = document.createElement("div");
      col.className = "main-col";
      workspace.insertBefore(col, pagesHost);
      col.appendChild(pagesHost);
    }
    if (panel.parentElement !== col) col.appendChild(panel);
  }

  const invoke = (cmd, args) => {
    const t = window.__TAURI__;
    if (t && t.core && t.core.invoke) return t.core.invoke(cmd, args || {});
    if (t && t.invoke) return t.invoke(cmd, args || {});
    return Promise.reject(new Error("Tauri API 不可用（请在桌面版中使用）"));
  };

  let port = 0;
  let busy = false;

  // 高度记忆
  const HEIGHT_KEY = "nkd.height";
  const savedH = parseInt(localStorage.getItem(HEIGHT_KEY) || "0", 10);
  if (savedH > 0) panel.style.setProperty("--nkd-h", savedH + "px");

  async function ensureBackend() {
    if (port) return port;
    const r = await invoke("neokeil_start");
    port = r.port;
    frame.src = `http://127.0.0.1:${port}/?theme=dark`;
    urlText.textContent = `127.0.0.1:${port}`;
    return port;
  }

  async function open() {
    if (!panel.classList.contains("nkd-hidden")) return;
    await ensureBackend();
    panel.classList.remove("nkd-hidden");
    btn.classList.add("is-active");
    localStorage.setItem("nkd.open", "1");
  }

  function close() {
    panel.classList.add("nkd-hidden");
    btn.classList.remove("is-active");
    localStorage.setItem("nkd.open", "0");
  }

  async function toggle() {
    if (busy) return;
    busy = true;
    try {
      if (panel.classList.contains("nkd-hidden")) await open();
      else close();
    } catch (e) {
      console.error("NeoKeil 启动失败", e);
      urlText.textContent = String(e && e.message ? e.message : e);
    } finally {
      busy = false;
    }
  }

  btn.addEventListener("click", toggle);
  if (closeBtn) closeBtn.addEventListener("click", close);

  // 拖拽调高（顶部边缘）
  if (resizer) {
    let dragging = false;
    let startY = 0;
    let startH = 0;
    resizer.addEventListener("mousedown", (e) => {
      dragging = true;
      startY = e.clientY;
      startH = panel.getBoundingClientRect().height;
      document.body.classList.add("nkd-resizing");
      e.preventDefault();
    });
    window.addEventListener("mousemove", (e) => {
      if (!dragging) return;
      const max = Math.floor(window.innerHeight * 0.78);
      const h = Math.min(max, Math.max(180, startH + (startY - e.clientY)));
      panel.style.setProperty("--nkd-h", h + "px");
    });
    window.addEventListener("mouseup", () => {
      if (!dragging) return;
      dragging = false;
      document.body.classList.remove("nkd-resizing");
      const h = Math.round(panel.getBoundingClientRect().height);
      localStorage.setItem(HEIGHT_KEY, String(h));
    });
  }

  // 供 Rust 端 eval 调用（--open-debug / 自动化）
  window.__NKD__ = { open, close, toggle, ensureBackend, getPort: () => port };

  // 启动后预拉起 sidecar
  setTimeout(() => {
    ensureBackend().catch((e) => console.warn("NeoKeil 后端预启动失败", e));
  }, 800);

  // --open-debug / 上次保持打开
  setTimeout(async () => {
    try {
      const boot = await invoke("get_bootstrap");
      const wantOpen = (boot && boot.open_debug) || localStorage.getItem("nkd.open") === "1";
      if (wantOpen) await open();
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
