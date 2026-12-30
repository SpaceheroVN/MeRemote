//! Các kênh WebSocket: xác thực ghép nối (`/ws/join`), điều khiển (`/ws/device`) và luồng màn hình (`/ws/screen`).

use crate::{
    release_all_for,
    state::{const_eq, now_secs, PendingEntry},
    win_input, SharedState,
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query, State,
    },
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, Notify};

// ============================================================================
// 1. Ghép nối thiết bị mới (`/ws/join`)
// ============================================================================

#[derive(Deserialize)]
pub struct JoinWsQuery {
    slug: String,
    client_uid: Option<String>,
}

pub async fn ws_join_upgrade(
    ws: WebSocketUpgrade,
    State(st): State<SharedState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Query(q): Query<JoinWsQuery>,
) -> Response {
    let ip = addr.ip().to_string();
    let uid = q.client_uid.unwrap_or_default();
    ws.on_upgrade(move |socket| handle_ws_join(socket, st, ip, q.slug, uid))
}

fn notify_direct_login(lang: &str, number: u32, device_code: &str, conn_type: &str) {
    let is_en = lang == "en";
    let mode_label = if conn_type == "remote" { "Remote" } else { "Local" };
    let title = "MeRemote".to_string();
    let body = if is_en {
        format!("Device #{number} ({device_code}) connected directly via {mode_label}.")
    } else {
        format!("Thiết bị #{number} ({device_code}) vừa kết nối trực tiếp qua {mode_label}.")
    };
    win_input::show_windows_notification(&title, &body);
}

async fn handle_ws_join(
    mut socket: WebSocket,
    st: SharedState,
    ip: String,
    slug: String,
    client_uid: String,
) {
    let (direct, mode, lang, err_msg) = {
        let mut store = st.store.lock().await;
        let (ok, retry) = store.limiter.check(&ip);
        if !ok {
            (
                false,
                String::new(),
                String::new(),
                Some(json!({ "type": "error", "message": "rate_limited", "retry_after": retry })),
            )
        } else if let Some(ticket) = store.pairings.get(&slug) {
            if ticket.used || ticket.is_expired() {
                (
                    false,
                    String::new(),
                    String::new(),
                    Some(json!({ "type": "error", "message": "invalid_token" })),
                )
            } else {
                // Chỉ bỏ qua duyệt & mã 6 số nếu thiết bị đã từng ghép nối và chủ máy bật riêng cho phiên đó.
                let can_direct = store.session_allows_direct_connect(&client_uid);
                (
                    can_direct,
                    ticket.mode.clone(),
                    store.config.language.clone(),
                    None,
                )
            }
        } else {
            (
                false,
                String::new(),
                String::new(),
                Some(json!({ "type": "error", "message": "invalid_token" })),
            )
        }
    };

    if let Some(err) = err_msg {
        let _ = socket.send(Message::Text(err.to_string())).await;
        let _ = socket.close().await;
        return;
    }

    if direct {
        let sess = {
            let mut store = st.store.lock().await;
            let conn_type = if let Some(t) = store.pairings.get_mut(&slug) {
                t.used = true;
                t.mode.clone()
            } else {
                mode.clone()
            };
            store.limiter.reset(&ip);
            store.create_or_reuse_session(&conn_type, &client_uid)
        };
        notify_direct_login(&lang, sess.number, &sess.device_code, &sess.conn_type);
        let payload = json!({
            "type": "paired",
            "device_id": sess.id,
            "device_secret": sess.secret,
            "session_id": sess.id,
            "number": sess.number,
            "device_code": sess.device_code,
            "conn_type": sess.conn_type,
            "permission": sess.permission,
            "reusable_url": format!("/d/{}", sess.device_slug),
        });
        let _ = socket.send(Message::Text(payload.to_string())).await;
        return;
    }

    // Thiết bị mới hoặc phiên đang tắt "Trực tiếp kết nối" -> bắt buộc chủ máy duyệt rồi nhập mã 6 số.
    if !wait_for_approval(&mut socket, &st, &slug, &mode, &client_uid, &ip).await {
        return;
    }

    let _ = socket
        .send(Message::Text(
            json!({ "type": "need_code", "mode": mode }).to_string(),
        ))
        .await;

    verify_join_code(&mut socket, &st, &slug, &client_uid, &ip).await;
}

