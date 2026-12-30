"""Smoke test MeRemote (Rust host 0.0.1 + extension + web controller + native messaging).

Chạy: py tests/smoke_test.py
"""
from __future__ import annotations

import base64
import json
import os
import socket
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = os.path.join(ROOT, "app", "meremote-host.exe")

passed = []
failed = []


def check(name, cond, detail=""):
    if cond:
        passed.append(name)
        print(f"PASS: {name}")
    else:
        failed.append((name, detail or ""))
        print(f"FAIL: {name} {detail or ''}")


def read_text(rel_path):
    with open(os.path.join(ROOT, rel_path), encoding="utf-8") as f:
        return f.read()


def has_only_crlf(rel_path):
    with open(os.path.join(ROOT, rel_path), "rb") as f:
        raw = f.read()
    bare_lf = sum(1 for i, b in enumerate(raw) if b == 10 and (i == 0 or raw[i - 1] != 13))
    return b"\r\n" in raw and bare_lf == 0


# ============================================================================
# PHẦN A: Cấu trúc thư mục, phiên bản, đồng bộ tài nguyên & script .bat
# ============================================================================
check("app/host (Rust) ton tai va khong con host-rs", os.path.isfile(os.path.join(ROOT, "app", "host", "Cargo.toml")) and not os.path.exists(os.path.join(ROOT, "app", "host-rs")))
check("app/meremote-host.exe ton tai", os.path.exists(EXE))
check("co .gitignore o goc", os.path.exists(os.path.join(ROOT, ".gitignore")))
check("thu muc app/assets co icon.png", os.path.isfile(os.path.join(ROOT, "app", "assets", "icon.png")))
check("thu muc tests/ ton tai", os.path.isdir(os.path.join(ROOT, "tests")))
check("thu muc extension/popup ton tai", os.path.isfile(os.path.join(ROOT, "extension", "popup", "popup.html")))
check("thu muc extension/dashboard ton tai", os.path.isfile(os.path.join(ROOT, "extension", "dashboard", "dashboard.html")))
check("app/web/js/layouts.js ton tai", os.path.isfile(os.path.join(ROOT, "app", "web", "js", "layouts.js")))

# Đảm bảo hai bản i18n.js giống hệt nhau
i18n_web = read_text("app/web/js/i18n.js")
i18n_ext = read_text("extension/shared/i18n.js")
check("i18n.js dong bo giua web va extension", i18n_web == i18n_ext)

# Đảm bảo toàn bộ file .bat dùng chuẩn CRLF (tránh lỗi cmd.exe với UTF-8)
for bat in ("app/INSTALL_ONE_CLICK.bat", "app/START_APP.bat", "app/UNINSTALL_ONE_CLICK.bat"):
    check(f"{bat} dung chuan CRLF", has_only_crlf(bat))

check("vi.json theme.auto == Tu dong", json.loads(read_text("app/locales/vi.json")).get("theme.auto") == "Tự động")
check("vi.json ctrl.clipboard == Gui len may tinh", json.loads(read_text("app/locales/vi.json")).get("ctrl.clipboard") == "Gửi lên máy tính")
check("vi.json btn.send_paste == Dan len may tinh", json.loads(read_text("app/locales/vi.json")).get("btn.send_paste") == "Dán lên máy tính")
check("vi.json btn.browse == Chon", json.loads(read_text("app/locales/vi.json")).get("btn.browse") == "Chọn")
check("README khong con dau em-dash", "\u2014" not in read_text("README.md"))

man = json.loads(read_text("extension/manifest.json"))
check("manifest phien ban 0.0.1", man.get("version") == "0.0.1")
check("manifest tro dung popup/popup.html", man.get("action", {}).get("default_popup") == "popup/popup.html")
check("manifest tro dung dashboard/dashboard.html", man.get("options_page") == "dashboard/dashboard.html")

cargo_toml = read_text("app/host/Cargo.toml")
check("Cargo.toml phien ban 0.0.1", 'version = "0.0.1"' in cargo_toml)

