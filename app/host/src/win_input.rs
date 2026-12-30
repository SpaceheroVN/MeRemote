//! Tương tác hệ thống Windows bằng Win32 FFI: SendInput, bảng nhớ tạm và chụp màn hình JPEG.

use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, ImageEncoder};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{copy_nonoverlapping, null_mut};

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const MOUSEEVENTF_MOVE: u32 = 0x0001;
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
const MOUSEEVENTF_WHEEL: u32 = 0x0800;
const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
const MOUSEEVENTF_VIRTUALDESK: u32 = 0x4000;
const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_UNICODE: u32 = 0x0004;
const WHEEL_DELTA: i32 = 120;
const CF_UNICODETEXT: u32 = 13;
const GMEM_MOVEABLE: u32 = 0x0002;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const SRCCOPY: u32 = 0x00CC0020;
const COLORONCOLOR: i32 = 3;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(clippy::upper_case_acronyms)]
struct KEYBDINPUT {
    w_vk: u16,
    w_scan: u16,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(clippy::upper_case_acronyms)]
struct MOUSEINPUT {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    dw_flags: u32,
    time: u32,
    dw_extra_info: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(clippy::upper_case_acronyms)]
union INPUTUNION {
    ki: KEYBDINPUT,
    mi: MOUSEINPUT,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(clippy::upper_case_acronyms)]