async fn wait_for_approval(
    socket: &mut WebSocket,
    st: &SharedState,
    slug: &str,
    mode: &str,
    client_uid: &str,
    ip: &str,
) -> bool {
    let req_id = uuid::Uuid::new_v4().to_string();
    let label = if !client_uid.is_empty() {
        client_uid.chars().take(8).collect::<String>().to_uppercase()
    } else {
        ip.to_string()
    };

    {
        let mut store = st.store.lock().await;
        let now = now_secs();
        store.pending.insert(
            req_id.clone(),
            PendingEntry {
                session_id: req_id.clone(),
                slug: slug.to_string(),
                mode: mode.to_string(),
                device_label: label,
                created_at: now,
                expires_at: now + 60.0,
                action: None,
            },
        );
    }

    let _ = socket
        .send(Message::Text(
            json!({ "type": "waiting_approval", "request_id": req_id }).to_string(),
        ))
        .await;

    for _ in 0..600 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let status = {
            let mut store = st.store.lock().await;
            if store
                .pairings
                .get(slug)
                .map(|t| t.used || t.is_expired())
                .unwrap_or(true)
            {
                "invalid"
            } else if let Some(p) = store.pending.get_mut(&req_id) {
                if now_secs() > p.expires_at && p.action.is_none() {
                    p.action = Some("expired".to_string());
                }
                match p.action.as_deref() {
                    Some("approve") => "approve",
                    Some("reject") => "reject",
                    Some("expired") => "expired",
                    _ => "wait",
                }
            } else {
                "expired"
            }
        };

        match status {
            "approve" => return true,
            "invalid" => {
                let _ = socket
                    .send(Message::Text(
                        json!({ "type": "error", "message": "invalid_token" }).to_string(),
                    ))
                    .await;
                let _ = socket.close().await;
                return false;
            }
            "reject" | "expired" => {
                let _ = socket
                    .send(Message::Text(
                        json!({ "type": "rejected", "reason": status }).to_string(),
                    ))
                    .await;
                let _ = socket.close().await;
                return false;
            }
            _ => {}
        }
    }

    let _ = socket
        .send(Message::Text(
            json!({ "type": "rejected", "reason": "expired" }).to_string(),
        ))
        .await;
    let _ = socket.close().await;
    false
}

async fn verify_join_code(
    socket: &mut WebSocket,
    st: &SharedState,
    slug: &str,
    client_uid: &str,
    ip: &str,
) {
    while let Some(Ok(msg)) = socket.next().await {
        let Message::Text(txt) = msg else { continue };
        let Ok(data) = serde_json::from_str::<Value>(&txt) else {
            continue;
        };
        if data.get("action").and_then(|v| v.as_str()) != Some("verify_code") {
            continue;
        }
        let code_val = data
            .get("code")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();

        let outcome = {
            let mut store = st.store.lock().await;
            let (ok, retry) = store.limiter.check(ip);
            if !ok {
                Err(json!({ "type": "error", "message": "rate_limited", "retry_after": retry }))
            } else {
                let valid = match store.pairings.get(slug) {
                    Some(t) if !t.used && !t.is_expired() => Some(t.verify(code_val)),
                    _ => None,
                };
                match valid {
                    None => Err(json!({ "type": "error", "message": "invalid_token" })),
                    Some(false) => {
                        store.limiter.record_failure(ip);
                        Ok(None)
                    }
                    Some(true) => {
                        store.limiter.reset(ip);
                        let conn_type = if let Some(t) = store.pairings.get_mut(slug) {
                            t.used = true;
                            t.mode.clone()
                        } else {
                            "local".to_string()
                        };
                        Ok(Some(store.create_or_reuse_session(&conn_type, client_uid)))
                    }
                }
            }
        };

        match outcome {
            Err(err) => {
                let _ = socket.send(Message::Text(err.to_string())).await;
                let _ = socket.close().await;
                return;
            }
            Ok(None) => {
                let _ = socket
                    .send(Message::Text(json!({ "type": "code_invalid" }).to_string()))
                    .await;
            }
            Ok(Some(sess)) => {
                let payload = json!({
                    "type": "paired",
                    "device_id": sess.id,
                    "device_secret": sess.secret,
                    "session_id": sess.id,
                    "number": sess.number,
                    "device_code": sess.device_code,
                    "conn_type": sess.conn_type,
                    "permission": sess.permission,
                    "reusable_url": format!("/d/{}", sess.device_slug),
                });
                let _ = socket.send(Message::Text(payload.to_string())).await;
                return;
            }
        }
    }
}

// ============================================================================
// 2. Kênh điều khiển thiết bị đã ghép nối (`/ws/device`)
// ============================================================================

#[derive(Deserialize)]
pub struct DeviceWsQuery {
    device_id: String,
    device_secret: String,
}

pub async fn ws_device_upgrade(
    ws: WebSocketUpgrade,
    State(st): State<SharedState>,
    Query(q): Query<DeviceWsQuery>,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws_device(socket, st, q.device_id, q.device_secret))
}

