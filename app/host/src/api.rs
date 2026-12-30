//! Các HTTP REST API và trang HTML phục vụ bảng điều khiển, tiện ích và thiết bị khách.

use crate::{
    check_origin, drivers, dxgi_capture, files, pages, release_all_for,
    state::{detect_lan_ip, AppStore, PairingTicket, LOCAL_PAIR_TTL, REMOTE_PAIR_TTL},
    win_input, SharedState,
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Json,
};
use image::{codecs::png::PngEncoder, ColorType, ImageEncoder};
use qrcode::{Color as QrColor, QrCode};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{net::SocketAddr, time::Duration};

const ICON_BYTES: &[u8] = include_bytes!("../../assets/icon.png");

// ============================================================================
// Tiện ích nội bộ
// ============================================================================

fn client_ip(headers: &HeaderMap, addr: SocketAddr) -> String {
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        if let Some(first) = xff.split(',').next() {
            let trimmed = first.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    addr.ip().to_string()
}

fn build_pair_url(store: &AppStore, mode: &str, slug: &str, port: u16) -> (String, String) {
    let lan_ip = detect_lan_ip();
    let host = if mode == "remote" && !store.config.ip_public.trim().is_empty() {
        store.config.ip_public.trim().to_string()
    } else {
        lan_ip.clone()
    };
    (format!("http://{host}:{port}/join/{slug}"), lan_ip)
}

fn render_qr_png(content: &str) -> Option<Vec<u8>> {
    let code = QrCode::new(content.as_bytes()).ok()?;
    let modules = code.width();
    let quiet = 4usize;
    let total = modules + quiet * 2;
    let scale = (320usize / total).max(6);
    let dim = total * scale;
    let mut pixels = vec![255u8; dim * dim];

    for y in 0..modules {
        for x in 0..modules {
            if code[(x, y)] == QrColor::Dark {
                let px0 = (x + quiet) * scale;
                let py0 = (y + quiet) * scale;
                for dy in 0..scale {
                    let row = (py0 + dy) * dim;
                    for dx in 0..scale {
                        pixels[row + px0 + dx] = 0;
                    }
                }
            }
        }
    }

    let mut buf = Vec::new();
    let enc = PngEncoder::new(&mut buf);
    enc.write_image(&pixels, dim as u32, dim as u32, ColorType::L8.into())
        .ok()?;
    Some(buf)
}

fn config_json(store: &AppStore) -> Value {
    let effective_dir = files::download_dir(&store.config.download_dir)
        .to_string_lossy()
        .to_string();
    let drv = drivers::scan_drivers();
    json!({
        "mode": store.config.mode,
        "direct_connect": store.config.direct_connect,
        "fps": store.config.fps,
        "jpeg_quality": store.config.jpeg_quality,
        "stream_scale": store.config.stream_scale,
        "ip_public": store.config.ip_public,
        "permission": store.config.permission,
        "language": store.config.language,
        "theme": store.config.theme,
        "download_dir": store.config.download_dir,
        "effective_download_dir": effective_dir,
        "audio_enabled": store.config.audio_enabled,
        "gamepad_driver_ready": drv.gamepad_driver_ready,
        "active_driver": drv.active_driver,
        "allows_gamepad": store.config.allows_gamepad(),
        "allows_remote_input": store.config.allows_remote_input(),
    })
}

pub async fn api_get_drivers(headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let report = tokio::task::spawn_blocking(drivers::scan_drivers)
        .await
        .unwrap_or_else(|_| drivers::DriverReport {
            gamepad_driver_ready: false,
            active_driver: None,
            has_custom_driver: false,
            drivers: Vec::new(),
        });
    Json(report).into_response()
}

pub async fn api_get_network_status(State(st): State<SharedState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let ip_public = st.store.lock().await.config.ip_public.clone();
    let port = st.port;
    let status = tokio::task::spawn_blocking(move || drivers::check_network_status(port, &ip_public))
        .await
        .unwrap_or_else(|_| drivers::NetworkStatus {
            lan_ip: detect_lan_ip(),
            virtual_lans: Vec::new(),
            ip_public: String::new(),
            port,
            port_configured: false,
            port_reachable: None,
            warning: Some("no_public_ip"),
        });
    Json(status).into_response()
}

pub async fn api_get_stream_info() -> Json<Value> {
    let backend = tokio::task::spawn_blocking(dxgi_capture::HybridCapturer::probe_backend)
        .await
        .unwrap_or("gdi_bitblt");
    Json(json!({
        "capture_backend": backend,
        "codec": "mjpeg",
        "h264_webrtc_ready": false,
        "audio_supported": true,
    }))
}

// ============================================================================
// Hệ thống, tài nguyên & ngôn ngữ
// ============================================================================

pub async fn root_page(State(st): State<SharedState>) -> Html<String> {
    Html(pages::root_html(&detect_lan_ip(), st.port))
}

pub async fn get_icon() -> Response {
    ([(header::CONTENT_TYPE, "image/png")], ICON_BYTES).into_response()
}

#[derive(Deserialize)]
pub struct NotifQuery {
    after: Option<u64>,
}

pub async fn api_get_notifications(
    State(st): State<SharedState>,
    headers: HeaderMap,
    Query(q): Query<NotifQuery>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let store = st.store.lock().await;
    let (items, latest) = store.notifications_after(q.after.unwrap_or(0));
    Json(json!({ "notifications": items, "latest_id": latest })).into_response()
}

pub async fn get_ip(State(st): State<SharedState>) -> Json<Value> {
    let mode = st.store.lock().await.config.mode.clone();
    Json(json!({ "ip": detect_lan_ip(), "port": st.port, "mode": mode }))
}

#[derive(Deserialize)]
pub struct LangQuery {
    lang: Option<String>,
}

pub async fn get_i18n(State(st): State<SharedState>, Query(q): Query<LangQuery>) -> Json<Value> {
    let lang = if q.lang.as_deref() == Some("vi") {
        "vi"
    } else {
        "en"
    };
    let strings = if lang == "vi" {
        st.vi.clone()
    } else {
        st.en.clone()
    };
    Json(json!({ "lang": lang, "strings": *strings }))
}

pub async fn shutdown_host(
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "local_only" })),
        )
            .into_response();
    }
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::process::exit(0);
    });
    Json(json!({ "ok": true })).into_response()
}