vi = json.loads(read_text("app/locales/vi.json"))
en = json.loads(read_text("app/locales/en.json"))
check("vi.json khong con ngoac xen ke", "(" not in json.dumps(vi, ensure_ascii=False) and ")" not in json.dumps(vi, ensure_ascii=False))
check("en.json khong con ngoac xen ke", "(" not in json.dumps(en, ensure_ascii=False) and ")" not in json.dumps(en, ensure_ascii=False))
check("vi.json mode.both dung ten", vi.get("setting.mode.both") == "Tay cầm / Điều khiển PC")
check("vi.json pair.local == Local", vi.get("pair.local") == "Local")
check("vi.json pair.remote == Remote", vi.get("pair.remote") == "Remote")

dash_html = read_text("extension/dashboard/dashboard.html")
check("dashboard khong con icon dau hoi", 'class="help"' not in dash_html)
check("dashboard khong con Slot dien thoai", "pairSlot" not in dash_html)
check("dashboard hien MeRemote 0.0.1", "MeRemote 0.0.1" in dash_html)
check("dashboard co btnBrowseDir va confirmModal", "btnBrowseDir" in dash_html and "confirmModal" in dash_html)
check("dashboard khong con cfgDirect o cai dat", "cfgDirect" not in dash_html)

ctrl_html = read_text("app/web/controller.html")
check("controller dung /icon.png", "/icon.png" in ctrl_html and "../icon.png" not in ctrl_html)
check("controller nap css/controller.css & js/layouts.js", "css/controller.css" in ctrl_html and "js/layouts.js" in ctrl_html)
check("controller co summary-chevron va custom dropdown", "summary-chevron" in ctrl_html and "dn-native-select" in ctrl_html)

layouts_js = read_text("app/web/js/layouts.js")
check("layouts.js co MR_KB_61_ROWS", "MR_KB_61_ROWS" in layouts_js)