async fn handle_ws_device(
    mut socket: WebSocket,
    st: SharedState,
    device_id: String,
    device_secret: String,
) {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let (paired_msg, notify_info) = {
        let mut store = st.store.lock().await;
        let lang = store.config.language.clone();
        let Some(sess) = store.sessions.get_mut(&device_id) else {
            let _ = socket.close().await;
            return;
        };
        if !const_eq(sess.secret.as_bytes(), device_secret.as_bytes()) {
            let _ = socket.close().await;
            return;
        }
        sess.status = "online".to_string();
        sess.last_seen = now_secs();
        let info = if sess.direct_connect {
            Some((lang, sess.number, sess.device_code.clone(), sess.conn_type.clone()))
        } else {
            None
        };
        let msg = json!({
            "type": "paired",
            "device_id": sess.id,
            "device_secret": sess.secret,
            "session_id": sess.id,
            "number": sess.number,
            "device_code": sess.device_code,
            "conn_type": sess.conn_type,
            "permission": sess.permission,
            "reusable_url": format!("/d/{}", sess.device_slug),
        });
        store.control_tx.insert(device_id.clone(), tx);
        store.pressed_keys.entry(device_id.clone()).or_default();
        (msg, info)
    };

    if let Some((lang, number, code, conn_type)) = notify_info {
        notify_direct_login(&lang, number, &code, &conn_type);
    }

    if socket
        .send(Message::Text(paired_msg.to_string()))
        .await
        .is_err()
    {
        let mut store = st.store.lock().await;
        store.control_tx.remove(&device_id);
        return;
    }

    let (mut sender, mut receiver) = socket.split();
    let send_task = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if text.contains("\"force_close\"") {
                let _ = sender.close().await;
                break;
            }
            if sender.send(Message::Text(text)).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        if let Message::Text(txt) = msg {
            if let Ok(data) = serde_json::from_str::<Value>(&txt) {
                dispatch_action(&st, &device_id, &data).await;
            }
        }
    }

    send_task.abort();
    let mut store = st.store.lock().await;
    store.control_tx.remove(&device_id);
    if let Some(s) = store.sessions.get_mut(&device_id) {
        if s.status != "disconnected" {
            s.status = "offline".to_string();
        }
    }
    release_all_for(&mut store, &device_id);
}

async fn dispatch_action(st: &SharedState, sid: &str, data: &Value) {
    let action = data
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if action.is_empty() {
        return;
    }

    let allow_remote = {
        let mut store = st.store.lock().await;
        let is_view_only = store
            .sessions
            .get(sid)
            .map(|s| s.permission == "view_only")
            .unwrap_or(true);
        if is_view_only {
            return;
        }
        if let Some(s) = store.sessions.get_mut(sid) {
            let now = now_secs();
            s.last_action_at = now;
            s.last_seen = now;
        }
        let allow_remote = store.config.allows_remote_input();

        if action == "press" || action == "key_down" {
            let key = data.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let vk = win_input::key_to_vk(key);
            if vk != 0 {
                store
                    .pressed_keys
                    .entry(sid.to_string())
                    .or_default()
                    .insert(vk);
                drop(store);
                win_input::key_down(vk);
            }
            return;
        }
        if action == "release" || action == "key_up" {
            let key = data.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let vk = win_input::key_to_vk(key);
            if vk != 0 {
                if let Some(set) = store.pressed_keys.get_mut(sid) {
                    set.remove(&vk);
                }
                drop(store);
                win_input::key_up(vk);
            }
            return;
        }
        if action == "release_all" {
            release_all_for(&mut store, sid);
            return;
        }
        allow_remote
    };

    match action {
        "key_combo" => {
            if let Some(arr) = data.get("keys").and_then(|v| v.as_array()) {
                let keys: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
                win_input::send_combo(&keys);
            }
        }
        "mouse_move" => {
            let dx = data.get("dx").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let dy = data.get("dy").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            win_input::mouse_move(dx, dy);
        }
        "mouse_click" => win_input::mouse_click("left"),
        _ if allow_remote => match action {
            "mouse_move_abs" => {
                let x = data.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let y = data.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                win_input::mouse_move_abs(x, y);
            }
            "mouse_left_click" => win_input::mouse_click("left"),
            "mouse_right_click" => win_input::mouse_click("right"),
            "mouse_double_click" => {
                let btn = data
                    .get("button")
                    .and_then(|v| v.as_str())
                    .unwrap_or("left");
                win_input::mouse_double_click(btn);
            }
            "mouse_press" => {
                let btn = data
                    .get("button")
                    .and_then(|v| v.as_str())
                    .unwrap_or("left");
                win_input::mouse_press(btn);
            }
            "mouse_release" => {
                let btn = data
                    .get("button")
                    .and_then(|v| v.as_str())
                    .unwrap_or("left");
                win_input::mouse_release(btn);
            }
            "mouse_drag" => {
                let sx = data.get("sx").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let sy = data.get("sy").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let ex = data.get("ex").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let ey = data.get("ey").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let btn = data
                    .get("button")
                    .and_then(|v| v.as_str())
                    .unwrap_or("left");
                win_input::mouse_drag(sx, sy, ex, ey, btn);
            }
            "mouse_scroll" => {
                let delta = data.get("delta").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                win_input::mouse_scroll(delta);
            }
            "type_text" => {
                let text = data.get("text").and_then(|v| v.as_str()).unwrap_or("");
                win_input::type_text(text);
            }
            _ => {}
        },
        _ => {}
    }
}