// ============================================================================
// Cấu hình máy chủ
// ============================================================================

pub async fn get_config(State(st): State<SharedState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let store = st.store.lock().await;
    Json(config_json(&store)).into_response()
}

pub async fn set_config(
    State(st): State<SharedState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;

    if let Some(m) = payload.get("mode").and_then(|v| v.as_str()) {
        if !matches!(m, "console_only" | "remote_only" | "both") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "detail": "invalid_mode" })),
            )
                .into_response();
        }
        store.config.mode = m.to_string();
    }
    if let Some(p) = payload.get("permission").and_then(|v| v.as_str()) {
        if !matches!(p, "full_control" | "view_only") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "detail": "invalid_permission" })),
            )
                .into_response();
        }
        store.config.permission = p.to_string();
    }
    if let Some(l) = payload.get("language").and_then(|v| v.as_str()) {
        if !matches!(l, "auto" | "vi" | "en") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "detail": "invalid_language" })),
            )
                .into_response();
        }
        store.config.language = l.to_string();
    }
    if let Some(t) = payload.get("theme").and_then(|v| v.as_str()) {
        if !matches!(t, "auto" | "dark" | "light") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "detail": "invalid_theme" })),
            )
                .into_response();
        }
        store.config.theme = t.to_string();
    }
    if let Some(d) = payload.get("direct_connect").and_then(|v| v.as_bool()) {
        store.config.direct_connect = d;
    }
    if let Some(f) = payload.get("fps").and_then(|v| v.as_u64()) {
        store.config.fps = (f as u32).clamp(1, 60);
    }
    if let Some(q) = payload.get("jpeg_quality").and_then(|v| v.as_u64()) {
        store.config.jpeg_quality = (q as u8).clamp(10, 95);
    }
    if let Some(s) = payload.get("stream_scale").and_then(|v| v.as_u64()) {
        store.config.stream_scale = (s as u32).clamp(25, 150);
    }
    if let Some(ip) = payload.get("ip_public").and_then(|v| v.as_str()) {
        store.config.ip_public = ip.trim().to_string();
    }
    if let Some(dir) = payload.get("download_dir").and_then(|v| v.as_str()) {
        store.config.download_dir = files::sanitize_dir_path(dir);
    }
    if let Some(a) = payload.get("audio_enabled").and_then(|v| v.as_bool()) {
        store.config.audio_enabled = a;
    }

    let path = store.config_path.clone();
    store.config.save(&path);
    Json(config_json(&store)).into_response()
}