# ============================================================================
# PHẦN B: Kiểm thử Native Messaging & INSTALL_ONE_CLICK.bat
# ============================================================================
def test_native_stdio():
    port = 8798
    env = os.environ.copy()
    env["MEREMOTE_PORT"] = str(port)
    msg = json.dumps({"action": "status"}).encode("utf-8")
    payload = struct.pack("<I", len(msg)) + msg
    p = subprocess.Popen(
        [EXE, "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"],
        cwd=os.path.join(ROOT, "app"),
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    out, _ = p.communicate(input=payload, timeout=5)
    if len(out) < 4:
        return False, f"stdout qua ngan: {len(out)} byte"
    n = struct.unpack("<I", out[:4])[0]
    body = json.loads(out[4 : 4 + n].decode("utf-8"))
    return body.get("ok") is True and body.get("port") == port, str(body)


ok_nm, detail_nm = test_native_stdio()
check("Native Messaging nhan chrome-extension:// va tra JSON hop le", ok_nm, detail_nm)

# Kiểm tra INSTALL_ONE_CLICK.bat từ chối ID sai mà không lỗi cú pháp cmd.exe
nm_env = os.environ.copy()
nm_env["MR_NO_PAUSE"] = "1"
bad_run = subprocess.run(
    ["cmd.exe", "/c", os.path.join(ROOT, "app", "INSTALL_ONE_CLICK.bat"), "invalid-id"],
    env=nm_env,
    capture_output=True,
    text=True,
    encoding="utf-8",
    errors="replace",
    timeout=10,
)
check(
    "INSTALL_ONE_CLICK.bat chay sach khong loi cu phap voi ID sai",
    bad_run.returncode != 0 and "is not recognized" not in (bad_run.stdout + bad_run.stderr),
    (bad_run.stdout + bad_run.stderr).strip(),
)

# ============================================================================
# PHẦN C: Kiểm thử end-to-end với Rust host (port 8797, config sạch)
# ============================================================================
PORT = 8797
cfg_file = os.path.join(ROOT, "app", "config.json")
cfg_backup = open(cfg_file, "rb").read() if os.path.exists(cfg_file) else None
if os.path.exists(cfg_file):
    os.remove(cfg_file)

env = os.environ.copy()
env["MEREMOTE_PORT"] = str(PORT)
proc = subprocess.Popen(
    [EXE],
    cwd=ROOT,
    env=env,
    stdout=subprocess.DEVNULL,
    stderr=subprocess.DEVNULL,
)


def http(path, method="GET", data=None, timeout=10):
    url = f"http://127.0.0.1:{PORT}{path}"
    raw = data
    hdrs = {}
    if data is not None and not isinstance(data, (bytes, bytearray)):
        raw = json.dumps(data).encode()
        hdrs["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=raw, method=method, headers=hdrs)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.read(), r.status
    except urllib.error.HTTPError as e:
        return e.read(), e.code


class WSClient:
    def __init__(self, sock, initial=b""):
        self.sock = sock
        self.buf = bytearray(initial)

    def read_exact(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(max(4096, n - len(self.buf)))
            if not chunk:
                break
            self.buf.extend(chunk)
        out = bytes(self.buf[:n])
        del self.buf[:n]
        return out

    def send_json(self, obj):
        payload = json.dumps(obj).encode()
        n = len(payload)
        mask = os.urandom(4)
        hdr = bytearray([0x81, 0x80 | n]) if n < 126 else bytearray([0x81, 0x80 | 126]) + struct.pack(">H", n)
        self.sock.send(bytes(hdr) + mask + bytes(payload[i] ^ mask[i % 4] for i in range(n)))

    def recv_frame(self):
        b1, b2 = self.read_exact(2)
        op = b1 & 0x0F
        n = b2 & 0x7F
        if n == 126:
            n = struct.unpack(">H", self.read_exact(2))[0]
        elif n == 127:
            n = struct.unpack(">Q", self.read_exact(8))[0]
        return op, self.read_exact(n)

    def close(self):
        self.sock.close()


def ws_connect(path, timeout=5):
    s = socket.create_connection(("127.0.0.1", PORT), timeout=timeout)
    key = base64.b64encode(os.urandom(16)).decode()
    req = (
        f"GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\n"
        f"Upgrade: websocket\r\nConnection: Upgrade\r\n"
        f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    s.send(req.encode())
    resp = b""
    while b"\r\n\r\n" not in resp:
        resp += s.recv(4096)
    head, leftover = resp.split(b"\r\n\r\n", 1)
    if b" 101 " not in head.split(b"\r\n")[0]:
        raise RuntimeError("WS handshake failed")
    s.settimeout(timeout)
    return WSClient(s, leftover)


def ws_send_json(ws, obj):
    ws.send_json(obj)


def ws_recv_frame(ws):
    return ws.recv_frame()


try:
    for _ in range(40):
        try:
            if http("/api/ip")[1] == 200:
                break
        except Exception:
            time.sleep(0.1)

    check("GET /api/ip 200", http("/api/ip")[1] == 200)
    b, s = http("/icon.png")
    check("GET /icon.png 200", s == 200 and b[:4] == b"\x89PNG")
    b, s = http("/web/controller.html")
    check("GET /web/controller.html 200", s == 200 and b"MeRemote" in b)
    check("GET /web/css/controller.css 200", http("/web/css/controller.css")[1] == 200)
    check("GET /web/js/layouts.js 200", http("/web/js/layouts.js")[1] == 200)
    check("GET /web/js/app.js 200", http("/web/js/app.js")[1] == 200)

    # Kiểm tra mặc định
    cfg = json.loads(http("/api/config")[0])
    check("mac dinh mode = both", cfg["mode"] == "both")
    check("mac dinh permission = view_only", cfg["permission"] == "view_only")
    check("mac dinh fps = 60", cfg["fps"] == 60)
    check("mac dinh jpeg_quality = 90", cfg["jpeg_quality"] == 90)
    check("mac dinh stream_scale = 100", cfg["stream_scale"] == 100)
    check("mac dinh direct_connect = False", cfg["direct_connect"] is False)
    eff_dir = cfg.get("effective_download_dir", "")
    check("mac dinh download_dir nam trong Documents/MeRemote", "Documents" in eff_dir and eff_dir.endswith("MeRemote"), eff_dir)

    # Local 2 phút, Remote 5 phút - TOTP bắt đầu đếm đủ 30s khi vừa tạo mã
    lp = json.loads(http("/api/pair?mode=local", "POST")[0])
    check("Local TTL <= 120s", lp["expires_in"] <= 120 and len(lp["code_6"]) == 6)
    check("Local TOTP bat dau tu 30s", 29 <= lp["code_expires_in"] <= 30, str(lp["code_expires_in"]))
    rp = json.loads(http("/api/pair?mode=remote", "POST")[0])
    check("Remote TTL 240..300s", 240 <= rp["expires_in"] <= 300 and len(rp["code_6"]) == 6)
    check("Remote TOTP bat dau tu 30s", 29 <= rp["code_expires_in"] <= 30, str(rp["code_expires_in"]))
    check("QR local PNG ok", http("/api/qr/" + lp["slug"])[1] == 200)
    check("QR remote PNG ok", http("/api/qr/" + rp["slug"])[1] == 200)
    check("QR /api/qr/url PNG ok", http("/api/qr/url?url=http://127.0.0.1:8797/join/x")[1] == 200)

    # Local chỉ cần chủ máy phê duyệt (không cần nhập mã 6 số)
    ws = ws_connect(f"/ws/join?slug={lp['slug']}&client_uid=dev-1")
    wmsg = json.loads(ws_recv_frame(ws)[1].decode())
    check("mac dinh waiting_approval truoc khi ket noi", wmsg.get("type") == "waiting_approval")
    http(f"/api/pending/{wmsg['request_id']}/approve", "POST")
    p1 = json.loads(ws_recv_frame(ws)[1].decode())
    ws.close()
    check("Local duyet xong vao thang paired (khong can 6 so)", p1.get("type") == "paired" and p1.get("number") == 1 and p1.get("player") == "P1" and bool(p1.get("join_grant")))
    check("QR da dung tra 404", http("/api/qr/" + lp["slug"])[1] == 404)

    # /ws/device kèm join_grant 1 lần -> vào thẳng paired KHÔNG hỏi duyệt lần 2!
    dws_grant = ws_connect(f"/ws/device?device_id={p1['device_id']}&device_secret={p1['device_secret']}&grant={p1['join_grant']}")
    dg_paired = json.loads(ws_recv_frame(dws_grant)[1].decode())
    dws_grant.close()
    check("ws/device co join_grant khong bi hoi duyet lan 2", dg_paired.get("type") == "paired")

    # /ws/device KHÔNG có grant và direct_connect=False -> BẮT BUỘC phải chờ phê duyệt
    dws_off = ws_connect(f"/ws/device?device_id={p1['device_id']}&device_secret={p1['device_secret']}")
    dw_msg = json.loads(ws_recv_frame(dws_off)[1].decode())
    check("ws/device khi tat direct_connect phai waiting_approval", dw_msg.get("type") == "waiting_approval")
    http(f"/api/pending/{dw_msg['request_id']}/approve", "POST")
    dw_paired = json.loads(ws_recv_frame(dws_off)[1].decode())
    dws_off.close()
    check("ws/device duyet xong moi paired", dw_paired.get("type") == "paired")

    # Đổi controller_mode riêng cho phiên #1
    cm_resp = json.loads(http(f"/api/sessions/{p1['session_id']}/controller_mode?mode=gamepad", "POST")[0])
    check("doi controller_mode rieng cho phien #1", cm_resp.get("controller_mode") == "gamepad")

    # Stream JPEG vẫn hoạt động ngay cả khi host mode = console_only
    http("/api/config", "POST", {"mode": "console_only"})
    sws = ws_connect(f"/ws/screen?session_id={p1['session_id']}&fps=15&quality=60&scale=50")
    op, frame = ws_recv_frame(sws)
    sws.close()
    http("/api/config", "POST", {"mode": "both"})
    check("ws/screen tra anh JPEG ca o che do console_only", op == 2 and frame[:3] == b"\xff\xd8\xff")

    # Bật trực tiếp kết nối RIÊNG cho phiên #1 (dev-1):
    # - thiết bị đã từng ghép nối -> bỏ qua cả duyệt lẫn mã 6 số + tạo thông báo extension
    # - thiết bị lạ (dev-new) -> vẫn phải chờ duyệt
    n_before = json.loads(http("/api/notifications?after=0")[0]).get("latest_id", 0)
    dc_resp = json.loads(http(f"/api/sessions/{p1['session_id']}/direct_connect?enabled=true", "POST")[0])
    check("bat direct_connect rieng cho phien #1", dc_resp.get("direct_connect") is True)

    ws2 = ws_connect(f"/ws/join?slug={rp['slug']}&client_uid=dev-1")
    p2 = json.loads(ws_recv_frame(ws2)[1].decode())
    ws2.close()
    sessions = json.loads(http("/api/sessions")[0])["sessions"]
    check("dev-1 direct_connect bo qua duyet & 6 so", p2.get("type") == "paired" and p2.get("number") == 1)
    check("cung thiet bi giu 1 phien #1", len(sessions) == 1)
    n_after = json.loads(http(f"/api/notifications?after={n_before}")[0]).get("notifications", [])
    check("direct_connect tao thong bao cho extension", len(n_after) >= 1 and n_after[-1].get("kind") == "direct_login")

    rp2 = json.loads(http("/api/pair?mode=remote", "POST")[0])
    ws_new = ws_connect(f"/ws/join?slug={rp2['slug']}&client_uid=dev-new")
    wnew = json.loads(ws_recv_frame(ws_new)[1].decode())
    check("Remote thiet bi moi van bi waiting_approval", wnew.get("type") == "waiting_approval")
    http(f"/api/pending/{wnew['request_id']}/approve", "POST")
    need_c = json.loads(ws_recv_frame(ws_new)[1].decode())
    ws_new.close()
    check("Remote duyet xong van yeu cau need_code", need_c.get("type") == "need_code")

    # Kiểm tra lọc dấu nháy kép & nháy đơn trong download_dir
    q_cfg = json.loads(http("/api/config", "POST", {"download_dir": '"\'' + eff_dir + '\'"'})[0])
    check("download_dir loc sach dau nhay don/kep", q_cfg.get("download_dir") == eff_dir, str(q_cfg.get("download_dir")))
    http("/api/config", "POST", {"download_dir": ""})

    # Xóa phiên
    check("DELETE session 200", http(f"/api/sessions/{p1['session_id']}", "DELETE")[1] == 200)
    check("danh sach phien rong", len(json.loads(http("/api/sessions")[0])["sessions"]) == 0)

    # Upload / download tệp nhỏ & tệp > 2 MB (kiểm tra DefaultBodyLimit)
    b, s = http("/api/files/upload?filename=mr_check.txt", "POST", b"rust-001")
    check("upload tep 200", s == 200)
    fn = json.loads(b)["name"]
    b, s = http(f"/api/files/download/{fn}")
    check("download tep 200", s == 200 and b == b"rust-001")

    big_data = b"M" * (2 * 1024 * 1024 + 256 * 1024)
    b_big, s_big = http("/api/files/upload?filename=mr_big.bin", "POST", big_data)
    check("upload tep > 2MB (2.25MB) 200", s_big == 200)
    fn_big = json.loads(b_big)["name"] if s_big == 200 else None

    for name in (fn, fn_big):
        if name and eff_dir:
            try:
                os.remove(os.path.join(eff_dir, name))
            except Exception:
                pass
finally:
    proc.terminate()
    try:
        proc.wait(timeout=5)
    except Exception:
        proc.kill()
    if cfg_backup is not None:
        with open(cfg_file, "wb") as f:
            f.write(cfg_backup)
    elif os.path.exists(cfg_file):
        os.remove(cfg_file)

print()
print(f"Ket qua: {len(passed)} da dat / {len(failed)} that bai")
for name, detail in failed:
    print(f"  - {name}: {detail}")
sys.exit(1 if failed else 0)
