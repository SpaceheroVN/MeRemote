//! Giao thức Native Messaging của Edge/Chrome để bật/tắt máy chủ trực tiếp từ tiện ích.
//!
//! Lưu ý:
//! - Không ghi bất cứ dữ liệu nào ra stdout ngoài khung giao thức
//!   `[u32 little-endian độ dài][JSON UTF-8]`.
//! - Khi khởi chạy tiến trình nền `meremote-host.exe`, bắt buộc dùng Win32
//!   `CreateProcessW` với `bInheritHandles = FALSE` để tiến trình con không kế thừa
//!   ống `stdout` của Native Messaging (tránh Edge/Chrome treo chờ EOF).

use serde_json::{json, Value};
use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::mem::size_of;
use std::net::{TcpStream, ToSocketAddrs};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct STARTUPINFOW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: *mut c_void,
    h_std_output: *mut c_void,
    h_std_error: *mut c_void,
}

#[repr(C)]
#[allow(clippy::upper_case_acronyms)]
struct PROCESS_INFORMATION {
    h_process: *mut c_void,
    h_thread: *mut c_void,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateProcessW(
        lp_application_name: *const u16,
        lp_command_line: *mut u16,
        lp_process_attributes: *mut c_void,
        lp_thread_attributes: *mut c_void,
        b_inherit_handles: i32,
        dw_creation_flags: u32,
        lp_environment: *mut c_void,
        lp_current_directory: *const u16,
        lp_startup_info: *const STARTUPINFOW,
        lp_process_information: *mut PROCESS_INFORMATION,
    ) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLastError() -> u32;
    fn SetEnvironmentVariableW(lp_name: *const u16, lp_value: *const u16) -> i32;
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn path_to_wide_nul(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Khởi chạy máy chủ hoàn toàn tách biệt, không kế thừa bất kỳ handle nào từ trình duyệt.
fn spawn_detached_server(exe: &Path, port: u16) -> Result<(), u32> {
    let port_name = to_wide_nul("MEREMOTE_PORT");
    let port_val = to_wide_nul(&port.to_string());
    let app_name = path_to_wide_nul(exe);
    let mut cmd_line = to_wide_nul(&format!("\"{}\"", exe.display()));
    let work_dir = exe.parent().map(path_to_wide_nul);

    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lp_reserved: null_mut(),
        lp_desktop: null_mut(),
        lp_title: null_mut(),
        dw_x: 0,
        dw_y: 0,
        dw_x_size: 0,
        dw_y_size: 0,
        dw_x_count_chars: 0,
        dw_y_count_chars: 0,
        dw_fill_attribute: 0,
        dw_flags: 0,
        w_show_window: 0,
        cb_reserved2: 0,
        lp_reserved2: null_mut(),
        h_std_input: null_mut(),
        h_std_output: null_mut(),
        h_std_error: null_mut(),
    };
    let mut pi = PROCESS_INFORMATION {
        h_process: null_mut(),
        h_thread: null_mut(),
        dw_process_id: 0,
        dw_thread_id: 0,
    };

    unsafe {
        SetEnvironmentVariableW(port_name.as_ptr(), port_val.as_ptr());
        let ok = CreateProcessW(
            app_name.as_ptr(),
            cmd_line.as_mut_ptr(),
            null_mut(),
            null_mut(),
            0, // bInheritHandles = FALSE: chặn rò pipe stdout/stdin của Native Messaging
            CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP,
            null_mut(),
            work_dir.as_ref().map_or(null(), |v| v.as_ptr()),
            &si,
            &mut pi,
        );
        if ok == 0 {
            return Err(GetLastError());
        }
        if !pi.h_thread.is_null() {
            CloseHandle(pi.h_thread);
        }
        if !pi.h_process.is_null() {
            CloseHandle(pi.h_process);
        }
    }
    Ok(())
}

fn is_running(port: u16) -> bool {
    let addr_str = format!("127.0.0.1:{port}");
    if let Ok(mut addrs) = addr_str.to_socket_addrs() {
        if let Some(addr) = addrs.next() {
            return TcpStream::connect_timeout(&addr, Duration::from_millis(600)).is_ok();
        }
    }
    false
}

fn send_shutdown(port: u16) -> bool {
    let addr = format!("127.0.0.1:{port}");
    let Ok(mut stream) = TcpStream::connect(&addr) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!(
        "POST /api/host/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let _ = stream.flush();
    // Đọc phản hồi HTTP để đảm bảo máy chủ đã nhận đủ yêu cầu trước khi đóng socket.
    let mut resp = [0u8; 512];
    match stream.read(&mut resp) {
        Ok(n) if n > 0 => {
            let head = String::from_utf8_lossy(&resp[..n]);
            head.contains(" 200 ")
        }
        _ => false,
    }
}

fn read_message() -> Option<Value> {
    let mut stdin = io::stdin().lock();
    let mut len_buf = [0u8; 4];
    stdin.read_exact(&mut len_buf).ok()?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u8; len];
    stdin.read_exact(&mut data).ok()?;
    serde_json::from_slice(&data).ok()
}

fn write_message(val: &Value) {
    let bytes = serde_json::to_vec(val).unwrap_or_default();
    let len_bytes = (bytes.len() as u32).to_le_bytes();
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(&len_bytes);
    let _ = stdout.write_all(&bytes);
    let _ = stdout.flush();
}

pub fn run_native_host(port: u16) {
    let Some(msg) = read_message() else { return };
    let action = msg
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("status");
    let resp = match action {
        "start" => {
            if is_running(port) {
                json!({ "ok": true, "status": "already_running", "port": port })
            } else if let Ok(exe) = std::env::current_exe() {
                match spawn_detached_server(&exe, port) {
                    Ok(()) => json!({ "ok": true, "status": "started", "port": port }),
                    Err(code) => json!({ "ok": false, "error": format!("spawn_failed_{code}") }),
                }
            } else {
                json!({ "ok": false, "error": "exe_not_found" })
            }
        }
        "stop" => {
            let stopped = send_shutdown(port);
            if stopped {
                json!({ "ok": true, "status": "stopping" })
            } else {
                json!({ "ok": false, "running": is_running(port), "error": "shutdown_failed" })
            }
        }
        "status" => json!({ "ok": true, "running": is_running(port), "port": port }),
        _ => json!({ "ok": false, "error": "unknown_action" }),
    };
    write_message(&resp);
}