// ============================================================================
// Ghép nối & mã QR
// ============================================================================

#[derive(Deserialize)]
pub struct UrlQuery {
    url: String,
}

pub async fn get_qr_url(Query(q): Query<UrlQuery>) -> Response {
    if !(q.url.starts_with("http://") || q.url.starts_with("https://")) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "detail": "invalid_url" })),
        )
            .into_response();
    }
    match render_qr_png(&q.url) {
        Some(bytes) => ([(header::CONTENT_TYPE, "image/png")], bytes).into_response(),
        None => (StatusCode::INTERNAL_SERVER_ERROR, "qr_failed").into_response(),
    }
}

pub async fn get_qr(State(st): State<SharedState>, AxumPath(slug): AxumPath<String>) -> Response {
    let url = {
        let store = st.store.lock().await;
        let Some(ticket) = store.pairings.get(&slug) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "detail": "invalid_token" })),
            )
                .into_response();
        };
        if ticket.used || ticket.is_expired() {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "detail": "invalid_token" })),
            )
                .into_response();
        }
        build_pair_url(&store, &ticket.mode, &ticket.slug, st.port).0
    };

    match render_qr_png(&url) {
        Some(bytes) => ([(header::CONTENT_TYPE, "image/png")], bytes).into_response(),
        None => (StatusCode::INTERNAL_SERVER_ERROR, "qr_failed").into_response(),
    }
}

#[derive(Deserialize, Default)]
pub struct PairQuery {
    mode: Option<String>,
}

async fn create_pair_inner(
    st: SharedState,
    headers: HeaderMap,
    addr: SocketAddr,
    mode: &str,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let ip = client_ip(&headers, addr);
    let mut store = st.store.lock().await;
    let (ok, _) = store.limiter.check(&ip);
    if !ok {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "detail": "rate_limited" })),
        )
            .into_response();
    }

    let safe_mode = if mode == "remote" { "remote" } else { "local" };
    if safe_mode == "local" && store.config.mode == "remote_only" {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "gamepad_blocked" })),
        )
            .into_response();
    }
    if safe_mode == "remote" && store.config.mode == "console_only" {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "remote_blocked" })),
        )
            .into_response();
    }

    store.prune_pairings();
    let ttl = if safe_mode == "remote" {
        REMOTE_PAIR_TTL
    } else {
        LOCAL_PAIR_TTL
    };
    let ticket = PairingTicket::new(safe_mode, ttl);
    let slug = ticket.slug.clone();
    let (code_6, code_expires_in) = ticket.current_code();
    let expires_in = ticket.remaining_seconds();
    store.pairings.insert(slug.clone(), ticket);

    let (url, lan_ip) = build_pair_url(&store, safe_mode, &slug, st.port);
    Json(json!({
        "slug": slug,
        "token": slug,
        "mode": safe_mode,
        "url": url,
        "code_6": code_6,
        "code_expires_in": code_expires_in,
        "expires_in": expires_in,
        "ip": lan_ip,
        "port": st.port,
    }))
    .into_response()
}

pub async fn create_pair(
    State(st): State<SharedState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Query(q): Query<PairQuery>,
) -> Response {
    let mode = q.mode.as_deref().unwrap_or("local");
    create_pair_inner(st, headers, addr, mode).await
}

pub async fn create_remote_pair(
    State(st): State<SharedState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    create_pair_inner(st, headers, addr, "remote").await
}

pub async fn get_pair_status(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let store = st.store.lock().await;
    let Some(ticket) = store.pairings.get(&slug) else {
        return Json(json!({
            "exists": false,
            "used": false,
            "expired": true,
            "expires_in": 0
        }))
        .into_response();
    };
    let expired = ticket.is_expired();
    let (code_6, code_expires_in) = if ticket.used || expired {
        (String::new(), 0)
    } else {
        ticket.current_code()
    };
    Json(json!({
        "exists": true,
        "mode": ticket.mode,
        "used": ticket.used,
        "expired": expired,
        "expires_in": ticket.remaining_seconds(),
        "code_6": code_6,
        "code_expires_in": code_expires_in,
    }))
    .into_response()
}