struct INPUT {
    r#type: u32,
    u: INPUTUNION,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[link(name = "user32")]
extern "system" {
    fn SendInput(c_inputs: u32, p_inputs: *const INPUT, cb_size: i32) -> u32;
    fn GetSystemMetrics(n_index: i32) -> i32;
    fn GetDC(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
    fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    fn GetClipboardData(u_format: u32) -> *mut c_void;
    fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateCompatibleBitmap(hdc: *mut c_void, cx: i32, cy: i32) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, h: *mut c_void) -> *mut c_void;
    fn DeleteObject(ho: *mut c_void) -> i32;
    fn BitBlt(
        hdc: *mut c_void,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdc_src: *mut c_void,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> i32;
    fn SetStretchBltMode(hdc: *mut c_void, mode: i32) -> i32;
    fn StretchBlt(
        hdc_dest: *mut c_void,
        x_dest: i32,
        y_dest: i32,
        w_dest: i32,
        h_dest: i32,
        hdc_src: *mut c_void,
        x_src: i32,
        y_src: i32,
        w_src: i32,
        h_src: i32,
        rop: u32,
    ) -> i32;
    fn GetDIBits(
        hdc: *mut c_void,
        hbm: *mut c_void,
        start: u32,
        c_lines: u32,
        lpv_bits: *mut c_void,
        lpbmi: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
    fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(h_mem: *mut c_void) -> i32;
}

fn is_extended(vk: u16) -> bool {
    matches!(
        vk,
        0x21 | 0x22 | 0x23 | 0x24 | 0x25 | 0x26 | 0x27 | 0x28 | 0x2D | 0x2E | 0x5B | 0x5C | 0x5D | 0xA3 | 0xA5
    )
}

pub fn key_to_vk(key: &str) -> u16 {
    if key == " " {
        return 0x20;
    }
    let k = key.trim().to_ascii_lowercase();
    match k.as_str() {
        "back" | "backspace" => 0x08,
        "tab" => 0x09,
        "enter" | "return" => 0x0D,
        "shift" => 0x10,
        "lshift" => 0xA0,
        "rshift" => 0xA1,
        "ctrl" | "control" => 0x11,
        "lctrl" => 0xA2,
        "rctrl" => 0xA3,
        "alt" => 0x12,
        "lalt" => 0xA4,
        "ralt" | "altgraph" => 0xA5,
        "pause" => 0x13,
        "capslock" | "caps" => 0x14,
        "esc" | "escape" => 0x1B,
        "space" | "spacebar" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" | "arrowleft" => 0x25,
        "up" | "arrowup" => 0x26,
        "right" | "arrowright" => 0x27,
        "down" | "arrowdown" => 0x28,
        "select" => 0x29,
        "snapshot" | "printscreen" => 0x2C,
        "insert" => 0x2D,
        "delete" | "del" => 0x2E,
        "win" | "lwin" | "meta" | "os" | "super" => 0x5B,
        "rwin" => 0x5C,
        "contextmenu" => 0x5D,
        "f1" => 0x70, "f2" => 0x71, "f3" => 0x72, "f4" => 0x73,
        "f5" => 0x74, "f6" => 0x75, "f7" => 0x76, "f8" => 0x77,
        "f9" => 0x78, "f10" => 0x79, "f11" => 0x7A, "f12" => 0x7B,
        "numlock" => 0x90,
        "scrolllock" => 0x91,
        ";" | ":" => 0xBA,
        "=" | "+" => 0xBB,
        "," | "<" => 0xBC,
        "-" | "_" => 0xBD,
        "." | ">" => 0xBE,
        "/" | "?" => 0xBF,
        "`" | "~" => 0xC0,
        "[" | "{" => 0xDB,
        "\\" | "|" => 0xDC,
        "]" | "}" => 0xDD,
        "'" | "\"" => 0xDE,
        "!" => 0x31, "@" => 0x32, "#" => 0x33, "$" => 0x34, "%" => 0x35,
        "^" => 0x36, "&" => 0x37, "*" => 0x38, "(" => 0x39, ")" => 0x30,
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_digit() {
                b as u16
            } else if b.is_ascii_lowercase() {
                (b - b'a' + b'A') as u16
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn send_keyboard_raw(vk: u16, mut flags: u32) {
    if vk == 0 {
        return;
    }
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let inp = INPUT {
        r#type: INPUT_KEYBOARD,
        u: INPUTUNION {
            ki: KEYBDINPUT {
                w_vk: vk,
                w_scan: 0,
                dw_flags: flags,
                time: 0,
                dw_extra_info: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &inp, size_of::<INPUT>() as i32);
    }
}

pub fn key_down(vk: u16) {
    send_keyboard_raw(vk, 0);
}

pub fn key_up(vk: u16) {
    send_keyboard_raw(vk, KEYEVENTF_KEYUP);
}

pub fn send_combo(keys: &[String]) {
    let vks: Vec<u16> = keys.iter().map(|k| key_to_vk(k)).filter(|&v| v != 0).collect();
    for &vk in &vks {
        key_down(vk);
    }
    for &vk in vks.iter().rev() {
        key_up(vk);
    }
}

fn send_unicode_unit(unit: u16, up: bool) {
    let flags = KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 };
    let inp = INPUT {
        r#type: INPUT_KEYBOARD,
        u: INPUTUNION {
            ki: KEYBDINPUT {
                w_vk: 0,
                w_scan: unit,
                dw_flags: flags,
                time: 0,
                dw_extra_info: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &inp, size_of::<INPUT>() as i32);
    }
}

pub fn type_text(text: &str) {
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            key_down(0x0D);
            key_up(0x0D);
            continue;
        }
        if ch == '\t' {
            key_down(0x09);
            key_up(0x09);
            continue;
        }
        let mut buf = [0u16; 2];
        for &unit in ch.encode_utf16(&mut buf).iter() {
            send_unicode_unit(unit, false);
            send_unicode_unit(unit, true);
        }
    }
}

fn send_mouse(flags: u32, dx: i32, dy: i32, mouse_data: u32) {
    let inp = INPUT {
        r#type: INPUT_MOUSE,
        u: INPUTUNION {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouse_data,
                dw_flags: flags,
                time: 0,
                dw_extra_info: 0,
            },
        },
    };
    unsafe {
        SendInput(1, &inp, size_of::<INPUT>() as i32);
    }
}

pub fn mouse_move(dx: i32, dy: i32) {
    send_mouse(MOUSEEVENTF_MOVE, dx, dy, 0);
}

pub fn mouse_move_abs(nx: f64, ny: f64) {
    let cx = nx.clamp(0.0, 1.0);
    let cy = ny.clamp(0.0, 1.0);
    let dx = (cx * 65535.0).round() as i32;
    let dy = (cy * 65535.0).round() as i32;
    send_mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, dx, dy, 0);
}

pub fn mouse_click(button: &str) {
    if button == "right" {
        send_mouse(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0);
        send_mouse(MOUSEEVENTF_RIGHTUP, 0, 0, 0);
    } else if button == "middle" {
        send_mouse(MOUSEEVENTF_MIDDLEDOWN, 0, 0, 0);
        send_mouse(MOUSEEVENTF_MIDDLEUP, 0, 0, 0);
    } else {
        send_mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
        send_mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    }
}

pub fn mouse_double_click(button: &str) {
    mouse_click(button);
    mouse_click(button);
}

pub fn mouse_press(button: &str) {
    let flag = match button {
        "right" => MOUSEEVENTF_RIGHTDOWN,
        "middle" => MOUSEEVENTF_MIDDLEDOWN,
        _ => MOUSEEVENTF_LEFTDOWN,
    };
    send_mouse(flag, 0, 0, 0);
}

pub fn mouse_release(button: &str) {
    let flag = match button {
        "right" => MOUSEEVENTF_RIGHTUP,
        "middle" => MOUSEEVENTF_MIDDLEUP,
        _ => MOUSEEVENTF_LEFTUP,
    };
    send_mouse(flag, 0, 0, 0);
}

pub fn mouse_drag(sx: f64, sy: f64, ex: f64, ey: f64, button: &str) {
    mouse_move_abs(sx, sy);
    mouse_press(button);
    mouse_move_abs(ex, ey);
    mouse_release(button);
}

pub fn mouse_scroll(delta: i32) {
    send_mouse(MOUSEEVENTF_WHEEL, 0, 0, (delta * WHEEL_DELTA) as u32);
}

pub fn get_clipboard_text() -> String {
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return String::new();
        }
        let mut result = String::new();
        if IsClipboardFormatAvailable(CF_UNICODETEXT) != 0 {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if !handle.is_null() {
                let ptr = GlobalLock(handle) as *const u16;
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    result = String::from_utf16_lossy(slice);
                    GlobalUnlock(handle);
                }
            }
        }
        CloseClipboard();
        result
    }
}

