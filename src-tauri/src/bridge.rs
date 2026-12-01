//! FluxScope 本地 HTTP 桥：把示波器数据暴露给 VS Code 面板/浏览器。
//!
//! 端点：
//!   GET  /                    内嵌深色示波器页面
//!   GET  /api/ports           串口列表
//!   GET  /api/viewport?...    视口数据（JSON: ViewportPayload）
//!   GET  /api/readout         当前读数
//!   POST /api/connect         {"port":"COM8","baud":115200}
//!   POST /api/disconnect      停止采集
//!   POST /api/replay          {"path":"...csv","speed":1.0}
//!   GET  /api/status          运行状态摘要

use fluxscope_core::engine::TelemetryEngine;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

const DEFAULT_PORT: u16 = 18080;

/// 在 base..base+9 中寻找可用端口，绑定成功返回实际端口（0 = 全部失败）。
pub fn spawn(engine: Arc<TelemetryEngine>, base: u16) -> u16 {
    for offset in 0..10u16 {
        let port = base.saturating_add(offset);
        match Server::http(("127.0.0.1", port)) {
            Ok(server) => {
                eprintln!("[bridge] listening on http://127.0.0.1:{port}/");
                write_discovery(port);
                std::thread::spawn(move || run(engine, server));
                return port;
            }
            Err(e) => eprintln!("[bridge] bind 127.0.0.1:{port} failed: {e}"),
        }
    }
    0
}

fn run(engine: Arc<TelemetryEngine>, server: Server) {
    for request in server.incoming_requests() {
        let _ = handle(&engine, request);
    }
}

/// 写一个发现文件，供 VS Code 插件/外部工具读取实际端口
fn write_discovery(port: u16) {
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        let dir = std::path::PathBuf::from(dir).join("X-HiBer-DebugStudio");
        let _ = std::fs::create_dir_all(&dir);
        let body = format!("{{\"port\":{port},\"url\":\"http://127.0.0.1:{port}/\"}}");
        let _ = std::fs::write(dir.join("bridge.json"), body);
    }
}

fn json_response(req: Request, code: u16, body: Value) {
    let data = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    let mut resp = Response::from_data(data).with_status_code(code);
    if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]) {
        resp.add_header(h);
    }
    if let Ok(h) = Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]) {
        resp.add_header(h);
    }
    let _ = req.respond(resp);
}

fn text_response(req: Request, code: u16, body: &'static str, content_type: &str) {
    let mut resp = Response::from_string(body).with_status_code(code);
    if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()) {
        resp.add_header(h);
    }
    if let Ok(h) = Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]) {
        resp.add_header(h);
    }
    let _ = req.respond(resp);
}