// ============================================================================
// Bảng nhớ tạm & truyền tệp
// ============================================================================

pub async fn api_get_clipboard(headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    Json(json!({ "text": win_input::get_clipboard_text() })).into_response()
}

pub async fn api_set_clipboard(
    State(st): State<SharedState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let text = payload.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let paste = payload
        .get("paste")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !win_input::set_clipboard_text(text) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "detail": "clipboard_failed" })),
        )
            .into_response();
    }
    let allow_remote = st.store.lock().await.config.allows_remote_input();
    if paste && allow_remote {
        win_input::send_combo(&["ctrl".to_string(), "v".to_string()]);
    }
    Json(json!({ "ok": true, "pasted": paste })).into_response()
}

pub async fn api_list_files(State(st): State<SharedState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let dir = st.store.lock().await.config.download_dir.clone();
    Json(json!({ "files": files::list_shared_files(&dir), "dir": files::download_dir(&dir).to_string_lossy() })).into_response()
}

pub async fn api_browse_folder(
    State(st): State<SharedState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "detail": "local_only" })),
        )
            .into_response();
    }
    let (init_dir, desc) = {
        let store = st.store.lock().await;
        let dir = files::download_dir(&store.config.download_dir)
            .to_string_lossy()
            .to_string();
        let desc = if store.config.language == "en" {
            "Select folder to store transferred files".to_string()
        } else {
            "Chọn thư mục lưu tệp truyền qua lại".to_string()
        };
        (dir, desc)
    };
    let selected = tokio::task::spawn_blocking(move || win_input::pick_folder_dialog(&init_dir, &desc))
        .await
        .ok()
        .flatten();
    match selected {
        Some(path) => Json(json!({ "ok": true, "path": files::sanitize_dir_path(&path) })).into_response(),
        None => Json(json!({ "ok": false, "cancelled": true })).into_response(),
    }
}

#[derive(Deserialize)]
pub struct FilenameQuery {
    filename: String,
}

pub async fn api_upload_file(
    State(st): State<SharedState>,
    headers: HeaderMap,
    Query(q): Query<FilenameQuery>,
    body: Bytes,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    if body.len() > files::MAX_UPLOAD_BYTES {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "detail": "file_too_large" })),
        )
            .into_response();
    }
    let dir = st.store.lock().await.config.download_dir.clone();
    let dest = files::unique_dest_path(&dir, &q.filename);
    if tokio::fs::write(&dest, &body).await.is_err() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "detail": "write_failed" })),
        )
            .into_response();
    }
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    Json(json!({ "ok": true, "name": name, "size": body.len() })).into_response()
}

pub async fn api_download_file(
    State(st): State<SharedState>,
    AxumPath(filename): AxumPath<String>,
) -> Response {
    let dir = st.store.lock().await.config.download_dir.clone();
    let Some(target) = files::resolve_shared_file(&dir, &filename) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "file_not_found" })),
        )
            .into_response();
    };
    let Ok(bytes) = tokio::fs::read(&target).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "read_failed").into_response();
    };
    let name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let disp = format!("attachment; filename=\"{name}\"");
    (
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, disp),
        ],
        bytes,
    )
        .into_response()
}

// ============================================================================
// Hàng chờ duyệt & quản lý phiên kết nối
// ============================================================================

pub async fn list_pending(State(st): State<SharedState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;
    Json(json!({ "pending": store.list_pending() })).into_response()
}

pub async fn approve_pending(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(req_id): AxumPath<String>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;
    if !store.resolve_pending(&req_id, "approve") {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "action": "approve" })).into_response()
}

pub async fn reject_pending(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(req_id): AxumPath<String>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;
    if !store.resolve_pending(&req_id, "reject") {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response();
    }
    Json(json!({ "ok": true, "action": "reject" })).into_response()
}

pub async fn list_sessions(State(st): State<SharedState>, headers: HeaderMap) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let store = st.store.lock().await;
    let online: Vec<String> = store.control_tx.keys().cloned().collect();
    Json(json!({ "sessions": store.list_sessions(), "online": online })).into_response()
}

