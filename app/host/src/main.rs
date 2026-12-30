//! MeRemote Host viết bằng Rust - máy chủ điều khiển từ xa và tay cầm ảo độc lập.
//!
//! Cấu trúc module:
//! - `api`:         Toàn bộ endpoint HTTP REST và trang HTML công khai.
//! - `ws`:          Kênh WebSocket (`join`, `device`, `screen`) và điều phối input.
//! - `state`:       Cấu hình, TOTP 30s, ghép nối, hàng chờ duyệt, phiên và rate limiter.
//! - `files`:       Quản lý tải lên / tải xuống tệp an toàn trong `~/Downloads/MeRemote`.
//! - `pages`:       Mã HTML nội tuyến cho trang trạng thái, ghép nối và báo lỗi liên kết.
//! - `native_host`: Giao thức Native Messaging để bật/tắt máy chủ trực tiếp từ tiện ích.
//! - `win_input`:   Win32 FFI (SendInput, clipboard Unicode, chụp màn hình JPEG).

mod api;
mod audio;
mod drivers;
mod dxgi_capture;
mod files;
mod native_host;
mod pages;
mod state;
mod win_input;
mod ws;

use axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::{json, Value};
use state::{detect_lan_ip, origin_allowed, AppStore};
use std::{net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::sync::Mutex;
use tower_http::{cors::CorsLayer, services::ServeDir};

// ============================================================================
// Tài nguyên nhúng & trạng thái dùng chung
// ============================================================================

const VI_JSON: &str = include_str!("../../locales/vi.json");
const EN_JSON: &str = include_str!("../../locales/en.json");

#[derive(Clone)]
pub struct SharedState {
    pub store: Arc<Mutex<AppStore>>,
    pub port: u16,
    pub vi: Arc<Value>,
    pub en: Arc<Value>,
}

// ============================================================================
// Tiện ích dùng chung cho HTTP & WebSocket
// ============================================================================

fn host_port() -> u16 {
    std::env::var("MEREMOTE_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(8765)
}

fn locate_web_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    let mut candidates = vec![PathBuf::from("app/web"), PathBuf::from("../web")];
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("web"));
        if let Some(p1) = dir.parent() {
            candidates.push(p1.join("web"));
            if let Some(p2) = p1.parent() {
                candidates.push(p2.join("web"));
            }
        }
    }

    for candidate in candidates {
        if candidate.join("controller.html").is_file() {
            return candidate;
        }
    }
    PathBuf::from("app/web")
}

fn locate_config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("config.json");
        }
    }
    PathBuf::from("config.json")
}

/// Kiểm tra Origin header hợp lệ (chỉ cho phép localhost / extension / origin rỗng).
pub fn check_origin(headers: &HeaderMap) -> Result<(), Response> {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if origin_allowed(origin) {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "origin_forbidden" })),
        )
            .into_response())
    }
}

/// Nhả toàn bộ phím đang được giữ bởi một phiên kết nối.
pub fn release_all_for(store: &mut AppStore, sid: &str) {
    if let Some(keys) = store.pressed_keys.remove(sid) {
        for vk in keys {
            if vk != 0 {
                win_input::key_up(vk);
            }
        }
    }
}

/// Phát hiện tiến trình đang được Edge/Chrome khởi chạy dưới chế độ Native Messaging.
/// Hỗ trợ cả cờ `--native-host` lẫn tham số origin `chrome-extension://` / `extension://`.
fn is_native_host_invocation() -> bool {
    std::env::args().skip(1).any(|arg| {
        arg == "--native-host"
            || arg.starts_with("chrome-extension://")
            || arg.starts_with("extension://")
    })
}

// ============================================================================
// Điểm khởi chạy
// ============================================================================

fn build_router(state: SharedState, web_dir: PathBuf) -> Router {
    let upload_route = post(api::api_upload_file)
        .layer(DefaultBodyLimit::max(files::MAX_UPLOAD_BYTES));

    Router::new()
        // Hệ thống & tài nguyên tĩnh
        .route("/", get(api::root_page))
        .route("/icon.png", get(api::get_icon))
        .route("/api/ip", get(api::get_ip))
        .route("/api/i18n", get(api::get_i18n))
        .route("/api/notifications", get(api::api_get_notifications))
        .route("/api/drivers", get(api::api_get_drivers))
        .route("/api/network/status", get(api::api_get_network_status))
        .route("/api/stream/info", get(api::api_get_stream_info))
        .route("/api/host/shutdown", post(api::shutdown_host))
        // Cấu hình máy chủ
        .route("/api/config", get(api::get_config).post(api::set_config))
        // Ghép nối & QR
        .route("/api/qr/url", get(api::get_qr_url))
        .route("/api/qr/:slug", get(api::get_qr))
        .route("/api/pair", post(api::create_pair))
        .route("/api/remote/pair", post(api::create_remote_pair))
        .route("/api/pair/:slug/status", get(api::get_pair_status))
        // Bảng nhớ tạm & truyền tệp
        .route(
            "/api/clipboard",
            get(api::api_get_clipboard).post(api::api_set_clipboard),
        )
        .route("/api/files", get(api::api_list_files))
        .route("/api/files/browse", post(api::api_browse_folder))
        .route("/api/files/upload", upload_route)
        .route("/api/files/download/:filename", get(api::api_download_file))
        // Hàng chờ duyệt & quản lý phiên
        .route("/api/pending", get(api::list_pending))
        .route("/api/pending/:req_id/approve", post(api::approve_pending))
        .route("/api/pending/:req_id/reject", post(api::reject_pending))
        .route("/api/sessions", get(api::list_sessions))
        .route("/api/sessions/:sid", delete(api::delete_session))
        .route("/api/sessions/:sid/delete", post(api::delete_session))
        .route("/api/sessions/:sid/revoke", post(api::delete_session))
        .route(
            "/api/sessions/:sid/disconnect",
            post(api::disconnect_session),
        )
        .route(
            "/api/sessions/:sid/permission",
            post(api::set_session_permission),
        )
        .route(
            "/api/sessions/:sid/direct_connect",
            post(api::set_session_direct_connect),
        )
        .route(
            "/api/sessions/:sid/controller_mode",
            post(api::set_session_controller_mode),
        )
        // Trang ghép nối & liên kết thiết bị tái sử dụng
        .route("/join/:slug", get(api::join_page))
        .route("/meremote/:slug", get(api::join_page))
        .route("/d/:device_slug", get(api::reusable_device_link))
        // Kênh WebSocket
        .route("/ws/join", get(ws::ws_join_upgrade))
        .route("/ws/device", get(ws::ws_device_upgrade))
        .route("/ws/screen", get(ws::ws_screen_upgrade))
        .route("/ws/audio", get(ws::ws_audio_upgrade))
        // Giao diện điều khiển web
        .nest_service("/web", ServeDir::new(web_dir))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

#[tokio::main]
async fn main() {
    let port = host_port();
    if is_native_host_invocation() {
        native_host::run_native_host(port);
        return;
    }

    let vi: Value = serde_json::from_str(VI_JSON).expect("vi.json hợp lệ");
    let en: Value = serde_json::from_str(EN_JSON).expect("en.json hợp lệ");
    let store = Arc::new(Mutex::new(AppStore::new(locate_config_path())));
    let state = SharedState {
        store,
        port,
        vi: Arc::new(vi),
        en: Arc::new(en),
    };

    let app = build_router(state, locate_web_dir());
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!(
        "MeRemote Host (Rust) running at http://{}:{}/",
        detect_lan_ip(),
        port
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Không thể mở cổng máy chủ");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("Lỗi máy chủ");
}
