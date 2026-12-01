/* NeoKeil 集成：FluxScope 右下角状态胶囊（轮询 X-HiBer NeoKeil Debug 后端） */
(() => {
  const DEFAULT_URL = "http://127.0.0.1:7890";
  const bar = document.getElementById("neokeil-bar");
  if (!bar) return;

  const dot = bar.querySelector(".nk-dot");
  const label = bar.querySelector(".nk-text");
  const LABEL = { running: "NeoKeil RUN", stopped: "NeoKeil STOP", exited: "NeoKeil EXIT", disconnected: "NeoKeil OFF" };

  const apiUrl = () => localStorage.getItem("neokeil.url") || DEFAULT_URL;

  async function poll() {
    let ctrl = null;
    let timer = null;
    try {
      ctrl = new AbortController();
      timer = setTimeout(() => ctrl.abort(), 1500);
      const resp = await fetch(apiUrl() + "/api/rpc", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ method: "status", params: {} }),
        signal: ctrl.signal,
      });
      const json = await resp.json();
      const state = (json && json.data && json.data.state) || "disconnected";
      dot.className = "nk-dot " + state;
      label.textContent = LABEL[state] || ("NeoKeil " + state);
      bar.title = (json && json.data && json.data.location) || "点击复制 NeoKeil 地址，右键修改";
    } catch (e) {
      dot.className = "nk-dot off";
      label.textContent = "NeoKeil OFF";
      bar.title = "NeoKeil 后端未启动（默认 " + DEFAULT_URL + "）";
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  bar.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(apiUrl());
      const old = label.textContent;
      label.textContent = "已复制地址";
      setTimeout(() => (label.textContent = old), 1200);
    } catch (e) {
      /* 忽略 */
    }
  });

  bar.addEventListener("dblclick", () => {
    window.open(apiUrl(), "_blank", "noopener,noreferrer");
  });

  bar.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const v = window.prompt("NeoKeil 后端地址", apiUrl());
    if (v && v.trim()) {
      localStorage.setItem("neokeil.url", v.trim());
      poll();
    }
  });

  poll();
  setInterval(poll, 1500);
})();