pub async fn disconnect_session(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;
    if let Some(s) = store.sessions.get_mut(&sid) {
        s.status = "disconnected".to_string();
    }
    let removed_tx = store.control_tx.remove(&sid);
    release_all_for(&mut store, &sid);
    if let Some(tx) = removed_tx {
        let _ = tx.send(json!({ "type": "force_close" }).to_string());
        Json(json!({ "ok": true })).into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response()
    }
}

pub async fn delete_session(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;
    if let Some(tx) = store.control_tx.remove(&sid) {
        let _ = tx.send(json!({ "type": "force_close" }).to_string());
    }
    release_all_for(&mut store, &sid);
    if store.delete_session(&sid).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response();
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
pub struct PermQuery {
    permission: String,
}

pub async fn set_session_permission(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
    Query(q): Query<PermQuery>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    if !matches!(q.permission.as_str(), "full_control" | "view_only") {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "detail": "invalid_permission" })),
        )
            .into_response();
    }
    let mut store = st.store.lock().await;
    let Some(s) = store.sessions.get_mut(&sid) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response();
    };
    s.permission = q.permission.clone();
    if q.permission == "view_only" {
        release_all_for(&mut store, &sid);
    }
    if let Some(tx) = store.control_tx.get(&sid) {
        let _ = tx.send(
            json!({
                "type": "permission_changed",
                "permission": q.permission
            })
            .to_string(),
        );
    }
    Json(json!({ "ok": true, "permission": q.permission })).into_response()
}

#[derive(Deserialize)]
pub struct DirectConnectQuery {
    enabled: bool,
}

pub async fn set_session_direct_connect(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
    Query(q): Query<DirectConnectQuery>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    let mut store = st.store.lock().await;
    let Some(s) = store.sessions.get_mut(&sid) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response();
    };
    s.direct_connect = q.enabled;
    Json(json!({ "ok": true, "direct_connect": q.enabled })).into_response()
}

#[derive(Deserialize)]
pub struct CtrlModeQuery {
    mode: String,
}

pub async fn set_session_controller_mode(
    State(st): State<SharedState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
    Query(q): Query<CtrlModeQuery>,
) -> Response {
    if let Err(r) = check_origin(&headers) {
        return r;
    }
    if !matches!(q.mode.as_str(), "remote" | "gamepad") {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "detail": "invalid_mode" })),
        )
            .into_response();
    }
    let mut store = st.store.lock().await;
    let Some(s) = store.sessions.get_mut(&sid) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "session_not_found" })),
        )
            .into_response();
    };
    s.controller_mode = q.mode.clone();
    if let Some(tx) = store.control_tx.get(&sid) {
        let _ = tx.send(json!({ "type": "mode_changed", "controller_mode": q.mode }).to_string());
    }
    Json(json!({ "ok": true, "controller_mode": q.mode })).into_response()
}

// ============================================================================
// Trang ghép nối & liên kết thiết bị tái sử dụng
// ============================================================================

pub async fn join_page(
    State(st): State<SharedState>,
    AxumPath(slug): AxumPath<String>,
) -> Response {
    let store = st.store.lock().await;
    let Some(ticket) = store.pairings.get(&slug) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "invalid_token" })),
        )
            .into_response();
    };
    if ticket.used || ticket.is_expired() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "detail": "invalid_token" })),
        )
            .into_response();
    }
    Html(pages::JOIN_PAGE_HTML).into_response()
}

pub async fn reusable_device_link(
    State(st): State<SharedState>,
    AxumPath(device_slug): AxumPath<String>,
) -> Response {
    let store = st.store.lock().await;
    let Some(sid) = store.slug_to_session.get(&device_slug) else {
        return (StatusCode::NOT_FOUND, Html(pages::INVALID_DEVICE_HTML)).into_response();
    };
    let Some(sess) = store.sessions.get(sid) else {
        return (StatusCode::NOT_FOUND, Html(pages::INVALID_DEVICE_HTML)).into_response();
    };
    let target = format!(
        "/web/controller.html?device_id={}&device_secret={}&remote={}",
        sess.id,
        sess.secret,
        if sess.conn_type == "remote" { "1" } else { "0" }
    );
    Redirect::to(&target).into_response()
}
