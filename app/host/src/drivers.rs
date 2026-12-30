//! Kiểm tra driver tay cầm ảo trên Windows và chẩn đoán mạng LAN / LAN ảo / cổng mở.

use crate::state::detect_lan_ip;
use serde::Serialize;
use std::ffi::OsStr;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_INCLUDE_PREFIX, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_MANAGER_CONNECT,
    SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
};

#[derive(Debug, Clone, Serialize)]
pub struct DriverInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
    pub status: &'static str,
    pub installed: bool,
    pub running: bool,
    pub url: &'static str,
    pub note_key: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct DriverReport {
    pub gamepad_driver_ready: bool,
    pub active_driver: Option<&'static str>,
    pub has_custom_driver: bool,
    pub drivers: Vec<DriverInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VirtualLanAdapter {
    pub name: String,
    pub ip: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkStatus {
    pub lan_ip: String,
    pub virtual_lans: Vec<VirtualLanAdapter>,
    pub ip_public: String,
    pub port: u16,
    pub port_configured: bool,
    pub port_reachable: Option<bool>,
    pub warning: Option<&'static str>,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// Kiểm tra dịch vụ/driver kernel qua SCM và Registry. Trả về `(installed, running)`.
fn check_service(service_name: &str) -> (bool, bool) {
    let mut installed = false;
    let mut running = false;

    let wide_name = to_wide_null(service_name);

    // 1. Thử truy vấn qua Service Control Manager
    unsafe {
        if let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) {
            if let Ok(svc) = OpenServiceW(scm, PCWSTR(wide_name.as_ptr()), SERVICE_QUERY_STATUS) {
                installed = true;
                let mut ssp = SERVICE_STATUS_PROCESS::default();
                let mut needed = 0u32;
                let buf = std::slice::from_raw_parts_mut(
                    (&mut ssp as *mut SERVICE_STATUS_PROCESS).cast::<u8>(),
                    std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
                );
                if QueryServiceStatusEx(svc, SC_STATUS_PROCESS_INFO, Some(buf), &mut needed).is_ok()
                    && ssp.dwCurrentState == SERVICE_RUNNING
                {
                    running = true;
                }
                let _ = CloseServiceHandle(svc);
            }
            let _ = CloseServiceHandle(scm);
        }
    }

    // 2. Fallback kiểm tra Registry Services (tránh thiếu quyền SCM với tài khoản thường)
    if !installed {
        let reg_path = format!(r"SYSTEM\CurrentControlSet\Services\{service_name}");
        let wide_path = to_wide_null(&reg_path);
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(wide_path.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            ) == ERROR_SUCCESS
            {
                installed = true;
                let _ = RegCloseKey(hkey);
            }
        }
    }

    (installed, running)
}

fn check_any_service(names: &[&str]) -> (bool, bool) {
    let mut any_installed = false;
    for name in names {
        let (inst, run) = check_service(name);
        if inst {
            any_installed = true;
        }
        if run {
            return (true, true);
        }
    }
    (any_installed, false)
}

struct DriverSpec {
    id: &'static str,
    name: &'static str,
    kind: &'static str,
    services: &'static [&'static str],
    url: &'static str,
    note_key: &'static str,
    is_custom: bool,
}

/// Quét danh sách driver tay cầm ảo được hỗ trợ.
pub fn scan_drivers() -> DriverReport {
    const SPECS: &[DriverSpec] = &[
        DriverSpec {
            id: "meremotebus",
            name: "MeRemote Virtual Bus",
            kind: "custom",
            services: &["MeRemoteBus"],
            url: "https://github.com/SpaceheroVN/MeRemote",
            note_key: "driver.meremotebus.note",
            is_custom: true,
        },
        DriverSpec {
            id: "vigembus",
            name: "ViGEmBus",
            kind: "legacy",
            services: &["ViGEmBus"],
            url: "https://github.com/nefarius/ViGEmBus/releases",
            note_key: "driver.vigembus.note",
            is_custom: false,
        },
        DriverSpec {
            id: "viiper",
            name: "VIIPER (usbip-win)",
            kind: "modern",
            services: &["usbip2_ude", "usbip_vhci"],
            url: "https://github.com/vadimgrn/usbip-win2/releases",
            note_key: "driver.viiper.note",
            is_custom: false,
        },
        DriverSpec {
            id: "vjoy",
            name: "vJoy",
            kind: "legacy",
            services: &["vjoy"],
            url: "https://sourceforge.net/projects/vjoystick/",
            note_key: "driver.vjoy.note",
            is_custom: false,
        },
    ];

    let mut drivers = Vec::with_capacity(SPECS.len());
    let mut active_driver: Option<&'static str> = None;
    let mut has_custom_driver = false;

    for spec in SPECS {
        let (installed, running) = check_any_service(spec.services);
        let status = if running {
            "running"
        } else if installed {
            "installed"
        } else if spec.is_custom {
            "planned"
        } else {
            "missing"
        };

        if installed {
            if spec.is_custom {
                has_custom_driver = true;
            }
            if active_driver.is_none() || (running && active_driver.is_some()) {
                active_driver = Some(spec.id);
            }
        }

        drivers.push(DriverInfo {
            id: spec.id,
            name: spec.name,
            kind: spec.kind,
            status,
            installed,
            running,
            url: spec.url,
            note_key: spec.note_key,
        });
    }

    let gamepad_driver_ready = active_driver.is_some();

    DriverReport {
        gamepad_driver_ready,
        active_driver,
        has_custom_driver,
        drivers,
    }
}