pub fn set_clipboard_text(text: &str) -> bool {
    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let byte_len = utf16.len() * 2;
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let h_mem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if h_mem.is_null() {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(h_mem) as *mut u16;
        if ptr.is_null() {
            GlobalFree(h_mem);
            CloseClipboard();
            return false;
        }
        copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
        GlobalUnlock(h_mem);
        let ok = !SetClipboardData(CF_UNICODETEXT, h_mem).is_null();
        if !ok {
            GlobalFree(h_mem);
        }
        CloseClipboard();
        ok
    }
}

pub struct ScreenCapturer {
    w: i32,
    h: i32,
    hdc_screen: *mut c_void,
    hdc_mem: *mut c_void,
    hbm: *mut c_void,
    old_obj: *mut c_void,
    bgra: Vec<u8>,
    rgb: Vec<u8>,
    jpeg_buf: Vec<u8>,
    last_sig: u64,
    same_count: u32,
}

// Safety: ScreenCapturer is owned exclusively inside a single spawn_blocking call at a time.
unsafe impl Send for ScreenCapturer {}

impl ScreenCapturer {
    pub fn new() -> Self {
        Self {
            w: 0,
            h: 0,
            hdc_screen: null_mut(),
            hdc_mem: null_mut(),
            hbm: null_mut(),
            old_obj: null_mut(),
            bgra: Vec::new(),
            rgb: Vec::new(),
            jpeg_buf: Vec::with_capacity(96 * 1024),
            last_sig: 0,
            same_count: 0,
        }
    }