fn handle(engine: &Arc<TelemetryEngine>, mut req: Request) -> Result<(), ()> {
    let method = req.method().clone();
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();

    if method == Method::Options {
        let mut resp = Response::empty(204);
        for (k, v) in [
            (&b"Access-Control-Allow-Origin"[..], &b"*"[..]),
            (
                &b"Access-Control-Allow-Methods"[..],
                &b"GET, POST, OPTIONS"[..],
            ),
            (
                &b"Access-Control-Allow-Headers"[..],
                &b"Content-Type"[..],
            ),
        ] {
            if let Ok(h) = Header::from_bytes(k, v) {
                resp.add_header(h);
            }
        }
        return req.respond(resp).map_err(|_| ());
    }

    match (method.clone(), path.as_str()) {
        (Method::Get, "/") => {
            text_response(req, 200, SCOPE_HTML, "text/html; charset=utf-8");
        }
        (Method::Get, "/api/status") => {
            let streaming = engine.is_streaming.load(std::sync::atomic::Ordering::Relaxed);
            json_response(
                req,
                200,
                json!({
                    "ok": true,
                    "streaming": streaming,
                    "ports": TelemetryEngine::list_serial_ports(),
                }),
            );
        }
        (Method::Get, "/api/ports") => {
            json_response(
                req,
                200,
                json!({ "ok": true, "ports": TelemetryEngine::list_serial_ports() }),
            );
        }
        (Method::Get, "/api/viewport") => {
            let q = parse_query(&url);
            let pixels = q
                .get("pixels")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1000)
                .clamp(64, 8000);
            let tail = q
                .get("tail")
                .and_then(|v| v.parse::<f64>().ok())
                .or(Some(4.0));
            let payload = engine.query_viewport(None, None, pixels, tail, Some(0.98));
            let mut body = serde_json::to_value(&payload).unwrap_or_else(|_| json!({}));
            if let Value::Object(ref mut m) = body {
                m.insert("ok".into(), json!(true));
            }
            json_response(req, 200, body);
        }
        (Method::Get, "/api/readout") => {
            let snap = engine.query_readout_at(None);
            let mut body = serde_json::to_value(&snap).unwrap_or_else(|_| json!({}));
            if let Value::Object(ref mut m) = body {
                m.insert("ok".into(), json!(true));
            }
            json_response(req, 200, body);
        }
        (Method::Post, "/api/connect") => {
            let mut buf = String::new();
            let _ = req.as_reader().read_to_string(&mut buf);
            let v: Value = serde_json::from_str(&buf).unwrap_or_else(|_| json!({}));
            let port = v
                .get("port")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let baud = v.get("baud").and_then(|x| x.as_u64()).unwrap_or(115200) as u32;
            if port.is_empty() {
                json_response(req, 400, json!({ "ok": false, "error": "缺少 port" }));
            } else {
                match engine.start_serial(&port, baud) {
                    Ok(msg) => json_response(req, 200, json!({ "ok": true, "message": msg })),
                    Err(e) => json_response(req, 500, json!({ "ok": false, "error": e })),
                }
            }
        }
        (Method::Post, "/api/disconnect") => {
            engine.stop_streams();
            json_response(req, 200, json!({ "ok": true }));
        }
        (Method::Post, "/api/replay") => {
            let mut buf = String::new();
            let _ = req.as_reader().read_to_string(&mut buf);
            let v: Value = serde_json::from_str(&buf).unwrap_or_else(|_| json!({}));
            let path = v.get("path").and_then(|x| x.as_str()).unwrap_or("");
            let speed = v.get("speed").and_then(|x| x.as_f64()).unwrap_or(1.0);
            if path.is_empty() {
                json_response(req, 400, json!({ "ok": false, "error": "缺少 path" }));
            } else if !Path::new(path).exists() {
                json_response(req, 404, json!({ "ok": false, "error": "文件不存在" }));
            } else {
                match engine.start_csv_replay(Path::new(path), speed) {
                    Ok(msg) => json_response(req, 200, json!({ "ok": true, "message": msg })),
                    Err(e) => json_response(req, 500, json!({ "ok": false, "error": e })),
                }
            }
        }
        _ => text_response(req, 404, "not found", "text/plain; charset=utf-8"),
    }
    Ok(())
}

