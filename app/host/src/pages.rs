//! Trang HTML nội tuyến cho xác thực ghép nối và thông báo liên kết hết hạn.

pub fn root_html(ip: &str, port: u16) -> String {
    format!(
        r#"<!DOCTYPE html><html lang='vi'><head><meta charset='UTF-8'>
<meta name='viewport' content='width=device-width,initial-scale=1'>
<title>MeRemote</title>
<style>body{{font-family:system-ui,-apple-system,sans-serif;background:#0d1424;
color:#f1f5f9;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}}
.card{{background:#162138;border:1px solid rgba(148,163,184,.18);border-radius:14px;
padding:24px 28px;max-width:440px;width:90%;box-shadow:0 12px 32px rgba(2,6,23,.55)}}
h2{{margin:0 0 12px;font-size:20px}}p{{margin:8px 0;font-size:13.5px;color:#cbd5e1}}
code{{background:#1c2a46;padding:2px 6px;border-radius:6px;color:#60a5fa}}
a{{display:inline-block;margin-top:12px;padding:10px 16px;background:#3b82f6;color:#fff;
text-decoration:none;border-radius:10px;font-weight:600;font-size:13.5px}}</style></head>
<body><div class='card'><h2>MeRemote</h2>
<p>Máy chủ đang chạy tại cổng <code>{port}</code></p>
<p>Địa chỉ mạng nội bộ: <code>{ip}</code></p>
<a href='/web/controller.html'>Mở trang điều khiển</a></div></body></html>"#
    )
}

pub const INVALID_DEVICE_HTML: &str = r#"<!DOCTYPE html><html lang='vi'><head><meta charset='UTF-8'>
<meta name='viewport' content='width=device-width,initial-scale=1'><title>MeRemote</title>
<style>body{font-family:system-ui;background:#0d1424;color:#f1f5f9;display:flex;align-items:center;
justify-content:center;min-height:100vh;margin:0;padding:16px}.card{background:#162138;
border:1px solid rgba(148,163,184,.2);border-radius:16px;padding:24px;max-width:360px;text-align:center}
h2{margin:0 0 8px}p{color:#94a3b8;font-size:13.5px;margin:0}</style></head>
<body><div class='card'><h2>MeRemote</h2>
<p>Liên kết thiết bị này không còn tồn tại hoặc đã bị xóa. Hãy quét mã QR mới trên máy tính.</p>
</div></body></html>"#;

pub const JOIN_PAGE_HTML: &str = r#"<!DOCTYPE html>
<html lang="vi">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MeRemote</title>
<style>
:root{--nen:#0d1424;--the:#162138;--phu:#1c2a46;--vien:rgba(148,163,184,.2);--nhan:#3b82f6;--nhan-h:#2563eb;--chu:#f1f5f9;--mo:#94a3b8;--ok:#22c55e;--loi:#ef4444}
*{box-sizing:border-box}
body{font-family:system-ui,-apple-system,Segoe UI,Roboto,sans-serif;background:var(--nen);color:var(--chu);display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;padding:16px}
.card{background:var(--the);border:1px solid var(--vien);border-radius:16px;padding:24px;text-align:center;max-width:360px;width:100%;box-shadow:0 12px 32px rgba(2,6,23,.55)}
.logo{width:44px;height:44px;border-radius:10px;margin-bottom:8px}
h1{font-size:20px;margin:0 0 8px;font-weight:700}
input{width:100%;padding:12px;border-radius:10px;border:1px solid var(--vien);background:var(--phu);color:var(--chu);font-size:22px;letter-spacing:8px;margin:14px 0;text-align:center;font-variant-numeric:tabular-nums;outline:none;transition:border-color .18s}
input:focus{border-color:var(--nhan)}
button{width:100%;padding:12px;border:none;border-radius:10px;background:var(--nhan);color:#fff;font-weight:700;font-size:13.5px;cursor:pointer;transition:background .18s,transform .15s}
button:hover{background:var(--nhan-h);transform:translateY(-1px)}
.msg{font-size:13.5px;color:var(--mo);margin-top:8px;line-height:1.45}
.msg.err{color:var(--loi)}
.msg.ok{color:var(--ok)}
.hidden{display:none}
.spinner{width:28px;height:28px;border:3px solid rgba(148,163,184,.25);border-top-color:var(--nhan);border-radius:50%;margin:14px auto;animation:spin .8s linear infinite}
@keyframes spin{to{transform:rotate(360deg)}}
</style>
</head>
<body>
<div class="card">
  <img src="/icon.png" alt="MeRemote" class="logo">
  <h1>MeRemote</h1>
  <div id="status" class="msg">Đang kết nối tới máy chủ</div>
  <div id="waitBox" class="hidden"><div class="spinner"></div></div>
  <div id="codeBox" class="hidden">
    <input id="code" type="text" inputmode="numeric" maxlength="6" placeholder="000000" autocomplete="one-time-code">
    <button id="btn">Xác nhận kết nối</button>
  </div>
</div>
<script>
const slug = location.pathname.replace(/^\/(join|meremote)\//, "").split("?")[0];
const proto = location.protocol === "https:" ? "wss:" : "ws:";
let clientUid = localStorage.getItem("mr_client_uid");
if (!clientUid) {
  clientUid = (crypto.randomUUID ? crypto.randomUUID() : String(Date.now()) + Math.random().toString(16).slice(2));
  localStorage.setItem("mr_client_uid", clientUid);
}
const statusEl = document.getElementById("status");
const waitBox = document.getElementById("waitBox");
const codeBox = document.getElementById("codeBox");
const codeInput = document.getElementById("code");

function setMsg(text, cls = "") {
  statusEl.className = "msg" + (cls ? " " + cls : "");
  statusEl.textContent = text;
}

const ws = new WebSocket(`${proto}//${location.host}/ws/join?slug=${encodeURIComponent(slug)}&client_uid=${encodeURIComponent(clientUid)}`);
ws.onmessage = (ev) => {
  const m = JSON.parse(ev.data);
  if (m.type === "waiting_approval") {
    waitBox.classList.remove("hidden");
    codeBox.classList.add("hidden");
    setMsg("Đang chờ chủ máy chấp nhận kết nối");
  } else if (m.type === "need_code") {
    waitBox.classList.add("hidden");
    codeBox.classList.remove("hidden");
    setMsg("Nhập mã xác nhận 6 chữ số đang hiển thị trên máy tính");
    setTimeout(() => codeInput.focus(), 60);
  } else if (m.type === "code_invalid") {
    setMsg("Mã xác nhận không đúng hoặc đã đổi, vui lòng nhập lại", "err");
    codeInput.value = "";
    codeInput.focus();
  } else if (m.type === "paired") {
    localStorage.setItem("mr_device", JSON.stringify({
      id: m.device_id,
      secret: m.device_secret,
      reusable_url: m.reusable_url,
    }));
    setMsg("Kết nối thành công", "ok");
    const grantParam = m.join_grant ? `&grant=${encodeURIComponent(m.join_grant)}` : "";
    const target = `/web/controller.html?device_id=${encodeURIComponent(m.device_id)}&device_secret=${encodeURIComponent(m.device_secret)}&remote=${m.conn_type === "remote" ? "1" : "0"}${grantParam}`;
    location.href = target;
  } else if (m.type === "rejected") {
    waitBox.classList.add("hidden");
    codeBox.classList.add("hidden");
    setMsg("Yêu cầu kết nối đã bị từ chối hoặc hết hạn", "err");
  } else if (m.type === "error") {
    waitBox.classList.add("hidden");
    codeBox.classList.add("hidden");
    setMsg("Mã QR không còn hiệu lực hoặc đã được sử dụng", "err");
  }
};
ws.onerror = () => setMsg("Không kết nối được máy chủ", "err");

document.getElementById("btn").onclick = () => {
  const val = codeInput.value.trim();
  if (!/^\d{6}$/.test(val)) {
    setMsg("Vui lòng nhập đủ 6 chữ số", "err");
    return;
  }
  if (ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify({ action: "verify_code", code: val }));
  }
};
codeInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") document.getElementById("btn").click();
});
</script>
</body>
</html>
"#;