unsafe fn pwstr_to_string(ptr: windows::core::PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr.0, len);
    String::from_utf16_lossy(slice)
}

fn classify_virtual_lan(name: &str, desc: &str, ip: &str) -> Option<&'static str> {
    let joined = format!("{name} {desc}").to_ascii_lowercase();
    if joined.contains("radmin") || ip.starts_with("26.") {
        return Some("Radmin VPN");
    }
    if joined.contains("tailscale") {
        return Some("Tailscale");
    }
    if joined.contains("zerotier") {
        return Some("ZeroTier");
    }
    if joined.contains("hamachi") || ip.starts_with("25.") {
        return Some("Hamachi");
    }
    if joined.contains("wireguard") || joined.contains("wintun") {
        return Some("WireGuard");
    }
    if joined.contains("tap-windows") || joined.contains("openvpn") {
        return Some("OpenVPN / TAP");
    }
    if let Ok(IpAddr::V4(v4)) = ip.parse::<IpAddr>() {
        let o = v4.octets();
        // RFC 6598 CGNAT range used by Tailscale / mesh VPNs
        if o[0] == 100 && (64..=127).contains(&o[1]) {
            return Some("Tailscale / Mesh VPN");
        }
    }
    None
}

/// Dò tìm các card mạng LAN ảo (Radmin VPN, Tailscale, ZeroTier, Hamachi, WireGuard...).
pub fn detect_virtual_lans() -> Vec<VirtualLanAdapter> {
    let mut out = Vec::new();
    let mut buf_len: u32 = 16 * 1024;
    let mut buf = vec![0u8; buf_len as usize];

    let mut ret = unsafe {
        GetAdaptersAddresses(
            AF_INET.0 as u32,
            GAA_FLAG_INCLUDE_PREFIX,
            None,
            Some(buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
            &mut buf_len,
        )
    };
    if ret == ERROR_BUFFER_OVERFLOW.0 {
        buf.resize(buf_len as usize, 0);
        ret = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                GAA_FLAG_INCLUDE_PREFIX,
                None,
                Some(buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                &mut buf_len,
            )
        };
    }
    if ret != ERROR_SUCCESS.0 {
        return out;
    }

    unsafe {
        let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while !cur.is_null() {
            let adapter = &*cur;
            let friendly = pwstr_to_string(adapter.FriendlyName);
            let desc = pwstr_to_string(adapter.Description);
            let mut uni = adapter.FirstUnicastAddress;
            while !uni.is_null() {
                let u = &*uni;
                let sa = u.Address.lpSockaddr;
                if !sa.is_null() && (*sa).sa_family == AF_INET {
                    let sin = &*sa.cast::<SOCKADDR_IN>();
                    let bytes = sin.sin_addr.S_un.S_addr.to_ne_bytes();
                    let ip = format!("{}.{}.{}.{}", bytes[0], bytes[1], bytes[2], bytes[3]);
                    if !ip.starts_with("127.") && !ip.starts_with("169.254.") {
                        if let Some(kind) = classify_virtual_lan(&friendly, &desc, &ip) {
                            out.push(VirtualLanAdapter {
                                name: if friendly.is_empty() {
                                    desc.clone()
                                } else {
                                    friendly.clone()
                                },
                                ip,
                                kind,
                            });
                        }
                    }
                }
                uni = u.Next;
            }
            cur = adapter.Next;
        }
    }

    out
}

fn check_tcp_reachable(host: &str, port: u16) -> bool {
    let target = format!("{host}:{port}");
    let Ok(addrs) = target.to_socket_addrs() else {
        return false;
    };
    let timeout = Duration::from_millis(1200);
    for addr in addrs {
        if matches!(addr, SocketAddr::V4(_) | SocketAddr::V6(_))
            && TcpStream::connect_timeout(&addr, timeout).is_ok()
        {
            return true;
        }
    }
    false
}

/// Kiểm tra kết nối ngoài LAN & cổng mở (chỉ để cảnh báo, không khóa thao tác).
pub fn check_network_status(port: u16, ip_public: &str) -> NetworkStatus {
    let lan_ip = detect_lan_ip();
    let virtual_lans = detect_virtual_lans();
    let clean_public = ip_public.trim().to_string();
    let port_configured = !clean_public.is_empty();

    let (port_reachable, warning) = if !port_configured {
        (None, Some("no_public_ip"))
    } else {
        let ok = check_tcp_reachable(&clean_public, port);
        if ok {
            (Some(true), None)
        } else {
            (Some(false), Some("port_closed"))
        }
    };

    NetworkStatus {
        lan_ip,
        virtual_lans,
        ip_public: clean_public,
        port,
        port_configured,
        port_reachable,
        warning,
    }
}