fn parse_query(url: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    if let Some(idx) = url.find('?') {
        for pair in url[idx + 1..].split('&') {
            let mut it = pair.splitn(2, '=');
            if let (Some(k), Some(v)) = (it.next(), it.next()) {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    map
}

pub fn default_port() -> u16 {
    DEFAULT_PORT
}

const SCOPE_HTML: &str = r##"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<title>FluxScope · 远程示波器</title>
<style>
  html,body{height:100%;margin:0;background:#14181e;color:#d9e2ec;font:12px/1.4 system-ui,"Segoe UI",sans-serif}
  .wrap{display:flex;flex-direction:column;height:100%}
  .bar{display:flex;align-items:center;gap:8px;padding:6px 10px;background:#1b2028;border-bottom:1px solid #2c3440}
  .bar b{color:#4ea1ff;font-size:13px}
  .bar .sp{flex:1}
  select,input,button{background:#0f1319;color:#d9e2ec;border:1px solid #39434f;border-radius:3px;padding:3px 6px;font-size:12px}
  button{cursor:pointer;background:#262e38}
  button.pri{background:#2d7dd2;border-color:#2d7dd2;color:#fff}
  .badge{border-radius:8px;padding:0 8px;font-size:11px}
  .on{background:#1f7a3a;color:#fff}.off{background:#5a6470;color:#fff}
  .legend{display:flex;flex-wrap:wrap;gap:10px;padding:4px 10px;background:#171c23;border-bottom:1px solid #232a33}
  .lg{display:flex;align-items:center;gap:5px}
  .dot{width:8px;height:8px;border-radius:50%}
  .val{font-family:Consolas,monospace;opacity:.85}
  canvas{flex:1;width:100%;display:block;background:#11161c}
  .hint{position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);color:#8b97a5;font-size:13px;pointer-events:none}
</style></head><body>
<div class="wrap">
  <div class="bar">
    <b>FluxScope</b>
    <span class="badge off" id="state">未连接</span>
    <select id="port"><option>正在扫描…</option></select>
    <input id="baud" value="115200" size="7">
    <button class="pri" id="conn">连接</button>
    <button id="disc">断开</button>
    <span class="sp"></span>
    <span class="val" id="meta"></span>
  </div>
  <div class="legend" id="legend"></div>
  <canvas id="cv"></canvas>
  <div class="hint" id="hint">选择串口后点击“连接”，或等待数据</div>
</div>
<script>
(function(){
  const $=id=>document.getElementById(id);
  const cv=$("cv"), ctx=cv.getContext("2d");
  let lastSeq=-1, plots=[], dpr=window.devicePixelRatio||1;
  function resize(){
    const w=cv.clientWidth||window.innerWidth;
    const h=Math.max(200, window.innerHeight - 78);
    cv.style.height=h+"px";
    cv.width=w*dpr; cv.height=h*dpr; ctx.setTransform(dpr,0,0,dpr,0,0); lastSeq=-1;
    draw();
  }
  window.addEventListener("resize", resize);
  async function api(path, opts){ const r=await fetch(path, opts||{}); return r.json(); }
  async function ports(){
    try{ const r=await api("/api/ports"); const sel=$("port"); const cur=sel.value;
      sel.innerHTML="";
      const list=(r.ports||[]).map(p=>p.port||p.port_name||p.name||"").filter(Boolean);
      if(!list.length){ sel.innerHTML="<option value=''>无可用串口</option>"; return; }
      for(const p of list){ const o=document.createElement("option"); o.textContent=p; o.value=p; sel.appendChild(o); }
      if(cur) sel.value=cur;
    }catch(e){}
  }
  ports(); setInterval(ports, 4000);
  $("conn").onclick=async()=>{ const port=$("port").value, baud=parseInt($("baud").value||"115200",10);
    const r=await api("/api/connect",{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify({port,baud})});
    $("hint").textContent=r.ok?"":(r.error||""); };
  $("disc").onclick=async()=>{ await api("/api/disconnect",{method:"POST"}); };
  function draw(){
    const w=cv.clientWidth, h=cv.clientHeight;
    ctx.clearRect(0,0,w,h);
    if(!plots.length){ $("hint").style.display="block"; return; }
    $("hint").style.display="none";
    const groups={};
    for(const t of plots){ (groups[t.plot_id||"main"]=groups[t.plot_id||"main"]||[]).push(t); }
    const ids=Object.keys(groups); const gh=h/ids.length;
    ids.forEach((id,gi)=>{
      const top=gi*gh, ph=gh-6;
      ctx.strokeStyle="#232a33"; ctx.beginPath(); ctx.moveTo(0,top+gh-1); ctx.lineTo(w,top+gh-1); ctx.stroke();
      let mn=Infinity,mx=-Infinity;
      for(const t of groups[id]) for(const v of t.y){ if(v<mn)mn=v; if(v>mx)mx=v; }
      if(!isFinite(mn)) return;
      if(mx-mn<1e-9){ mx=mn+1; mn-=1; }
      for(const t of groups[id]){
        const n=t.y.length; if(!n) continue;
        ctx.strokeStyle=t.color||"#4ea1ff"; ctx.lineWidth=t.width||1.4; ctx.beginPath();
        for(let i=0;i<n;i++){
          const x=i/(n-1||1)*w;
          const y=top+ph-((t.y[i]-mn)/(mx-mn))*ph;
          i?ctx.lineTo(x,y):ctx.moveTo(x,y);
        }
        ctx.stroke();
      }
    });
  }
  async function tick(){
    try{
      const r=await api("/api/viewport?pixels="+Math.max(200,Math.floor(cv.clientWidth))+"&tail=4");
      if(r.ok){
        $("state").textContent=r.is_streaming?"采集中":"空闲";
        $("state").className="badge "+(r.is_streaming?"on":"off");
        $("meta").textContent=(r.buffered_frames||0)+" 帧 · "+(r.sample_rate_hz?r.sample_rate_hz.toFixed(0):"0")+" Hz · "+(r.source_label||"");
        plots=r.traces||[];
        const keys=Object.keys(r.channel_vals||{});
        $("legend").innerHTML=keys.map(k=>{
          const tr=plots.find(t=>t.key===k)||{};
          return '<span class="lg"><span class="dot" style="background:'+(tr.color||"#4ea1ff")+'"></span>'+
                 k+' <span class="val">'+(r.channel_vals[k]).toFixed(3)+'</span></span>';
        }).join("");
        if(r.data_seq!==lastSeq || r.traces){ lastSeq=r.data_seq; draw(); }
      }
    }catch(e){}
  }
  resize(); setInterval(tick,150); tick();
})();
</script>
</body></html>"##;