// ============================================================================
// 3. Luồng hình ảnh màn hình JPEG (`/ws/screen`)
// ============================================================================

#[derive(Deserialize)]
pub struct ScreenWsQuery {
    session_id: String,
    fps: Option<f64>,
    quality: Option<u8>,
    scale: Option<u32>,
}

pub async fn ws_screen_upgrade(
    ws: WebSocketUpgrade,
    State(st): State<SharedState>,
    Query(q): Query<ScreenWsQuery>,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws_screen(socket, st, q))
}

async fn handle_ws_screen(mut socket: WebSocket, st: SharedState, q: ScreenWsQuery) {
    let (allowed, exists, eff_fps, eff_quality, eff_scale) = {
        let store = st.store.lock().await;
        let fps = q
            .fps
            .filter(|&f| f > 0.0)
            .unwrap_or(store.config.fps as f64)
            .clamp(1.0, 60.0);
        let quality = q
            .quality
            .filter(|&v| v > 0)
            .unwrap_or(store.config.jpeg_quality)
            .clamp(10, 95);
        let scale = q
            .scale
            .filter(|&v| v > 0)
            .unwrap_or(store.config.stream_scale)
            .clamp(25, 150);
        (
            store.config.allows_screen(),
            store.sessions.contains_key(&q.session_id),
            fps,
            quality,
            scale,
        )
    };

    if !allowed {
        let _ = socket
            .send(Message::Text(
                json!({ "type": "error", "message": "screen_blocked" }).to_string(),
            ))
            .await;
        let _ = socket.close().await;
        return;
    }
    if !exists {
        let _ = socket
            .send(Message::Text(
                json!({ "type": "error", "message": "session_not_found" }).to_string(),
            ))
            .await;
        let _ = socket.close().await;
        return;
    }

    let interval = Duration::from_secs_f64(1.0 / eff_fps);
    let mut capturer = Some(win_input::ScreenCapturer::new());
    let (mut sender, mut receiver) = socket.split();

    // Điều khiển luồng bằng frame-ack: tránh dồn hàng chục khung hình vào bộ đệm TCP khi mạng yếu.
    let ack_notify = Arc::new(Notify::new());
    let ack_enabled = Arc::new(AtomicBool::new(false));
    let ack_notify_rx = ack_notify.clone();
    let ack_enabled_rx = ack_enabled.clone();

    let ping_check = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Close(_) => break,
                Message::Text(t) if t == "ack" => {
                    ack_enabled_rx.store(true, Ordering::Relaxed);
                    ack_notify_rx.notify_one();
                }
                Message::Binary(b) if b.len() == 1 && b[0] == 1 => {
                    ack_enabled_rx.store(true, Ordering::Relaxed);
                    ack_notify_rx.notify_one();
                }
                _ => {}
            }
        }
    });

    loop {
        if ping_check.is_finished() {
            break;
        }
        let alive = {
            let store = st.store.lock().await;
            store.config.allows_screen() && store.sessions.contains_key(&q.session_id)
        };
        if !alive {
            break;
        }

        let start = Instant::now();
        let Some(mut cap) = capturer.take() else {
            break;
        };
        let Ok((cap_back, frame)) = tokio::task::spawn_blocking(move || {
            let f = cap.capture_jpeg(eff_quality, eff_scale);
            (cap, f)
        })
        .await
        else {
            break;
        };
        capturer = Some(cap_back);

        if let Some(bytes) = frame {
            if sender.send(Message::Binary(bytes)).await.is_err() {
                break;
            }
            if ack_enabled.load(Ordering::Relaxed) {
                let _ = tokio::time::timeout(Duration::from_millis(250), ack_notify.notified()).await;
            }
        }

        let elapsed = start.elapsed();
        if elapsed < interval {
            tokio::time::sleep(interval - elapsed).await;
        } else {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    ping_check.abort();
}