    fn release_gdi(&mut self) {
        unsafe {
            if !self.hdc_mem.is_null() && !self.old_obj.is_null() {
                SelectObject(self.hdc_mem, self.old_obj);
                self.old_obj = null_mut();
            }
            if !self.hbm.is_null() {
                DeleteObject(self.hbm);
                self.hbm = null_mut();
            }
            if !self.hdc_mem.is_null() {
                DeleteDC(self.hdc_mem);
                self.hdc_mem = null_mut();
            }
            if !self.hdc_screen.is_null() {
                ReleaseDC(null_mut(), self.hdc_screen);
                self.hdc_screen = null_mut();
            }
        }
        self.w = 0;
        self.h = 0;
    }

    fn ensure_ready(&mut self, w: i32, h: i32) -> bool {
        if self.w == w && self.h == h && !self.hdc_screen.is_null() && !self.hbm.is_null() {
            return true;
        }
        self.release_gdi();
        unsafe {
            let hdc_screen = GetDC(null_mut());
            if hdc_screen.is_null() {
                return false;
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            let hbm = CreateCompatibleBitmap(hdc_screen, w, h);
            if hdc_mem.is_null() || hbm.is_null() {
                if !hbm.is_null() {
                    DeleteObject(hbm);
                }
                if !hdc_mem.is_null() {
                    DeleteDC(hdc_mem);
                }
                ReleaseDC(null_mut(), hdc_screen);
                return false;
            }
            let old = SelectObject(hdc_mem, hbm);
            self.hdc_screen = hdc_screen;
            self.hdc_mem = hdc_mem;
            self.hbm = hbm;
            self.old_obj = old;
            self.w = w;
            self.h = h;
            let px_count = (w as usize) * (h as usize);
            self.bgra.resize(px_count * 4, 0);
            self.rgb.resize(px_count * 3, 0);
            self.last_sig = 0;
        }
        true
    }

    fn fast_signature(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let step = (bytes.len() / 512).max(64);
        let mut i = 0usize;
        while i < bytes.len() {
            h ^= bytes[i] as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
            i += step;
        }
        h
    }

    pub fn capture_jpeg(&mut self, quality: u8, scale_pct: u32) -> Option<Vec<u8>> {
        let (src_w, src_h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        if src_w <= 0 || src_h <= 0 {
            return None;
        }
        let scale = scale_pct.clamp(25, 150);
        let (dst_w, dst_h) = if scale != 100 {
            (
                ((src_w as u32) * scale / 100).max(320) as i32,
                ((src_h as u32) * scale / 100).max(180) as i32,
            )
        } else {
            (src_w, src_h)
        };
        if !self.ensure_ready(dst_w, dst_h) {
            return None;
        }

        // Thu nhỏ trực tiếp bằng GDI StretchBlt (nhanh hơn nhiều lần so với resize trên CPU)
        let lines = unsafe {
            if dst_w == src_w && dst_h == src_h {
                BitBlt(self.hdc_mem, 0, 0, src_w, src_h, self.hdc_screen, 0, 0, SRCCOPY);
            } else {
                SetStretchBltMode(self.hdc_mem, COLORONCOLOR);
                StretchBlt(
                    self.hdc_mem,
                    0,
                    0,
                    dst_w,
                    dst_h,
                    self.hdc_screen,
                    0,
                    0,
                    src_w,
                    src_h,
                    SRCCOPY,
                );
            }
            let mut bmi: BitmapInfo = zeroed();
            bmi.bmi_header.bi_size = size_of::<BitmapInfoHeader>() as u32;
            bmi.bmi_header.bi_width = dst_w;
            bmi.bmi_header.bi_height = -dst_h;
            bmi.bmi_header.bi_planes = 1;
            bmi.bmi_header.bi_bit_count = 32;
            bmi.bmi_header.bi_compression = BI_RGB;
            GetDIBits(
                self.hdc_mem,
                self.hbm,
                0,
                dst_h as u32,
                self.bgra.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return None;
        }

        // Bỏ qua mã hóa JPEG lặp lại nếu màn hình đứng yên (gửi lại tối đa mỗi 12 nhịp)
        let sig = Self::fast_signature(&self.bgra);
        if sig == self.last_sig && self.same_count < 12 {
            self.same_count += 1;
            return None;
        }
        self.last_sig = sig;
        self.same_count = 0;

        // Chuyển đổi BGRA -> RGB trực tiếp trên bộ đệm tái sử dụng
        for (px, dst) in self
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .zip(self.rgb.as_chunks_mut::<3>().0.iter_mut())
        {
            dst[0] = px[2];
            dst[1] = px[1];
            dst[2] = px[0];
        }

        self.jpeg_buf.clear();
        let enc = JpegEncoder::new_with_quality(&mut self.jpeg_buf, quality.clamp(10, 95));
        enc.write_image(&self.rgb, dst_w as u32, dst_h as u32, ColorType::Rgb8.into())
            .ok()?;
        Some(self.jpeg_buf.clone())
    }
}

impl Drop for ScreenCapturer {
    fn drop(&mut self) {
        self.release_gdi();
    }
}

// ============================================================================
// Thông báo Windows & hộp thoại chọn thư mục
// ============================================================================

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Gửi thông báo Windows (non-blocking) khi một thiết bị đăng nhập trực tiếp.
pub fn show_windows_notification(title: &str, body: &str) {
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};

        let script = r#"
$t = $env:MR_NOTIFY_TITLE
$b = $env:MR_NOTIFY_BODY
try {
  [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
  [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
  $xml = New-Object Windows.Data.Xml.Dom.XmlDocument
  $safeT = [Security.SecurityElement]::Escape($t)
  $safeB = [Security.SecurityElement]::Escape($b)
  $xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$safeT</text><text>$safeB</text></binding></visual></toast>")
  $toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
  $appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
  [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
} catch {
  Add-Type -AssemblyName System.Windows.Forms
  Add-Type -AssemblyName System.Drawing
  $n = New-Object System.Windows.Forms.NotifyIcon
  $n.Icon = [System.Drawing.SystemIcons]::Information
  $n.BalloonTipTitle = $t
  $n.BalloonTipText = $b
  $n.Visible = $true
  $n.ShowBalloonTip(5000)
  Start-Sleep -Seconds 5
  $n.Dispose()
}
"#;
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
            .env("MR_NOTIFY_TITLE", &title)
            .env("MR_NOTIFY_BODY", &body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    });
}

/// Mở hộp thoại chọn thư mục gốc của Windows (hiển thị trên cùng cửa sổ trình duyệt).
pub fn pick_folder_dialog(initial_dir: &str, description: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$owner.StartPosition = 'CenterScreen'
$owner.Size = New-Object System.Drawing.Size(1, 1)
$owner.ShowInTaskbar = $false
$owner.Opacity = 0
$owner.Show()
$owner.Activate() | Out-Null

$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = $env:MR_BROWSE_DESC
$dlg.ShowNewFolderButton = $true
if ($env:MR_BROWSE_INIT -and (Test-Path -LiteralPath $env:MR_BROWSE_INIT)) {
  $dlg.SelectedPath = $env:MR_BROWSE_INIT
}
$res = $dlg.ShowDialog($owner)
$owner.Close()
$owner.Dispose()
if ($res -eq [System.Windows.Forms.DialogResult]::OK -and $dlg.SelectedPath) {
  [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
  Write-Output $dlg.SelectedPath
}
"#;

    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-STA",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("MR_BROWSE_INIT", initial_dir)
        .env("MR_BROWSE_DESC", description)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;

    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}
